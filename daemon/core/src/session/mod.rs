//! The PlayerSession actor: sole owner of queue, transport, intent, and audio
//! engine state. Commands and engine events are serialized through one tokio
//! task, then projected into watch snapshots and broadcast API events.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use api::{
    ApiError, ApiEvent, BufferedRange, CommandAck, FadingState, Intent, Page, Phase as ApiPhase,
    PlayerCommand, PlayerState, PositionAnchor, QueueContext, QueueEdit, QueueItem, QueueMode,
    QueueSummary, QueueWindow, SetQueueRequest,
};
use player::engine::{
    Event as EngineEvent, IncomingMix, LeadingSilence, Phase as EnginePhase, SourceFactory,
    Transition,
};
use player::player::{LoadArgs, NowPlayingMeta, Player, PlayerInitError};
use reader::Track;
use server::playback_ref::{PlaybackItemRef, ResolvedStreamRef};
use server::source::RadioPage;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::playback::{NetworkStream, network_factory};
use crate::queue_model::{NextOutcome, QueueModel};

mod ahead;
mod commands;
mod external;
mod load;
mod mix_plan;
mod origin;
mod persist;
mod radio_feed;
mod reconciler;
mod smart_fade;
mod stations;
mod transition;
mod transport;
mod versions;
pub(crate) use stations::has_unrecorded_station;

use load::{LoadFailure, LoadFinished, PreparedLoad};
use radio_feed::RadioFeed;

/// Events buffered per subscriber before it is considered lagged.
pub const EVENT_BUFFER: usize = 512;
const POSITION_CORRECTION_INTERVAL: Duration = Duration::from_secs(10);
const MATERIALIZE_TIMEOUT: Duration = Duration::from_secs(30);
const PERSIST_INTERVAL: Duration = Duration::from_secs(5);
const REMOTE_PUSH_TIMEOUT: Duration = Duration::from_secs(3);
const PROGRESS_STEP_SECS: u64 = 5;
/// How much of the queue a radio plugin is told of, so it can leave it out.
const RADIO_RECENT: usize = 50;

/// The queue as `api::QueueSnapshot` reports it: tracks in play order, `position` a play-order index.
#[derive(Debug, Clone, Default)]
pub(crate) struct QueueMirrorSnapshot {
    pub tracks: Vec<Track>,
    /// Unshuffled index of each play-order position; empty while shuffle is off.
    pub shuffle_order: Vec<usize>,
    pub position: usize,
    pub shuffle: bool,
    pub context: Option<QueueContext>,
}

/// Resolves a wire queue context into concrete tracks daemon-side.
#[async_trait::async_trait]
pub trait QueueMaterializer: Send + Sync {
    async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError>;

    /// The tracks, and for a radio that can go on, the cursor of its next page.
    async fn materialize_queue(&self, context: &QueueContext) -> Result<RadioPage, ApiError> {
        Ok(RadioPage::last(self.materialize(context).await?))
    }

    async fn more_radio(&self, _cursor: &str) -> Result<RadioPage, ApiError> {
        Ok(RadioPage::default())
    }

    /// What a plugin would play after `seed` once the queue runs out; nothing
    /// when no plugin provides radio. `recent` is the queue's keys, newest last.
    async fn plugin_radio(&self, _seed: &str, _recent: &[String]) -> Vec<Track> {
        Vec::new()
    }

    /// The plugins' plan for going from the track `outgoing` into `incoming`,
    /// and when to ask again; no plan when no plugin provides transitions,
    /// and the crossfade plays.
    async fn plugin_transition(
        &self,
        _outgoing: &str,
        _incoming: &str,
    ) -> crate::transition::TransitionAnswer {
        crate::transition::TransitionAnswer::default()
    }

    /// Whether a transition plugin that reads audio is on. It has nothing to
    /// plan from until both tracks are files on disk.
    fn plugin_reads_audio(&self) -> bool {
        false
    }

    /// Make a restored queue's rows addressable by key, since some were listed once and never stored.
    fn register_restored(&self, _tracks: &[Track]) {}
}

/// Durable playback bookkeeping: recents on commit, listen counts once a
/// track has played long enough to scrobble, credited to the source that was active
/// when it played. Implemented over that source; tests inject a stub.
#[async_trait::async_trait]
pub trait PlaybackRecorder: Send + Sync {
    async fn record_recent(&self, source: Option<&server::source::ActiveSource>, track: &Track);
    async fn bump_listen_count(&self, source: Option<&server::source::ActiveSource>, track: &Track);
}

/// Playback dependencies that will eventually be owned by daemon services.
/// Keeping them together lets the actor land before ConfigService and source
/// lifecycle extraction do.
pub struct PlaybackServices {
    pub settings: config::Settings,
    /// The level and mute the engine was left at, as the database stored them.
    pub volume: f32,
    pub muted: bool,
    pub sources: Arc<server::sources::Sources>,
    pub active_source: Option<server::source::ActiveSource>,
    pub station_registry: Arc<radio::registry::StationRegistry>,
    pub queue_store: Option<Arc<dyn crate::persistence::QueueStore>>,
    pub recorder: Option<Arc<dyn PlaybackRecorder>>,
    pub scrobbler: Option<Arc<crate::scrobbler::Scrobbler>>,
    pub offline: crate::offline::OfflineIndex,
}

impl Default for PlaybackServices {
    fn default() -> Self {
        Self {
            settings: config::Settings::default(),
            volume: 1.0,
            muted: false,
            sources: Arc::default(),
            active_source: None,
            station_registry: Arc::new(radio::registry::StationRegistry::default()),
            queue_store: None,
            recorder: None,
            scrobbler: None,
            offline: crate::offline::OfflineIndex::default(),
        }
    }
}

/// Only a move to another track or a stop is worth a network call.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RemoteQueueMark {
    /// What the server stores of the queue, its track ids in play order, so a cover or counterpart learned is no edit.
    tracks: u64,
    current_key: Option<String>,
    playing: bool,
}

/// The mark of the last push the server took, set by the writer once it has.
type SyncedMark = Arc<std::sync::Mutex<Option<RemoteQueueMark>>>;

struct RemoteQueuePush {
    source: server::source::ActiveSource,
    /// Whose server this is, for the fingerprint the adopt at boot compares against.
    store_key: config::Source,
    queue: Vec<Track>,
    current_index: usize,
    position_ms: u64,
    mark: RemoteQueueMark,
}

impl RemoteQueuePush {
    async fn send(self, synced: &SyncedMark, store: Option<&dyn crate::persistence::QueueStore>) {
        let saved = match self
            .source
            .save_play_queue(&self.queue, self.current_index, self.position_ms)
            .await
        {
            Ok(saved) => saved,
            Err(error) => {
                tracing::debug!(%error, "play queue push failed");
                return;
            }
        };
        if saved && let Some(store) = store {
            let current = self
                .queue
                .get(self.current_index)
                .map(|track| track.id.key());
            let fingerprint = match self.queue.is_empty() {
                true => crate::persistence::empty_queue_fingerprint(),
                false => crate::persistence::queue_fingerprint(
                    self.queue.iter().map(|track| track.id.key()),
                    current.as_deref(),
                    self.position_ms,
                ),
            };
            store.set_synced_remote(&self.store_key, &fingerprint).await;
        }
        if let Ok(mut synced) = synced.lock() {
            *synced = Some(self.mark);
        }
    }
}

enum RemoteQueueJob {
    Push(RemoteQueuePush),
    /// Answered once every push sent before it has been tried.
    Flush(oneshot::Sender<()>),
}

/// The only task that writes the server's queue, so a slow push can never land after a newer one.
async fn write_remote_queue(
    mut jobs: mpsc::UnboundedReceiver<RemoteQueueJob>,
    synced: SyncedMark,
    store: Option<Arc<dyn crate::persistence::QueueStore>>,
) {
    while let Some(job) = jobs.recv().await {
        // Pushes that queued up behind a slow one are stale; only the newest is sent.
        let mut latest = None;
        let mut flushes = Vec::new();
        let mut next = Some(job);
        while let Some(job) = next {
            match job {
                RemoteQueueJob::Push(push) => latest = Some(push),
                RemoteQueueJob::Flush(done) => flushes.push(done),
            }
            next = jobs.try_recv().ok();
        }
        if let Some(push) = latest {
            push.send(&synced, store.as_deref()).await;
        }
        for done in flushes {
            let _ = done.send(());
        }
    }
}

fn api_basis(basis: server::source::MixBasis) -> api::MixBasis {
    match basis {
        server::source::MixBasis::Sonic => api::MixBasis::Sonic,
        server::source::MixBasis::Metadata => api::MixBasis::Metadata,
    }
}

pub type FactoryOverride = Arc<dyn Fn(&Track) -> Option<SourceFactory> + Send + Sync>;

enum SessionCmd {
    Player(PlayerCommand, oneshot::Sender<Result<CommandAck, ApiError>>),
    Edit(QueueEdit, oneshot::Sender<Result<CommandAck, ApiError>>),
    RadioMetadata {
        token: u64,
        title: String,
        artist: Option<String>,
    },
    RadioTopUp {
        feed: u64,
        cursor: String,
        result: Box<Result<RadioPage, ApiError>>,
    },
    SetQueue(
        SetQueueRequest,
        oneshot::Sender<Result<CommandAck, ApiError>>,
    ),
    Window(Page, oneshot::Sender<Result<QueueWindow, ApiError>>),
    RestoreQueue(
        Box<db::QueueSnapshot>,
        oneshot::Sender<Result<CommandAck, ApiError>>,
    ),
    AdoptQueue {
        snapshot: Box<db::QueueSnapshot>,
        source: config::Source,
        queue_rev: u64,
        reply: oneshot::Sender<Result<Option<CommandAck>, ApiError>>,
    },
    SetSettings {
        settings: Box<config::Settings>,
        changed: Vec<config::SettingKey>,
        revision: u64,
    },
    SetSources {
        sources: Arc<server::sources::Sources>,
        adopted: Option<oneshot::Sender<()>>,
    },
    QueueUnread,
    /// Fetched off the actor.
    AutoplayRadio {
        queue_rev: u64,
        seed: String,
        result: Result<RadioPage, ApiError>,
    },
    PreviewEqualizer(config::EqualizerSettings),
    PreviewReplayGain(config::ReplayGainSettings),
    Emit(Box<ApiEvent>),
    AttachExternal(crate::external::SharedExternalPlayer),
    /// The integration that can play what the engine cannot, offered
    /// once at boot and consulted on every load.
    SetExternalSink(crate::external::SharedExternalPlayer),
    DetachExternal,
    ExternalReport(Box<crate::external::ExternalReport>),
    ExternalArtworkFetched(String),
    SetStationRegistry(Arc<radio::registry::StationRegistry>),
    SetActiveSource(Option<server::source::ActiveSource>),
    ClearError,
    QueueMirror(oneshot::Sender<QueueMirrorSnapshot>),
    Persist(oneshot::Sender<()>),
    LoadPrepared(Box<Result<PreparedLoad, LoadFailure>>),
    LoadFinished(LoadFinished),
    BufferProgress(BufferProgressEvent),
    TrackMetadata {
        source: config::Source,
        tracks: Vec<Track>,
    },
    AlbumCovers {
        source: config::Source,
        covers: std::collections::HashMap<String, String>,
    },
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    ArtworkFetched {
        token: u64,
        meta: Box<NowPlayingMeta>,
    },
    CounterpartFound {
        uid: String,
        counterpart: Box<reader::Counterpart>,
    },
    /// What the transition plugins planned for mixing `pair` while session `token` played.
    MixPlanned {
        token: u64,
        revision: u64,
        pair: mix_plan::Pair,
        answer: Box<crate::transition::TransitionAnswer>,
    },
    /// The plugins asked to be asked about `pair` again.
    MixAskAgain {
        pair: mix_plan::Pair,
    },
    /// A song fetched ahead of a mix is on disk; the pair waiting for it can be asked.
    MixAheadReady,
}

#[derive(Clone)]
pub struct SessionHandle {
    cmd_tx: mpsc::UnboundedSender<SessionCmd>,
    state_rx: watch::Receiver<PlayerState>,
    settings_rx: watch::Receiver<config::Settings>,
    sources_rx: watch::Receiver<Arc<server::sources::Sources>>,
    events: broadcast::Sender<ApiEvent>,
    materializer: Arc<dyn QueueMaterializer>,
    offline: crate::offline::OfflineIndex,
    meter: Arc<player::meter::AudioMeter>,
}

impl SessionHandle {
    pub fn try_spawn(
        materializer: Arc<dyn QueueMaterializer>,
        services: PlaybackServices,
    ) -> Result<Self, PlayerInitError> {
        let playback = &services.settings.playback;
        let player = Player::try_new_on(playback.output_device.clone(), playback.exclusive_output)?;
        Ok(Self::spawn_with_player(materializer, player, services))
    }

    pub fn spawn_with_player(
        materializer: Arc<dyn QueueMaterializer>,
        player: Player,
        services: PlaybackServices,
    ) -> Self {
        Self::spawn_inner(materializer, player, services, None)
    }

    fn spawn_inner(
        materializer: Arc<dyn QueueMaterializer>,
        player: Player,
        services: PlaybackServices,
        factory_override: Option<FactoryOverride>,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        let (settings_tx, settings_rx) = watch::channel(services.settings.clone());
        let (sources_tx, sources_rx) = watch::channel(services.sources.clone());
        let engine_events = player.subscribe();
        let meter = player.audio_meter();
        let volume = services.volume.clamp(0.0, 1.0);
        player.set_volume(if services.muted { 0.0 } else { volume });
        player.set_channel_mode(services.settings.playback.channel_mode);
        player.set_equalizer(services.settings.playback.equalizer.clone());
        player.set_replay_gain(services.settings.playback.replay_gain);
        player.set_device_change_behavior(services.settings.playback.device_change_behavior);
        player.set_sample_rate_mode(services.settings.playback.sample_rate_mode);
        let remote_synced = SyncedMark::default();
        let (remote_writer, remote_jobs) = mpsc::unbounded_channel();
        tokio::spawn(write_remote_queue(
            remote_jobs,
            remote_synced.clone(),
            services.queue_store.clone(),
        ));

        let mut session = Session {
            model: QueueModel::default(),
            player,
            intent: PlaybackIntent::Stopped,
            next_token: 0,
            current_token: 0,
            pending_resume: None,
            engine_released: false,
            pending_transition: None,
            armed_transition: None,
            load_task: None,
            radio_task: None,
            radio_feed: None,
            next_feed_id: 0,
            autoplay_task: None,
            phase: ApiPhase::Idle,
            position: None,
            position_token: None,
            stalled: None,
            buffered: Vec::new(),
            error: None,
            rev: 0,
            queue_rev: 0,
            volume,
            speed: 1.0,
            muted: services.muted,
            origin: None,
            epoch: Instant::now(),
            events: events.clone(),
            materializer: materializer.clone(),
            queue_store: services.queue_store,
            queue_dirty: false,
            queue_unread: false,
            persisting: None,
            remote_synced,
            remote_loaded: None,
            remote_writer,
            recorder: services.recorder,
            published: None,
            scrobbler: services.scrobbler,
            last_recent_key: None,
            external: None,
            sink: None,
            settings_tx,
            settings: services.settings,
            sources_tx,
            sources: services.sources,
            active_source: services.active_source,
            station_registry: services.station_registry,
            queue_stations: Default::default(),
            offline: services.offline.clone(),
            cmd_tx: cmd_tx.clone(),
            factory_override,
            counterparts: std::collections::HashMap::new(),
            mixes: mix_plan::MixPlans::default(),
        };
        // A fresh start is not a clear, and must not wipe what another device saved before the boot adopt reads it.
        session.remote_loaded = Some(session.remote_mark());
        let (state_tx, state_rx) = watch::channel(session.build_state());
        tokio::spawn(session.run(cmd_rx, engine_events, state_tx));
        Self {
            cmd_tx,
            state_rx,
            settings_rx,
            sources_rx,
            events,
            materializer,
            offline: services.offline,
            meter,
        }
    }

    /// What the output plays, measured while something wants it.
    pub fn audio_meter(&self) -> Arc<player::meter::AudioMeter> {
        Arc::clone(&self.meter)
    }

    /// Test and diagnostic seam: every load resolves through the given
    /// factory instead of classifying real sources. Contract tests use it to
    /// run deterministic decodes against a [`player::engine::NullSink`].
    pub fn spawn_with_factory(
        materializer: Arc<dyn QueueMaterializer>,
        player: Player,
        services: PlaybackServices,
        factory_override: FactoryOverride,
    ) -> Self {
        Self::spawn_inner(materializer, player, services, Some(factory_override))
    }

    pub fn state(&self) -> PlayerState {
        self.state_rx.borrow().clone()
    }

    /// Resolve a track the database has never seen: live search results live
    /// only in the library's transient cache, which the materializer can read.
    pub async fn materialize_track(&self, key: String) -> Result<Track, ApiError> {
        self.materializer
            .materialize(&QueueContext::Tracks { keys: vec![key] })
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| ApiError::not_found("unknown track key"))
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ApiEvent> {
        self.events.subscribe()
    }

    /// The session's live settings copy, seeded at spawn and updated by `set_settings`, which integration tasks watch instead of polling.
    pub fn settings_watch(&self) -> watch::Receiver<config::Settings> {
        self.settings_rx.clone()
    }

    /// The session's live sources copy: seeded at spawn, updated by `set_sources`.
    pub fn sources_watch(&self) -> watch::Receiver<Arc<server::sources::Sources>> {
        self.sources_rx.clone()
    }

    /// The sources as the session last adopted them.
    pub fn sources(&self) -> Arc<server::sources::Sources> {
        self.sources_rx.borrow().clone()
    }

    /// The downloaded copies every wire row and offline playback reads.
    pub fn offline(&self) -> &crate::offline::OfflineIndex {
        &self.offline
    }

    async fn request<T>(
        &self,
        build: impl FnOnce(oneshot::Sender<Result<T, ApiError>>) -> SessionCmd,
    ) -> Result<T, ApiError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(build(tx))
            .map_err(|_| ApiError::internal("daemon session terminated"))?;
        rx.await
            .map_err(|_| ApiError::internal("daemon session terminated"))?
    }

    pub async fn player_command(&self, command: PlayerCommand) -> Result<CommandAck, ApiError> {
        self.request(|tx| SessionCmd::Player(command, tx)).await
    }

    pub async fn set_queue(&self, request: SetQueueRequest) -> Result<CommandAck, ApiError> {
        self.request(|tx| SessionCmd::SetQueue(request, tx)).await
    }

    pub async fn queue_window(&self, page: Page) -> Result<QueueWindow, ApiError> {
        self.request(|tx| SessionCmd::Window(page, tx)).await
    }

    pub async fn queue_edit(&self, edit: QueueEdit) -> Result<CommandAck, ApiError> {
        self.request(|tx| SessionCmd::Edit(edit, tx)).await
    }

    /// Hand playback to an integration the engine cannot drive. The engine is
    /// stopped and transport commands route to it until [`Self::detach_external`].
    pub fn attach_external(&self, player: crate::external::SharedExternalPlayer) {
        let _ = self.cmd_tx.send(SessionCmd::AttachExternal(player));
    }

    pub fn detach_external(&self) {
        let _ = self.cmd_tx.send(SessionCmd::DetachExternal);
    }

    /// Offer the integration that plays what the engine cannot. Consulted
    /// on every load, so a Spotify track in the queue reaches it.
    pub fn set_external_sink(&self, player: crate::external::SharedExternalPlayer) {
        let _ = self.cmd_tx.send(SessionCmd::SetExternalSink(player));
    }

    /// Report what the attached integration is playing.
    pub fn report_external(&self, report: crate::external::ExternalReport) {
        let _ = self
            .cmd_tx
            .send(SessionCmd::ExternalReport(Box::new(report)));
    }

    /// Restore a persisted queue: paused, with a resume point at the saved
    /// progress, exactly like the app's startup restore.
    pub async fn restore_queue(&self, snapshot: db::QueueSnapshot) -> Result<CommandAck, ApiError> {
        self.request(|tx| SessionCmd::RestoreQueue(Box::new(snapshot), tx))
            .await
    }

    /// Restore `snapshot`, fetched from `source`, only while that source is
    /// still active and the queue is still at `queue_rev`, the revision read
    /// before the fetch; `None` when either moved on.
    pub async fn adopt_queue(
        &self,
        snapshot: db::QueueSnapshot,
        source: &config::Source,
        queue_rev: u64,
    ) -> Result<Option<CommandAck>, ApiError> {
        self.request(|reply| SessionCmd::AdoptQueue {
            snapshot: Box::new(snapshot),
            source: source.clone(),
            queue_rev,
            reply,
        })
        .await
    }

    /// Emit an event through the session's sequenced stream (services use
    /// this for invalidations, job progress, and notices).
    pub fn emit_event(&self, event: ApiEvent) {
        let _ = self.cmd_tx.send(SessionCmd::Emit(Box::new(event)));
    }

    /// Tell clients a table changed. Every service that writes the library
    /// goes through here, so there is one place to look for who dirties what.
    pub fn invalidate(&self, table: api::Table) {
        self.emit_event(ApiEvent::LibraryInvalidated { table });
    }

    pub(crate) fn update_track_metadata(&self, source: &config::Source, tracks: Vec<Track>) {
        let _ = self.cmd_tx.send(SessionCmd::TrackMetadata {
            source: source.clone(),
            tracks,
        });
    }

    pub fn update_album_covers(&self, source: &config::Source, albums: &[reader::Album]) {
        let covers = albums
            .iter()
            .filter_map(|album| {
                album
                    .cover_path
                    .as_ref()
                    .map(|path| (album.id.clone(), path.to_string_lossy().into_owned()))
            })
            .collect();
        let _ = self.cmd_tx.send(SessionCmd::AlbumCovers {
            source: source.clone(),
            covers,
        });
    }

    /// Announce whether a source is reachable, so every client shows the same
    /// connection state rather than each probing on its own.
    pub fn publish_source_status(&self, source: &str, state: api::SourceState) {
        self.emit_event(ApiEvent::SourceStatus {
            source: source.to_string(),
            state,
        });
    }

    /// Forget the last playback failure. A failure belongs to the source that
    /// produced it, so switching away is what makes it stale rather than
    /// something a frontend has to decide by looking at the message.
    pub fn clear_error(&self) {
        let _ = self.cmd_tx.send(SessionCmd::ClearError);
    }

    /// Stop and empty the queue. What is loaded belongs to the source that
    /// was active, so switching away has to leave nothing playing from it.
    pub async fn reset_playback(&self) -> Result<(), ApiError> {
        self.player_command(PlayerCommand::Stop).await?;
        self.set_queue(SetQueueRequest {
            mode: QueueMode::Replace,
            context: QueueContext::Tracks { keys: Vec::new() },
            start_index: None,
            shuffle: None,
        })
        .await?;
        Ok(())
    }

    /// Swap the radio station registry after a registry import completes, so
    /// radio contexts resolve against live manifests.
    pub fn set_station_registry(&self, registry: Arc<radio::registry::StationRegistry>) {
        let _ = self.cmd_tx.send(SessionCmd::SetStationRegistry(registry));
    }

    /// Swap the active media source after a server switch or credential
    /// rotation, so subsequent loads resolve against the new backend.
    pub fn set_active_source(&self, source: Option<server::source::ActiveSource>) {
        let _ = self.cmd_tx.send(SessionCmd::SetActiveSource(source));
    }

    /// The whole queue in play order plus its permutation, behind `queue_snapshot`.
    pub(crate) async fn queue_mirror(&self) -> QueueMirrorSnapshot {
        let (tx, rx) = oneshot::channel();
        if self.cmd_tx.send(SessionCmd::QueueMirror(tx)).is_err() {
            return QueueMirrorSnapshot::default();
        }
        rx.await.unwrap_or_default()
    }

    /// A queued track by key. The queue is where a row the database has never
    /// seen still exists -- a catalog listing played straight from the
    /// network -- so artwork and metadata for it resolve from here.
    pub async fn queued_track(&self, key: &str) -> Option<Track> {
        self.queue_mirror()
            .await
            .tracks
            .into_iter()
            .find(|track| track.id.key() == key)
    }

    /// The stored queue could not be read, so nothing may be saved over it until a new queue is built.
    pub fn hold_unread_queue(&self) {
        let _ = self.cmd_tx.send(SessionCmd::QueueUnread);
    }

    /// Let the engine play `equalizer` without storing it or touching the settings.
    pub fn preview_equalizer(&self, equalizer: config::EqualizerSettings) {
        let _ = self.cmd_tx.send(SessionCmd::PreviewEqualizer(equalizer));
    }

    /// Let the engine play `replay_gain` without storing it or touching the settings.
    pub fn preview_replay_gain(&self, replay_gain: config::ReplayGainSettings) {
        let _ = self.cmd_tx.send(SessionCmd::PreviewReplayGain(replay_gain));
    }

    /// Adopt new settings (a ConfigService change): applies live audio settings and emits `config.changed`.
    pub(crate) fn set_settings(
        &self,
        settings: config::Settings,
        changed: Vec<config::SettingKey>,
        revision: u64,
    ) {
        let _ = self.cmd_tx.send(SessionCmd::SetSettings {
            settings: Box::new(settings),
            changed,
            revision,
        });
    }

    /// Adopt new sources (a SourceService change), parking the queue under the source left when the active one moves; the answer comes once every reader sees them.
    pub(crate) fn adopt_sources(
        &self,
        sources: Arc<server::sources::Sources>,
    ) -> oneshot::Receiver<()> {
        let (adopted, done) = oneshot::channel();
        let _ = self.cmd_tx.send(SessionCmd::SetSources {
            sources,
            adopted: Some(adopted),
        });
        done
    }

    #[cfg(test)]
    pub(crate) fn set_sources(&self, sources: Arc<server::sources::Sources>) {
        let _ = self.cmd_tx.send(SessionCmd::SetSources {
            sources,
            adopted: None,
        });
    }

    /// Flush the current queue snapshot to the store and wait for the write;
    /// the shutdown path calls this so a quit never loses the debounce window.
    pub async fn persist_now(&self) {
        let (tx, rx) = oneshot::channel();
        if self.cmd_tx.send(SessionCmd::Persist(tx)).is_ok() {
            let _ = rx.await;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlaybackIntent {
    Stopped,
    Loading {
        token: u64,
        idx: usize,
        /// A crossfade or gapless candidate; the outgoing track keeps playing.
        deferred: bool,
        from_token: u64,
    },
    Committed {
        token: u64,
    },
}

impl PlaybackIntent {
    fn token(self) -> u64 {
        match self {
            Self::Stopped => 0,
            Self::Loading { token, .. } | Self::Committed { token } => token,
        }
    }

    fn is_loading(self) -> bool {
        matches!(self, Self::Loading { .. })
    }
}

impl From<PlaybackIntent> for Intent {
    fn from(value: PlaybackIntent) -> Self {
        match value {
            PlaybackIntent::Stopped => Self::Stopped,
            PlaybackIntent::Loading {
                token, from_token, ..
            } => Self::Loading {
                token,
                from_token: (from_token != 0).then_some(from_token),
            },
            PlaybackIntent::Committed { token } => Self::Committed { token },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingResumeState {
    track_key: String,
    position_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransitionStage {
    Loading,
    Fading,
    Queued,
}

/// A crossfade in flight. The queue itself is not forked: only the logical
/// position the pointer will move to once the engine reports the switch, so
/// queue edits arriving mid-fade land on the one live model and survive the
/// commit (issue #656). Structural edits remap `to_position` the same way they
/// remap `current`.
struct PendingTransition {
    to_position: usize,
    to_key: String,
    to_token: u64,
    from_token: u64,
    stage: TransitionStage,
    /// Nothing is audible before the switch, so a queue edit re-arms it instead.
    gapless: bool,
}

struct Session {
    model: QueueModel,
    player: Player,
    intent: PlaybackIntent,
    next_token: u64,
    current_token: u64,
    pending_resume: Option<PendingResumeState>,
    /// A paused version switch stopped the engine for good: whatever session
    /// it still reports is the old cut, so resuming loads the swapped one.
    engine_released: bool,
    pending_transition: Option<PendingTransition>,
    armed_transition: Option<u64>,
    load_task: Option<(u64, JoinHandle<()>)>,
    radio_task: Option<JoinHandle<()>>,
    radio_feed: Option<RadioFeed>,
    next_feed_id: u64,
    autoplay_task: Option<JoinHandle<()>>,
    phase: ApiPhase,
    position: Option<PositionAnchor>,
    position_token: Option<u64>,
    /// The session the engine reports stalled: its anchor stands still until audio flows again.
    stalled: Option<u64>,
    buffered: Vec<BufferedRange>,
    error: Option<api::ErrorBody>,
    rev: u64,
    queue_rev: u64,
    /// The level unmuting returns to; the engine plays at zero while `muted`.
    volume: f32,
    muted: bool,
    speed: f32,
    /// The container the queue was built from; None for a raw track list.
    origin: Option<QueueContext>,
    epoch: Instant,
    events: broadcast::Sender<ApiEvent>,
    materializer: Arc<dyn QueueMaterializer>,
    queue_store: Option<Arc<dyn crate::persistence::QueueStore>>,
    queue_dirty: bool,
    /// The active source's stored queue could not be read, so nothing is saved over it until a new queue is built.
    queue_unread: bool,
    /// The last queue save in flight; each waits for the one before, so awaiting this awaits them all.
    persisting: Option<tokio::task::JoinHandle<()>>,
    remote_synced: SyncedMark,
    /// The queue and place a restore left, owed to no server until they move; cleared by the first push after.
    remote_loaded: Option<(RemoteQueueMark, u64)>,
    remote_writer: mpsc::UnboundedSender<RemoteQueueJob>,
    recorder: Option<Arc<dyn PlaybackRecorder>>,
    /// What the session last published, for listen watchers that outlive a command.
    published: Option<watch::Receiver<PlayerState>>,
    scrobbler: Option<Arc<crate::scrobbler::Scrobbler>>,
    last_recent_key: Option<String>,
    /// Set while an integration the engine cannot drive owns playback.
    external: Option<ExternalState>,
    /// The integration that can play tracks the engine cannot, whether or
    /// not it currently owns playback.
    sink: Option<crate::external::SharedExternalPlayer>,
    settings_tx: watch::Sender<config::Settings>,
    settings: config::Settings,
    sources_tx: watch::Sender<Arc<server::sources::Sources>>,
    sources: Arc<server::sources::Sources>,
    active_source: Option<server::source::ActiveSource>,
    station_registry: Arc<radio::registry::StationRegistry>,
    /// The records of queued stations the registry may no longer list.
    queue_stations: std::collections::HashMap<String, radio::manifest::StationManifest>,
    offline: crate::offline::OfflineIndex,
    cmd_tx: mpsc::UnboundedSender<SessionCmd>,
    factory_override: Option<FactoryOverride>,
    /// The source's answer per track, `None` included, so a requeued track is not asked twice.
    counterparts: std::collections::HashMap<String, Option<reader::Counterpart>>,
    mixes: mix_plan::MixPlans,
}

impl Session {
    async fn run(
        mut self,
        mut cmd_rx: mpsc::UnboundedReceiver<SessionCmd>,
        mut engine_events: mpsc::UnboundedReceiver<EngineEvent>,
        state_tx: watch::Sender<PlayerState>,
    ) {
        self.published = Some(state_tx.subscribe());
        let correction_start = tokio::time::Instant::now() + POSITION_CORRECTION_INTERVAL;
        let mut correction =
            tokio::time::interval_at(correction_start, POSITION_CORRECTION_INTERVAL);
        correction.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut persist = tokio::time::interval_at(
            tokio::time::Instant::now() + PERSIST_INTERVAL,
            PERSIST_INTERVAL,
        );
        persist.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            // The correction branch is disabled while nothing plays, so an
            // idle daemon takes zero timer wakeups and this task parks until
            // a command or engine event arrives.
            tokio::select! {
                command = cmd_rx.recv() => {
                    let Some(command) = command else { break };
                    self.handle_command(command, &state_tx).await;
                }
                event = engine_events.recv() => {
                    let Some(event) = event else { break };
                    self.handle_engine_event(event, &state_tx);
                }
                _ = correction.tick(), if self.phase == ApiPhase::Playing => {
                    self.publish_position_anchor(&state_tx, None, None, true);
                }
                _ = persist.tick(), if self.queue_dirty => {
                    self.persist_async();
                    self.push_remote_queue(false);
                }
            }
        }
    }

    fn apply_settings(
        &mut self,
        settings: config::Settings,
        changed: Vec<config::SettingKey>,
        revision: u64,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        use config::{PlaybackKey, SettingKey};
        let mut skip_explicit_changed = false;
        for key in changed {
            match key {
                SettingKey::Playback(PlaybackKey::Equalizer) => self
                    .player
                    .set_equalizer(settings.playback.equalizer.clone()),
                SettingKey::Playback(PlaybackKey::ReplayGain) => {
                    self.player.set_replay_gain(settings.playback.replay_gain)
                }
                SettingKey::Playback(PlaybackKey::ChannelMode) => {
                    self.player.set_channel_mode(settings.playback.channel_mode)
                }
                SettingKey::Playback(PlaybackKey::SampleRateMode) => self
                    .player
                    .set_sample_rate_mode(settings.playback.sample_rate_mode),
                SettingKey::Playback(PlaybackKey::OutputDevice) => self
                    .player
                    .set_output_device(settings.playback.output_device.clone()),
                SettingKey::Playback(PlaybackKey::ExclusiveOutput) => self
                    .player
                    .set_exclusive_output(settings.playback.exclusive_output),
                SettingKey::Playback(PlaybackKey::DeviceChangeBehavior) => {
                    self.player
                        .set_device_change_behavior(settings.playback.device_change_behavior);
                }
                SettingKey::Playback(PlaybackKey::SkipExplicit) => skip_explicit_changed = true,
                _ => {}
            }
        }
        self.offline.cache().set_limits(&settings);
        self.settings = settings;
        if skip_explicit_changed {
            // A gapless switch armed before the change may target a track it now skips.
            self.rearm_gapless();
        }
        let _ = self.settings_tx.send(self.settings.clone());
        self.emit(ApiEvent::ConfigChanged { revision });
        self.publish(state_tx, false);
    }

    /// A new level also unmutes.
    fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.muted = false;
    }

    fn output_volume(&self) -> f32 {
        match self.muted {
            true => 0.0,
            false => self.volume,
        }
    }

    fn window(&mut self, page: Page) -> QueueWindow {
        let items = self
            .model
            .window(page.offset as usize, page.limit as usize)
            .into_iter()
            .map(|(position, track)| QueueItem {
                index: position as u32,
                track: crate::wire::track_info(&track, &self.offline),
            })
            .collect();
        QueueWindow {
            rev: self.queue_rev,
            total: self.model.len() as u32,
            offset: page.offset,
            items,
        }
    }
}

#[derive(Clone, Copy)]
struct BufferProgressEvent {
    token: u64,
    start: u64,
    end: u64,
    total: Option<u64>,
}

/// The attached integration plus what it last reported.
struct ExternalState {
    player: crate::external::SharedExternalPlayer,
    device: Option<String>,
    track: Option<Track>,
    artwork: Option<String>,
    completed_key: Option<String>,
}

fn offline_refusal() -> ApiError {
    ApiError::new(
        api::ErrorCode::SourceUnreachable,
        "offline mode is on, and what was asked for has no copy that plays offline",
    )
    .because(api::ErrorReason::OfflineMode)
}

/// What offline mode lets the queue play: files, songs with a copy here, and every song of a source that needs no internet.
#[derive(Clone)]
pub(super) struct OfflineGate {
    index: crate::offline::OfflineIndex,
    needs_internet: bool,
}

impl OfflineGate {
    fn admits(&self, track: &Track) -> bool {
        self.index.plays_offline(track, self.needs_internet)
    }
}

/// What the queue may move on to: no explicit track the settings skip, and in offline mode none without a copy that plays offline.
fn playable(
    skip_explicit: bool,
    gate: Option<&OfflineGate>,
) -> impl Fn(&Track) -> bool + Copy + '_ {
    move |track| !(skip_explicit && track.explicit) && gate.is_none_or(|gate| gate.admits(track))
}

/// Tell clients play history moved, sent after the write so a re-read sees it.
fn announce_history(events: &broadcast::Sender<ApiEvent>) {
    let _ = events.send(ApiEvent::LibraryInvalidated {
        table: api::Table::Recents,
    });
}

fn merge_buffered_range(ranges: &mut Vec<BufferedRange>, incoming: BufferedRange) {
    let Some(total) = incoming.total.filter(|total| *total > 0) else {
        return;
    };
    if incoming.start >= incoming.end {
        return;
    }
    if ranges
        .first()
        .and_then(|range| range.total)
        .is_some_and(|old_total| old_total != total)
    {
        ranges.clear();
    }
    ranges.push(BufferedRange {
        end: incoming.end.min(total),
        ..incoming
    });
    ranges.sort_unstable_by_key(|range| range.start);

    let mut merged: Vec<BufferedRange> = Vec::with_capacity(ranges.len());
    for range in ranges.drain(..) {
        if let Some(previous) = merged.last_mut()
            && range.start <= previous.end
        {
            previous.end = previous.end.max(range.end);
            continue;
        }
        merged.push(range);
    }
    *ranges = merged;
}

mod state;

mod local_api;
pub use local_api::LocalApi;

#[cfg(test)]
mod tests;
