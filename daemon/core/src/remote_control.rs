//! Remote control for Jellyfin and Subsonic / OpenSubsonic:
//!
//! - [`JellyfinSink`] lists controllable Jellyfin sessions in the External
//!   Devices picker and routes Kopuz transport commands to the chosen device
//!   while polling its play state back into Kopuz.
//! - [`spawn_jellyfin_remote`] registers Kopuz's capabilities with Jellyfin and
//!   holds a `/socket` WebSocket so Jellyfin web, mobile apps, or another Kopuz
//!   instance can remotely play tracks and control playback on this device.
//! - [`SubsonicJukeboxSink`] exposes a Subsonic / OpenSubsonic server's Jukebox
//!   output (when the signed-in user has `jukeboxRole`) through the External
//!   Devices picker.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use api::{
    ApiError, ApiEvent, ExternalDevice, Intent, LoopMode, Phase, PlayerCommand, PlayerState,
    QueueContext, QueueMode, SetQueueRequest,
};
use config::MusicService;
use futures_util::StreamExt;
use reader::Track;
use server::jellyfin::{
    JellyfinClient, JellyfinGeneralCommand, JellyfinPlayCommand, JellyfinPlaystateCommand,
    JellyfinRemoteCommand, RemoteSession,
};
use server::subsonic::{SubsonicClient, SubsonicJukeboxPlaylist};
use tokio::sync::{broadcast, watch};

use crate::external::{ExternalDeviceController, ExternalPlayer, ExternalReport};
use crate::library::LibraryService;
use crate::session::SessionHandle;

#[cfg(not(test))]
const REMOTE_POLL: Duration = Duration::from_secs(2);
#[cfg(test)]
const REMOTE_POLL: Duration = Duration::from_millis(40);
const SUBSONIC_JUKEBOX_ID: &str = "jukebox";
/// Concurrent metadata fetches when Jellyfin casts an uncached queue.
const REMOTE_FETCH_CONCURRENCY: usize = 6;
/// How long a remote `Play` waits for the track to commit before seeking to `start_position_ticks`.
const REMOTE_SEEK_PATIENCE: Duration = Duration::from_secs(20);

fn jellyfin_client_from(sources: &server::sources::Sources) -> Option<JellyfinClient> {
    let server = sources.server.as_ref()?;
    if server.service != MusicService::Jellyfin {
        return None;
    }
    let token = server.access_token.as_deref().filter(|t| !t.is_empty())?;
    Some(JellyfinClient::new(
        &server.url,
        Some(token),
        &sources.device_id,
        server.user_id.as_deref(),
    ))
}

fn subsonic_client_from(
    sources: &server::sources::Sources,
) -> Option<(MusicService, SubsonicClient)> {
    let server = sources.server.as_ref()?;
    if !matches!(
        server.service,
        MusicService::Subsonic | MusicService::Custom
    ) {
        return None;
    }
    let user = server.user_id.as_deref().filter(|u| !u.is_empty())?;
    let pass = server.access_token.as_deref().filter(|t| !t.is_empty())?;
    Some((server.service, SubsonicClient::new(&server.url, user, pass)))
}

fn jellyfin_device_icon(session: &RemoteSession) -> api::schema::Icon {
    let haystack = format!("{} {}", session.client, session.device_name).to_ascii_lowercase();
    let class = if haystack.contains("android")
        || haystack.contains("ios")
        || haystack.contains("iphone")
        || haystack.contains("ipad")
        || haystack.contains("phone")
        || haystack.contains("finamp")
        || haystack.contains("mobile")
    {
        "fa-solid fa-mobile-screen"
    } else if haystack.contains("tv")
        || haystack.contains("roku")
        || haystack.contains("kodi")
        || haystack.contains("chromecast")
        || haystack.contains("fire")
    {
        "fa-solid fa-tv"
    } else if haystack.contains("speaker")
        || haystack.contains("sonos")
        || haystack.contains("audio")
    {
        "fa-solid fa-volume-high"
    } else {
        "fa-solid fa-computer"
    };
    api::schema::Icon::Class(class.to_string())
}

fn jellyfin_report(
    sources: &server::sources::Sources,
    session: &RemoteSession,
    completed: bool,
) -> ExternalReport {
    let track = session
        .now_playing_item
        .clone()
        .map(server::jellyfin::item_to_track);
    let cover_url = track.as_ref().and_then(|track| {
        server::cover::track(sources.server.as_ref(), track, 512)
            .map(|cover| cover.as_ref().to_string())
    });
    let play_state = session.play_state.as_ref();
    let position_ms = play_state
        .and_then(|state| state.position_ticks)
        .unwrap_or(0)
        / 10_000;
    let playing = session.now_playing_item.is_some() && !play_state.is_some_and(|s| s.is_paused);
    ExternalReport {
        track,
        position_ms,
        playing,
        completed,
        device: Some(session.display_name()),
        cover_url,
        route: None,
    }
}

#[derive(Default)]
struct JellyfinSinkState {
    selected: Option<String>,
    /// Bumped per selection, so letting go of one never clears the next.
    generation: u64,
    playing_key: Option<String>,
    poll: Option<tokio::task::JoinHandle<()>>,
}

/// Controls another Jellyfin client session selected from Kopuz's External
/// Devices picker.
pub struct JellyfinSink {
    me: OnceLock<Weak<Self>>,
    session: SessionHandle,
    state: Mutex<JellyfinSinkState>,
}

impl JellyfinSink {
    pub fn new(session: SessionHandle) -> Arc<Self> {
        let sink = Arc::new(Self {
            me: OnceLock::new(),
            session,
            state: Mutex::new(JellyfinSinkState::default()),
        });
        let _ = sink.me.set(Arc::downgrade(&sink));
        sink
    }

    fn arc(&self) -> Option<Arc<Self>> {
        self.me.get()?.upgrade()
    }

    fn with_state<T>(&self, edit: impl FnOnce(&mut JellyfinSinkState) -> T) -> T {
        match self.state.lock() {
            Ok(mut state) => edit(&mut state),
            Err(poisoned) => edit(&mut poisoned.into_inner()),
        }
    }

    fn client(&self) -> Option<JellyfinClient> {
        jellyfin_client_from(&self.session.sources())
    }

    fn require_client(&self) -> Result<JellyfinClient, ApiError> {
        self.client().ok_or_else(|| {
            ApiError::new(
                api::ErrorCode::SourceAuthExpired,
                "Jellyfin is not signed in",
            )
        })
    }

    fn require_selected(&self) -> Result<String, ApiError> {
        self.with_state(|state| state.selected.clone())
            .ok_or_else(|| ApiError::invalid_input("no Jellyfin remote device is selected"))
    }

    fn require_selected_with_gen(&self) -> Result<(String, u64), ApiError> {
        self.with_state(|state| {
            state
                .selected
                .clone()
                .map(|selected| (selected, state.generation))
        })
        .ok_or_else(|| ApiError::invalid_input("no Jellyfin remote device is selected"))
    }

    fn restart_poll(self: &Arc<Self>, run: bool, generation: u64) {
        let previous = self.with_state(|state| state.poll.take());
        if let Some(task) = previous {
            task.abort();
        }
        if !run {
            return;
        }
        let sink = self.clone();
        let handle = tokio::spawn(async move { sink.poll_session(generation).await });
        self.with_state(|state| {
            if state.generation == generation {
                state.poll = Some(handle);
            } else {
                handle.abort();
            }
        });
    }

    async fn poll_session(self: Arc<Self>, generation: u64) {
        let mut was_playing = false;
        let mut last_position_ms = 0u64;
        let mut last_duration_ms = 0u64;
        loop {
            tokio::time::sleep(REMOTE_POLL).await;
            let Some(session_id) = self.with_state(|state| {
                (state.generation == generation)
                    .then(|| state.selected.clone())
                    .flatten()
            }) else {
                return;
            };
            let Some(client) = self.client() else {
                let current = self.with_state(|state| {
                    if state.generation == generation {
                        state.selected = None;
                        state.playing_key = None;
                        true
                    } else {
                        false
                    }
                });
                if current {
                    self.session.detach_external_if(self.clone());
                }
                return;
            };
            let remote = match client.session_by_id(&session_id).await {
                Ok(Some(remote)) => remote,
                Ok(None) => {
                    let current = self.with_state(|state| {
                        if state.generation == generation {
                            state.selected = None;
                            state.playing_key = None;
                            true
                        } else {
                            false
                        }
                    });
                    if current {
                        self.session.detach_external_if(self.clone());
                    }
                    return;
                }
                Err(error) => {
                    tracing::debug!(%error, "Jellyfin remote session poll failed");
                    continue;
                }
            };
            if !self.with_state(|state| {
                state.generation == generation
                    && state.selected.as_deref() == Some(session_id.as_str())
            }) {
                return;
            }

            let ended_before =
                was_playing && last_duration_ms > 0 && last_position_ms + 5000 >= last_duration_ms;
            let now_ms = remote
                .play_state
                .as_ref()
                .and_then(|s| s.position_ticks)
                .unwrap_or(0)
                / 10_000;
            let duration_ms = remote
                .now_playing_item
                .as_ref()
                .and_then(|item| item.run_time_ticks)
                .unwrap_or(0)
                / 10_000;
            let playing = remote.now_playing_item.is_some()
                && !remote.play_state.as_ref().is_some_and(|s| s.is_paused);
            let at_end = remote.now_playing_item.is_none()
                || (duration_ms > 0 && now_ms + 1500 >= duration_ms);
            let completed = !playing && ended_before && at_end;

            let report = jellyfin_report(&self.session.sources(), &remote, completed);
            // A completed track is no longer playing; clear `playing_key` so
            // repeat-one or replaying the same song is not treated as a no-op.
            let next_key = (!completed)
                .then(|| report.track.as_ref().map(|t| t.id.key().into_owned()))
                .flatten();
            let current = self.with_state(|state| {
                if state.generation == generation {
                    state.playing_key = next_key;
                    true
                } else {
                    false
                }
            });
            if !current {
                return;
            }
            self.session.report_external(report);

            if completed {
                was_playing = false;
                last_position_ms = 0;
                continue;
            }
            was_playing = playing;
            last_position_ms = now_ms;
            last_duration_ms = duration_ms;
        }
    }
}

#[async_trait::async_trait]
impl ExternalDeviceController for JellyfinSink {
    async fn devices(&self) -> Result<Vec<ExternalDevice>, ApiError> {
        let client = self.require_client()?;
        let selected = self.with_state(|state| state.selected.clone());
        let sessions = client
            .controllable_sessions()
            .await
            .map_err(crate::sources::source_error)?;
        Ok(sessions
            .into_iter()
            .map(|session| ExternalDevice {
                active: selected.as_deref() == Some(session.id.as_str()),
                name: session.display_name(),
                icon: jellyfin_device_icon(&session),
                kind: session.client,
                id: session.id,
                output: None,
                picker: None,
            })
            .collect())
    }

    async fn select_device(&self, device_id: Option<String>) -> Result<(), ApiError> {
        let sink = self
            .arc()
            .ok_or_else(|| ApiError::internal("Jellyfin remote sink is no longer available"))?;
        let Some(session_id) = device_id else {
            let (generation, prev_selected, prev_poll) = self.with_state(|state| {
                state.generation = state.generation.wrapping_add(1);
                state.playing_key = None;
                (state.generation, state.selected.take(), state.poll.take())
            });
            if let Some(task) = prev_poll {
                task.abort();
            }
            if let Some(prev_id) = prev_selected
                && let Some(client) = self.client()
                && let Err(error) = client.send_playstate(&prev_id, "Stop", None).await
            {
                tracing::debug!(%error, "could not stop the Jellyfin device being let go");
            }
            if self.with_state(|state| state.generation == generation) {
                self.session.detach_external_if(sink);
            }
            return Ok(());
        };

        let client = self.require_client()?;
        let local_track_id = self
            .session
            .state()
            .track
            .as_ref()
            .and_then(|track| track.uid.strip_prefix("jellyfin:"))
            .map(str::to_string);

        let (generation, prev_poll) = self.with_state(|state| {
            state.selected = Some(session_id.clone());
            state.generation = state.generation.wrapping_add(1);
            state.playing_key = None;
            (state.generation, state.poll.take())
        });
        if let Some(task) = prev_poll {
            task.abort();
        }
        self.session.attach_external(sink.clone());

        if let Ok(Some(remote)) = client.session_by_id(&session_id).await {
            if !self.with_state(|state| state.generation == generation) {
                return Ok(());
            }
            if remote.now_playing_item.is_some() {
                let report = jellyfin_report(&self.session.sources(), &remote, false);
                if let Some(track) = report.track.as_ref() {
                    let key = track.id.key().into_owned();
                    self.with_state(|state| {
                        if state.generation == generation {
                            state.playing_key = Some(key);
                        }
                    });
                }
                self.session.report_external(report);
            } else if let Some(item_id) = local_track_id {
                let _ = client.send_play(&session_id, &[item_id], "PlayNow").await;
            }
        }

        if self.with_state(|state| state.generation == generation) {
            sink.restart_poll(true, generation);
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl ExternalPlayer for JellyfinSink {
    fn kind(&self) -> &'static str {
        "jellyfin"
    }

    fn service(&self) -> MusicService {
        MusicService::Jellyfin
    }

    async fn load(&self, track: &Track, _artwork: Option<String>) -> Result<(), ApiError> {
        let key = track.id.key().into_owned();
        if self.with_state(|state| state.playing_key.as_deref() == Some(key.as_str())) {
            return Ok(());
        }
        let (session_id, generation) = self.require_selected_with_gen()?;
        let client = self.require_client()?;
        client
            .send_play(&session_id, std::slice::from_ref(&key), "PlayNow")
            .await
            .map_err(crate::sources::source_error)?;
        self.with_state(|state| {
            if state.generation == generation {
                state.playing_key = Some(key);
            }
        });
        Ok(())
    }

    async fn resume(&self) -> Result<(), ApiError> {
        let session_id = self.require_selected()?;
        let client = self.require_client()?;
        client
            .send_playstate(&session_id, "Unpause", None)
            .await
            .map_err(crate::sources::source_error)
    }

    async fn pause(&self) -> Result<(), ApiError> {
        let session_id = self.require_selected()?;
        let client = self.require_client()?;
        client
            .send_playstate(&session_id, "Pause", None)
            .await
            .map_err(crate::sources::source_error)
    }

    async fn seek(&self, position_ms: u64) -> Result<(), ApiError> {
        let session_id = self.require_selected()?;
        let client = self.require_client()?;
        client
            .send_playstate(
                &session_id,
                "Seek",
                Some(position_ms.saturating_mul(10_000)),
            )
            .await
            .map_err(crate::sources::source_error)
    }

    async fn set_volume(&self, volume: f32) -> Result<(), ApiError> {
        let session_id = self.require_selected()?;
        let client = self.require_client()?;
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let percent = (volume * 100.0).round() as u8;
        let args = HashMap::from([("Volume".to_string(), percent.to_string())]);
        client
            .send_general_command(&session_id, "SetVolume", args)
            .await
            .map_err(crate::sources::source_error)
    }

    fn has_remote_queue(&self) -> bool {
        true
    }

    async fn next(&self) -> Result<(), ApiError> {
        let (session_id, generation) = self.require_selected_with_gen()?;
        let client = self.require_client()?;
        client
            .send_playstate(&session_id, "NextTrack", None)
            .await
            .map_err(crate::sources::source_error)?;
        if let Some(sink) = self.arc() {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(250)).await;
                if !sink.with_state(|state| state.generation == generation) {
                    return;
                }
                if let Ok(Some(remote)) = client.session_by_id(&session_id).await {
                    let report = jellyfin_report(&sink.session.sources(), &remote, false);
                    let next_key = report.track.as_ref().map(|t| t.id.key().into_owned());
                    let current = sink.with_state(|state| {
                        if state.generation == generation {
                            state.playing_key = next_key;
                            true
                        } else {
                            false
                        }
                    });
                    if current {
                        sink.session.report_external(report);
                    }
                }
            });
        }
        Ok(())
    }

    async fn previous(&self) -> Result<(), ApiError> {
        let (session_id, generation) = self.require_selected_with_gen()?;
        let client = self.require_client()?;
        client
            .send_playstate(&session_id, "PreviousTrack", None)
            .await
            .map_err(crate::sources::source_error)?;
        if let Some(sink) = self.arc() {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(250)).await;
                if !sink.with_state(|state| state.generation == generation) {
                    return;
                }
                if let Ok(Some(remote)) = client.session_by_id(&session_id).await {
                    let report = jellyfin_report(&sink.session.sources(), &remote, false);
                    let next_key = report.track.as_ref().map(|t| t.id.key().into_owned());
                    let current = sink.with_state(|state| {
                        if state.generation == generation {
                            state.playing_key = next_key;
                            true
                        } else {
                            false
                        }
                    });
                    if current {
                        sink.session.report_external(report);
                    }
                }
            });
        }
        Ok(())
    }

    async fn stop(&self) -> Result<(), ApiError> {
        self.with_state(|state| state.playing_key = None);
        let Ok(session_id) = self.require_selected() else {
            return Ok(());
        };
        let Ok(client) = self.require_client() else {
            return Ok(());
        };
        client
            .send_playstate(&session_id, "Stop", None)
            .await
            .map_err(crate::sources::source_error)
    }
}

/// Resolves when a network/offline status change arrives (or events lagged),
/// or returns `false` if the session event channel closed.
async fn wait_network_change(events: &mut broadcast::Receiver<ApiEvent>) -> bool {
    loop {
        match events.recv().await {
            Ok(ApiEvent::NetworkStatus(_)) | Err(broadcast::error::RecvError::Lagged(_)) => {
                return true;
            }
            Ok(_) => {}
            Err(broadcast::error::RecvError::Closed) => return false,
        }
    }
}

/// Keeps a Jellyfin `/socket` WebSocket alive whenever Jellyfin is the active
/// online source so phone/web Jellyfin clients can cast to and control Kopuz.
pub fn spawn_jellyfin_remote(
    session: &SessionHandle,
    library: Arc<LibraryService>,
    mut sources: watch::Receiver<Arc<server::sources::Sources>>,
) -> tokio::task::JoinHandle<()> {
    let session = session.clone();
    let offline = session.offline().clone();
    let mut events = session.subscribe();
    let replace_gen = Arc::new(AtomicU64::new(0));
    let additive_gen = Arc::new(AtomicU64::new(0));
    tokio::spawn(async move {
        let mut backoff = Duration::from_secs(2);
        loop {
            let client = {
                let current = sources.borrow();
                if offline.offline_mode() && crate::network::needs_internet(&current) {
                    None
                } else {
                    jellyfin_client_from(&current)
                }
            };

            let Some(client) = client else {
                backoff = Duration::from_secs(2);
                tokio::select! {
                    changed = sources.changed() => {
                        if changed.is_err() {
                            return;
                        }
                    }
                    alive = wait_network_change(&mut events) => {
                        if !alive {
                            return;
                        }
                    }
                }
                continue;
            };

            if let Err(error) = client.report_capabilities().await {
                tracing::debug!(%error, "could not report Jellyfin remote capabilities");
            }

            let session_ref = session.clone();
            let library_ref = library.clone();
            let dispatcher = JellyfinCommandDispatcher::new(
                session_ref,
                library_ref,
                client.clone(),
                replace_gen.clone(),
                additive_gen.clone(),
            );
            let socket_result = tokio::select! {
                res = client.run_remote_socket(|cmd| {
                    let dispatcher = dispatcher.clone();
                    async move {
                        dispatcher.dispatch(cmd).await;
                    }
                }) => Some(res),
                changed = sources.changed() => {
                    replace_gen.fetch_add(1, Ordering::AcqRel);
                    additive_gen.fetch_add(1, Ordering::AcqRel);
                    dispatcher.abort_all();
                    if changed.is_err() {
                        return;
                    }
                    None
                }
                alive = wait_network_change(&mut events) => {
                    if !alive {
                        dispatcher.abort_all();
                        return;
                    }
                    dispatcher.abort_all();
                    None
                }
            };
            dispatcher.abort_all();

            match socket_result {
                None => {
                    backoff = Duration::from_secs(2);
                }
                Some(Ok(())) => {
                    backoff = Duration::from_secs(2);
                    tokio::select! {
                        _ = tokio::time::sleep(backoff) => {}
                        changed = sources.changed() => {
                            if changed.is_err() {
                                return;
                            }
                        }
                        alive = wait_network_change(&mut events) => {
                            if !alive {
                                return;
                            }
                        }
                    }
                }
                Some(Err(error)) => {
                    tracing::debug!(%error, "Jellyfin remote WebSocket disconnected");
                    tokio::select! {
                        _ = tokio::time::sleep(backoff) => {}
                        changed = sources.changed() => {
                            if changed.is_err() {
                                return;
                            }
                            backoff = Duration::from_secs(2);
                            continue;
                        }
                        alive = wait_network_change(&mut events) => {
                            if !alive {
                                return;
                            }
                            backoff = Duration::from_secs(2);
                            continue;
                        }
                    }
                    backoff = (backoff * 2).min(Duration::from_secs(30));
                }
            }
        }
    })
}

struct PendingReplace {
    generation: u64,
    /// Initial `start_position_ticks` or a `Seek` received while this
    /// replacement was still fetching metadata (before `set_queue` committed).
    pending_seek_ticks: Option<u64>,
}

struct PendingReplaceGuard {
    generation: u64,
    pending_replace: Arc<std::sync::Mutex<Option<PendingReplace>>>,
    replace_done: Arc<tokio::sync::Notify>,
}

impl PendingReplaceGuard {
    fn settle(&self) -> Option<u64> {
        let seek = self.pending_replace.lock().ok().and_then(|mut slot| {
            slot.take_if(|pending| pending.generation == self.generation)
                .and_then(|pending| pending.pending_seek_ticks)
        });
        self.replace_done.notify_waiters();
        seek
    }
}

impl Drop for PendingReplaceGuard {
    fn drop(&mut self) {
        let cleared = self.pending_replace.lock().ok().is_some_and(|mut slot| {
            slot.take_if(|pending| pending.generation == self.generation)
                .is_some()
        });
        if cleared {
            self.replace_done.notify_waiters();
        }
    }
}

/// Coordinates inbound Jellyfin remote commands without stalling the WebSocket
/// read loop: replacement `Play` tasks abort prior replacements/on `Stop`/on
/// source switch, while additive `PlayNext`/`PlayLast` commands execute strictly
/// in arrival order on a sequential background worker and wait for any earlier
/// pending replacement to commit before appending.
#[derive(Clone)]
struct JellyfinCommandDispatcher {
    session: SessionHandle,
    library: Arc<LibraryService>,
    client: JellyfinClient,
    replace_gen: Arc<AtomicU64>,
    additive_gen: Arc<AtomicU64>,
    replace_task: Arc<std::sync::Mutex<Option<tokio::task::AbortHandle>>>,
    pending_replace: Arc<std::sync::Mutex<Option<PendingReplace>>>,
    replace_done: Arc<tokio::sync::Notify>,
    additive_tx: tokio::sync::mpsc::UnboundedSender<(u64, u64, JellyfinRemoteCommand)>,
    additive_worker: Arc<std::sync::Mutex<Option<tokio::task::AbortHandle>>>,
}

impl JellyfinCommandDispatcher {
    fn new(
        session: SessionHandle,
        library: Arc<LibraryService>,
        client: JellyfinClient,
        replace_gen: Arc<AtomicU64>,
        additive_gen: Arc<AtomicU64>,
    ) -> Self {
        let (additive_tx, mut additive_rx) =
            tokio::sync::mpsc::unbounded_channel::<(u64, u64, JellyfinRemoteCommand)>();
        let pending_replace: Arc<std::sync::Mutex<Option<PendingReplace>>> = Arc::default();
        let replace_done = Arc::new(tokio::sync::Notify::new());
        let worker_session = session.clone();
        let worker_library = library.clone();
        let worker_client = client.clone();
        let worker_gen = additive_gen.clone();
        let worker_pending = pending_replace.clone();
        let worker_done = replace_done.clone();
        let worker_handle = tokio::spawn(async move {
            while let Some((generation, required_replace_gen, cmd)) = additive_rx.recv().await {
                if worker_gen.load(Ordering::Acquire) != generation {
                    continue;
                }
                apply_jellyfin_additive_command(
                    &worker_session,
                    &worker_library,
                    &worker_client,
                    &worker_gen,
                    generation,
                    required_replace_gen,
                    &worker_pending,
                    &worker_done,
                    cmd,
                )
                .await;
            }
        });
        Self {
            session,
            library,
            client,
            replace_gen,
            additive_gen,
            replace_task: Arc::default(),
            pending_replace,
            replace_done,
            additive_tx,
            additive_worker: Arc::new(std::sync::Mutex::new(Some(worker_handle.abort_handle()))),
        }
    }

    fn abort_replace(&self) {
        if let Ok(mut slot) = self.replace_task.lock()
            && let Some(handle) = slot.take()
        {
            handle.abort();
        }
        if let Ok(mut slot) = self.pending_replace.lock()
            && slot.take().is_some()
        {
            self.replace_done.notify_waiters();
        }
    }

    fn abort_all(&self) {
        self.abort_replace();
        if let Ok(mut slot) = self.additive_worker.lock()
            && let Some(handle) = slot.take()
        {
            handle.abort();
        }
    }

    async fn dispatch(&self, command: JellyfinRemoteCommand) {
        match command {
            play @ JellyfinRemoteCommand::Play {
                play_command: JellyfinPlayCommand::PlayNext | JellyfinPlayCommand::PlayLast,
                ..
            } => {
                let generation = self.additive_gen.load(Ordering::Acquire);
                let required_replace_gen = self.replace_gen.load(Ordering::Acquire);
                let _ = self
                    .additive_tx
                    .send((generation, required_replace_gen, play));
            }
            play @ JellyfinRemoteCommand::Play { .. } => {
                self.abort_replace();
                // A newer replacement supersedes any earlier queued additive edits.
                self.additive_gen.fetch_add(1, Ordering::AcqRel);
                let generation = self.replace_gen.fetch_add(1, Ordering::AcqRel) + 1;
                let initial_seek_ticks = match &play {
                    JellyfinRemoteCommand::Play {
                        start_position_ticks,
                        ..
                    } => *start_position_ticks,
                    _ => None,
                };
                if let Ok(mut slot) = self.pending_replace.lock() {
                    *slot = Some(PendingReplace {
                        generation,
                        pending_seek_ticks: initial_seek_ticks,
                    });
                }
                self.replace_done.notify_waiters();
                let session = self.session.clone();
                let library = self.library.clone();
                let client = self.client.clone();
                let replace_gen = self.replace_gen.clone();
                let pending_replace = self.pending_replace.clone();
                let replace_done = self.replace_done.clone();
                let handle = tokio::spawn(async move {
                    let guard = PendingReplaceGuard {
                        generation,
                        pending_replace,
                        replace_done,
                    };
                    apply_jellyfin_replace_command(
                        &session,
                        &library,
                        &client,
                        &replace_gen,
                        generation,
                        &guard,
                        play,
                    )
                    .await;
                });
                if let Ok(mut slot) = self.replace_task.lock() {
                    *slot = Some(handle.abort_handle());
                }
            }
            JellyfinRemoteCommand::Playstate {
                command: JellyfinPlaystateCommand::Seek,
                seek_position_ticks,
            } => {
                // Retain a Seek received while a replacement is still fetching
                // metadata so it lands on the replacement's loading token
                // instead of scrubbing the outgoing track.
                let captured_by_pending =
                    self.pending_replace.lock().ok().is_some_and(|mut slot| {
                        if let Some(pending) = slot.as_mut() {
                            pending.pending_seek_ticks = seek_position_ticks;
                            true
                        } else {
                            false
                        }
                    });
                if captured_by_pending {
                    return;
                }
                let generation = self.replace_gen.load(Ordering::Acquire);
                apply_jellyfin_command(
                    &self.session,
                    &self.library,
                    &self.client,
                    &self.replace_gen,
                    generation,
                    JellyfinRemoteCommand::Playstate {
                        command: JellyfinPlaystateCommand::Seek,
                        seek_position_ticks,
                    },
                )
                .await;
            }
            other => {
                let state = self.session.state();
                let has_pending_replace = self
                    .pending_replace
                    .lock()
                    .ok()
                    .is_some_and(|slot| slot.is_some());
                let pauses = matches!(
                    other,
                    JellyfinRemoteCommand::Playstate {
                        command: JellyfinPlaystateCommand::Pause,
                        ..
                    }
                ) || (matches!(
                    other,
                    JellyfinRemoteCommand::Playstate {
                        command: JellyfinPlaystateCommand::PlayPause,
                        ..
                    }
                ) && (state.phase == api::Phase::Playing
                    || matches!(state.intent, api::Intent::Loading { .. })
                    || has_pending_replace));
                let stops = matches!(
                    other,
                    JellyfinRemoteCommand::Playstate {
                        command: JellyfinPlaystateCommand::Stop,
                        ..
                    }
                );
                if stops {
                    self.replace_gen.fetch_add(1, Ordering::AcqRel);
                    self.additive_gen.fetch_add(1, Ordering::AcqRel);
                    self.abort_replace();
                    self.replace_done.notify_waiters();
                } else if pauses {
                    // Cancel pending PlayNow so it cannot start playback after
                    // Pause without discarding queued additive edits.
                    self.replace_gen.fetch_add(1, Ordering::AcqRel);
                    self.abort_replace();
                }
                let generation = self.replace_gen.load(Ordering::Acquire);
                apply_jellyfin_command(
                    &self.session,
                    &self.library,
                    &self.client,
                    &self.replace_gen,
                    generation,
                    other,
                )
                .await;
            }
        }
    }
}

async fn apply_jellyfin_replace_command(
    session: &SessionHandle,
    library: &LibraryService,
    client: &JellyfinClient,
    replace_gen: &AtomicU64,
    generation: u64,
    guard: &PendingReplaceGuard,
    command: JellyfinRemoteCommand,
) {
    let JellyfinRemoteCommand::Play {
        item_ids,
        play_command,
        start_index,
        ..
    } = command
    else {
        return;
    };
    if item_ids.is_empty() {
        let _ = guard.settle();
        return;
    }
    if play_command == JellyfinPlayCommand::PlayInstantMix {
        if replace_gen.load(Ordering::Acquire) != generation {
            let _ = guard.settle();
            return;
        }
        let request = SetQueueRequest {
            mode: QueueMode::Replace,
            context: QueueContext::TrackRadio {
                key: item_ids[0].clone(),
            },
            start_index: None,
            shuffle: None,
        };
        let mut events = session.subscribe();
        let ok = session.set_queue(request).await.is_ok();
        let effective_seek_ticks = guard.settle();
        if ok && let Some(ticks) = effective_seek_ticks.filter(|ticks| *ticks > 0) {
            let state = session.state();
            let expected = match state.intent {
                Intent::Committed { token } | Intent::Loading { token, .. } => Some(token),
                Intent::Stopped => None,
            };
            if let Some(expected_token) = expected {
                seek_after_commit(
                    session,
                    &mut events,
                    expected_token,
                    ticks / 10_000,
                    replace_gen,
                    generation,
                )
                .await;
            }
        }
        return;
    }
    let fetched: Vec<Track> = futures_util::stream::iter(item_ids.iter().take(50).cloned())
        .map(|id| async move {
            client
                .get_item(&id)
                .await
                .ok()
                .map(server::jellyfin::item_to_track)
        })
        .buffered(REMOTE_FETCH_CONCURRENCY)
        .filter_map(std::future::ready)
        .collect()
        .await;
    if replace_gen.load(Ordering::Acquire) != generation {
        let _ = guard.settle();
        return;
    }
    if !fetched.is_empty() {
        library.register_transient(&fetched);
    }
    let (shuffle, index) = match play_command {
        JellyfinPlayCommand::PlayShuffle => (Some(true), Some(0)),
        _ => (None, Some(start_index.unwrap_or(0) as u32)),
    };
    let request = SetQueueRequest {
        mode: QueueMode::Replace,
        context: QueueContext::Tracks { keys: item_ids },
        start_index: index,
        shuffle,
    };
    let mut events = session.subscribe();
    let ok = session.set_queue(request).await.is_ok();
    // Release any waiting additive commands immediately after `set_queue`
    // commits (before awaiting post-commit seek), capturing any Seek that
    // arrived during metadata fetch.
    let effective_seek_ticks = guard.settle();
    if ok && let Some(ticks) = effective_seek_ticks.filter(|ticks| *ticks > 0) {
        let state = session.state();
        let expected = match state.intent {
            Intent::Committed { token } | Intent::Loading { token, .. } => Some(token),
            Intent::Stopped => None,
        };
        if let Some(expected_token) = expected {
            seek_after_commit(
                session,
                &mut events,
                expected_token,
                ticks / 10_000,
                replace_gen,
                generation,
            )
            .await;
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn apply_jellyfin_additive_command(
    session: &SessionHandle,
    library: &LibraryService,
    client: &JellyfinClient,
    additive_gen: &AtomicU64,
    generation: u64,
    required_replace_gen: u64,
    pending_replace: &std::sync::Mutex<Option<PendingReplace>>,
    replace_done: &tokio::sync::Notify,
    command: JellyfinRemoteCommand,
) {
    let JellyfinRemoteCommand::Play {
        item_ids,
        play_command,
        ..
    } = command
    else {
        return;
    };
    if item_ids.is_empty() {
        return;
    }
    // Fetch metadata concurrently with any in-flight replacement, then wait
    // for that replacement to commit before appending so the replacement cannot
    // erase this additive edit.
    let fetched: Vec<Track> = futures_util::stream::iter(item_ids.iter().take(50).cloned())
        .map(|id| async move {
            client
                .get_item(&id)
                .await
                .ok()
                .map(server::jellyfin::item_to_track)
        })
        .buffered(REMOTE_FETCH_CONCURRENCY)
        .filter_map(std::future::ready)
        .collect()
        .await;
    loop {
        let notified = replace_done.notified();
        tokio::pin!(notified);
        if additive_gen.load(Ordering::Acquire) != generation {
            return;
        }
        let waiting = pending_replace.lock().ok().is_some_and(|slot| {
            slot.as_ref()
                .is_some_and(|pending| pending.generation == required_replace_gen)
        });
        if !waiting {
            break;
        }
        notified.await;
    }
    if additive_gen.load(Ordering::Acquire) != generation {
        return;
    }
    if !fetched.is_empty() {
        library.register_transient(&fetched);
    }
    let mode = match play_command {
        JellyfinPlayCommand::PlayNext => QueueMode::PlayNext,
        _ => QueueMode::Append,
    };
    let request = SetQueueRequest {
        mode,
        context: QueueContext::Tracks { keys: item_ids },
        start_index: None,
        shuffle: None,
    };
    let _ = session.set_queue(request).await;
}

/// Dispatches an inbound Jellyfin remote command without stalling the WebSocket
/// read loop: `Play` metadata fetches and post-load seeking run asynchronously.
#[cfg(test)]
async fn dispatch_jellyfin_command(
    session: SessionHandle,
    library: Arc<LibraryService>,
    client: JellyfinClient,
    play_gen: Arc<AtomicU64>,
    command: JellyfinRemoteCommand,
) {
    let dispatcher =
        JellyfinCommandDispatcher::new(session, library, client, play_gen.clone(), play_gen);
    dispatcher.dispatch(command).await;
}

async fn apply_jellyfin_command(
    session: &SessionHandle,
    library: &LibraryService,
    client: &JellyfinClient,
    play_gen: &AtomicU64,
    generation: u64,
    command: JellyfinRemoteCommand,
) {
    match command {
        JellyfinRemoteCommand::Play {
            item_ids,
            play_command,
            start_index,
            start_position_ticks,
        } => {
            if item_ids.is_empty() {
                return;
            }
            if play_command == JellyfinPlayCommand::PlayInstantMix {
                if play_gen.load(Ordering::Acquire) != generation {
                    return;
                }
                let request = SetQueueRequest {
                    mode: QueueMode::Replace,
                    context: QueueContext::TrackRadio {
                        key: item_ids[0].clone(),
                    },
                    start_index: None,
                    shuffle: None,
                };
                let _ = session.set_queue(request).await;
                return;
            }
            // Fetch metadata concurrently with bounded fan-out so remote cast
            // works for freshly added server tracks without stalling the socket.
            let fetched: Vec<Track> = futures_util::stream::iter(item_ids.iter().take(50).cloned())
                .map(|id| async move {
                    client
                        .get_item(&id)
                        .await
                        .ok()
                        .map(server::jellyfin::item_to_track)
                })
                .buffered(REMOTE_FETCH_CONCURRENCY)
                .filter_map(std::future::ready)
                .collect()
                .await;
            if play_gen.load(Ordering::Acquire) != generation {
                return;
            }
            if !fetched.is_empty() {
                library.register_transient(&fetched);
            }
            let (mode, shuffle, index) = match play_command {
                JellyfinPlayCommand::PlayNext => (QueueMode::PlayNext, None, None),
                JellyfinPlayCommand::PlayLast => (QueueMode::Append, None, None),
                JellyfinPlayCommand::PlayShuffle => (QueueMode::Replace, Some(true), Some(0)),
                JellyfinPlayCommand::PlayNow | JellyfinPlayCommand::PlayInstantMix => (
                    QueueMode::Replace,
                    None,
                    Some(start_index.unwrap_or(0) as u32),
                ),
            };
            let request = SetQueueRequest {
                mode,
                context: QueueContext::Tracks { keys: item_ids },
                start_index: index,
                shuffle,
            };
            let mut events = session.subscribe();
            if session.set_queue(request).await.is_ok()
                && let Some(ticks) = start_position_ticks.filter(|ticks| *ticks > 0)
                && mode == QueueMode::Replace
            {
                let state = session.state();
                let expected = match state.intent {
                    Intent::Committed { token } | Intent::Loading { token, .. } => Some(token),
                    Intent::Stopped => None,
                };
                if let Some(expected_token) = expected {
                    seek_after_commit(
                        session,
                        &mut events,
                        expected_token,
                        ticks / 10_000,
                        play_gen,
                        generation,
                    )
                    .await;
                }
            }
        }
        JellyfinRemoteCommand::Playstate {
            command,
            seek_position_ticks,
        } => {
            if let Some(cmd) = map_playstate(command, seek_position_ticks) {
                let _ = session.player_command(cmd).await;
            }
        }
        JellyfinRemoteCommand::General(cmd) => {
            let state = session.state();
            if let Some(player_cmd) = map_general(cmd, state.volume, state.muted) {
                let _ = session.player_command(player_cmd).await;
            }
        }
    }
}

/// Waits for `expected_token` to commit and play before seeking, aborting
/// immediately if playback stops, switches tracks, or another remote `Play`
/// supersedes this one.
async fn seek_after_commit(
    session: &SessionHandle,
    events: &mut broadcast::Receiver<ApiEvent>,
    expected_token: u64,
    position_ms: u64,
    play_gen: &AtomicU64,
    generation: u64,
) {
    enum Outcome {
        Ready,
        Aborted,
        Wait,
    }
    let inspect = |state: &PlayerState| -> Outcome {
        if play_gen.load(Ordering::Acquire) != generation {
            return Outcome::Aborted;
        }
        match state.intent {
            Intent::Stopped => Outcome::Aborted,
            Intent::Committed { token } if token == expected_token => {
                if state.phase == Phase::Playing {
                    Outcome::Ready
                } else {
                    Outcome::Wait
                }
            }
            Intent::Loading { token, .. } if token == expected_token => Outcome::Wait,
            _ => Outcome::Aborted,
        }
    };
    let committed = tokio::time::timeout(REMOTE_SEEK_PATIENCE, async {
        loop {
            match inspect(&session.state()) {
                Outcome::Ready => return true,
                Outcome::Aborted => return false,
                Outcome::Wait => {}
            }
            if let Err(broadcast::error::RecvError::Closed) = events.recv().await {
                return false;
            }
        }
    })
    .await;
    if matches!(committed, Ok(true)) {
        let _ = session
            .player_command(PlayerCommand::Seek {
                position_ms,
                expected_token: Some(expected_token),
            })
            .await;
    }
}

fn map_playstate(
    command: JellyfinPlaystateCommand,
    seek_position_ticks: Option<u64>,
) -> Option<PlayerCommand> {
    Some(match command {
        JellyfinPlaystateCommand::Stop => PlayerCommand::Stop,
        JellyfinPlaystateCommand::Pause => PlayerCommand::Pause,
        JellyfinPlaystateCommand::Unpause => PlayerCommand::Play,
        JellyfinPlaystateCommand::PlayPause => PlayerCommand::Toggle,
        JellyfinPlaystateCommand::NextTrack => PlayerCommand::Next,
        JellyfinPlaystateCommand::PreviousTrack => PlayerCommand::Previous,
        JellyfinPlaystateCommand::Seek => PlayerCommand::Seek {
            position_ms: seek_position_ticks? / 10_000,
            expected_token: None,
        },
    })
}

fn map_general(
    command: JellyfinGeneralCommand,
    current_volume: f32,
    currently_muted: bool,
) -> Option<PlayerCommand> {
    Some(match command {
        JellyfinGeneralCommand::SetVolume(percent) => PlayerCommand::SetVolume {
            volume: (f32::from(percent) / 100.0).clamp(0.0, 1.0),
        },
        JellyfinGeneralCommand::Mute => PlayerCommand::SetMuted { muted: true },
        JellyfinGeneralCommand::Unmute => PlayerCommand::SetMuted { muted: false },
        JellyfinGeneralCommand::ToggleMute => PlayerCommand::SetMuted {
            muted: !currently_muted,
        },
        JellyfinGeneralCommand::VolumeUp => PlayerCommand::SetVolume {
            volume: (current_volume + 0.05).min(1.0),
        },
        JellyfinGeneralCommand::VolumeDown => PlayerCommand::SetVolume {
            volume: (current_volume - 0.05).max(0.0),
        },
        JellyfinGeneralCommand::SetRepeatMode(mode) => {
            let loop_mode = match mode.as_str() {
                "RepeatAll" => LoopMode::Queue,
                "RepeatOne" => LoopMode::Track,
                _ => LoopMode::None,
            };
            PlayerCommand::SetMode {
                shuffle: None,
                loop_mode: Some(loop_mode),
            }
        }
        JellyfinGeneralCommand::SetShuffleQueue(mode) => {
            let shuffle = mode.eq_ignore_ascii_case("Shuffle");
            PlayerCommand::SetMode {
                shuffle: Some(shuffle),
                loop_mode: None,
            }
        }
    })
}

#[derive(Default)]
struct JukeboxState {
    selected: bool,
    /// Bumped per selection, so letting go of one never clears the next.
    generation: u64,
    playing_key: Option<String>,
    poll: Option<tokio::task::JoinHandle<()>>,
}

/// Controls a Subsonic / OpenSubsonic server's Jukebox audio output through
/// Kopuz's External Devices picker when the signed-in user has `jukeboxRole`.
pub struct SubsonicJukeboxSink {
    me: OnceLock<Weak<Self>>,
    session: SessionHandle,
    state: Mutex<JukeboxState>,
}

fn jukebox_report(
    service: MusicService,
    sources: &server::sources::Sources,
    playlist: &SubsonicJukeboxPlaylist,
    completed: bool,
) -> ExternalReport {
    let current = playlist
        .current_index
        .and_then(|idx| usize::try_from(idx).ok())
        .and_then(|idx| playlist.entry.get(idx))
        .cloned();
    let track = current.map(|song| server::subsonic::song_to_track(service, song, None));
    let cover_url = track.as_ref().and_then(|track| {
        server::cover::track(sources.server.as_ref(), track, 512)
            .map(|cover| cover.as_ref().to_string())
    });
    let position_ms = playlist.position.unwrap_or(0).saturating_mul(1000);
    ExternalReport {
        track,
        position_ms,
        playing: playlist.playing,
        completed,
        device: Some("Server Jukebox".to_string()),
        cover_url,
        route: None,
    }
}

impl SubsonicJukeboxSink {
    pub fn new(session: SessionHandle) -> Arc<Self> {
        let sink = Arc::new(Self {
            me: OnceLock::new(),
            session,
            state: Mutex::new(JukeboxState::default()),
        });
        let _ = sink.me.set(Arc::downgrade(&sink));
        sink
    }

    fn arc(&self) -> Option<Arc<Self>> {
        self.me.get()?.upgrade()
    }

    fn with_state<T>(&self, edit: impl FnOnce(&mut JukeboxState) -> T) -> T {
        match self.state.lock() {
            Ok(mut state) => edit(&mut state),
            Err(poisoned) => edit(&mut poisoned.into_inner()),
        }
    }

    fn client(&self) -> Option<(MusicService, SubsonicClient)> {
        subsonic_client_from(&self.session.sources())
    }

    fn require_client(&self) -> Result<(MusicService, SubsonicClient), ApiError> {
        self.client().ok_or_else(|| {
            ApiError::new(
                api::ErrorCode::SourceAuthExpired,
                "Subsonic is not signed in",
            )
        })
    }

    fn restart_poll(self: &Arc<Self>, run: bool, generation: u64) {
        let previous = self.with_state(|state| state.poll.take());
        if let Some(task) = previous {
            task.abort();
        }
        if !run {
            return;
        }
        let sink = self.clone();
        let handle = tokio::spawn(async move { sink.poll_jukebox(generation).await });
        self.with_state(|state| {
            if state.generation == generation {
                state.poll = Some(handle);
            } else {
                handle.abort();
            }
        });
    }

    async fn poll_jukebox(self: Arc<Self>, generation: u64) {
        let mut was_playing = false;
        let mut last_position_ms = 0u64;
        let mut last_duration_ms = 0u64;
        loop {
            tokio::time::sleep(REMOTE_POLL).await;
            if !self.with_state(|state| state.selected && state.generation == generation) {
                return;
            }
            let Some((service, client)) = self.client() else {
                let current = self.with_state(|state| {
                    if state.generation == generation {
                        state.selected = false;
                        state.playing_key = None;
                        true
                    } else {
                        false
                    }
                });
                if current {
                    self.session.detach_external_if(self.clone());
                }
                return;
            };
            let playlist = match client.jukebox_get().await {
                Ok(playlist) => playlist,
                Err(error) => {
                    tracing::debug!(%error, "Subsonic jukebox poll failed");
                    continue;
                }
            };
            if !self.with_state(|state| state.selected && state.generation == generation) {
                return;
            }
            let ended_before =
                was_playing && last_duration_ms > 0 && last_position_ms + 5000 >= last_duration_ms;
            let report = jukebox_report(service, &self.session.sources(), &playlist, false);
            let duration_ms = report
                .track
                .as_ref()
                .map(|t| t.duration.saturating_mul(1000))
                .unwrap_or(0);
            let at_end = report.position_ms == 0
                || (duration_ms > 0 && report.position_ms + 1500 >= duration_ms);
            let completed = !report.playing && ended_before && at_end;
            let final_report = ExternalReport {
                completed,
                ..report
            };
            // A completed track is no longer playing; clear `playing_key` so
            // repeat-one or replaying the same song is not treated as a no-op.
            let next_key = (!completed)
                .then(|| final_report.track.as_ref().map(|t| t.id.key().into_owned()))
                .flatten();
            let current = self.with_state(|state| {
                if state.generation == generation {
                    state.playing_key = next_key;
                    true
                } else {
                    false
                }
            });
            if !current {
                return;
            }
            let now_playing = final_report.playing;
            let now_position = final_report.position_ms;
            self.session.report_external(final_report);

            if completed {
                was_playing = false;
                last_position_ms = 0;
                continue;
            }
            was_playing = now_playing;
            last_position_ms = now_position;
            last_duration_ms = duration_ms;
        }
    }
}

#[async_trait::async_trait]
impl ExternalDeviceController for SubsonicJukeboxSink {
    async fn devices(&self) -> Result<Vec<ExternalDevice>, ApiError> {
        let (_, client) = self.require_client()?;
        let allowed = client
            .get_user()
            .await
            .map_err(crate::sources::source_error)?
            .is_some_and(|user| user.jukebox_role);
        if !allowed {
            return Ok(Vec::new());
        }
        let selected = self.with_state(|state| state.selected);
        Ok(vec![ExternalDevice {
            id: SUBSONIC_JUKEBOX_ID.to_string(),
            name: "Server Jukebox".to_string(),
            kind: "Jukebox".to_string(),
            icon: api::schema::Icon::Class("fa-solid fa-volume-high".to_string()),
            active: selected,
            output: None,
            picker: None,
        }])
    }

    async fn select_device(&self, device_id: Option<String>) -> Result<(), ApiError> {
        let sink = self
            .arc()
            .ok_or_else(|| ApiError::internal("Subsonic jukebox sink is no longer available"))?;
        if device_id.is_none() {
            let (was_selected, generation, prev_poll) = self.with_state(|state| {
                let was_selected = state.selected;
                state.selected = false;
                state.playing_key = None;
                state.generation = state.generation.wrapping_add(1);
                (was_selected, state.generation, state.poll.take())
            });
            if let Some(task) = prev_poll {
                task.abort();
            }
            if was_selected
                && let Some((_, client)) = self.client()
                && let Err(error) = client.jukebox_stop().await
            {
                tracing::debug!(%error, "could not stop the jukebox being let go");
            }
            if self.with_state(|state| state.generation == generation) {
                self.session.detach_external_if(sink);
            }
            return Ok(());
        }

        let (service, client) = self.require_client()?;
        let local_track_id = self.session.state().track.as_ref().and_then(|track| {
            track
                .uid
                .strip_prefix("subsonic:")
                .or_else(|| track.uid.strip_prefix("custom:"))
                .map(str::to_string)
        });

        let (generation, prev_poll) = self.with_state(|state| {
            state.selected = true;
            state.generation = state.generation.wrapping_add(1);
            state.playing_key = None;
            (state.generation, state.poll.take())
        });
        if let Some(task) = prev_poll {
            task.abort();
        }
        self.session.attach_external(sink.clone());

        if let Ok(playlist) = client.jukebox_get().await {
            if !self.with_state(|state| state.generation == generation) {
                return Ok(());
            }
            if playlist.playing && !playlist.entry.is_empty() {
                let report = jukebox_report(service, &self.session.sources(), &playlist, false);
                if let Some(track) = report.track.as_ref() {
                    let key = track.id.key().into_owned();
                    self.with_state(|state| {
                        if state.generation == generation {
                            state.playing_key = Some(key);
                        }
                    });
                }
                self.session.report_external(report);
            } else if let Some(item_id) = local_track_id {
                let _ = client.jukebox_set(&[item_id]).await;
                let _ = client.jukebox_start().await;
            }
        }

        if self.with_state(|state| state.generation == generation) {
            sink.restart_poll(true, generation);
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl ExternalPlayer for SubsonicJukeboxSink {
    fn kind(&self) -> &'static str {
        "subsonic_jukebox"
    }

    fn service(&self) -> MusicService {
        MusicService::Subsonic
    }

    fn handles_service(&self, service: MusicService) -> bool {
        matches!(service, MusicService::Subsonic | MusicService::Custom)
    }

    async fn load(&self, track: &Track, _artwork: Option<String>) -> Result<(), ApiError> {
        let key = track.id.key().into_owned();
        let (already_playing, generation) = self.with_state(|state| {
            (
                state.playing_key.as_deref() == Some(key.as_str()),
                state.generation,
            )
        });
        if already_playing {
            return Ok(());
        }
        let (_, client) = self.require_client()?;
        client
            .jukebox_set(std::slice::from_ref(&key))
            .await
            .map_err(crate::sources::source_error)?;
        client
            .jukebox_start()
            .await
            .map_err(crate::sources::source_error)?;
        self.with_state(|state| {
            if state.generation == generation {
                state.playing_key = Some(key);
            }
        });
        Ok(())
    }

    async fn resume(&self) -> Result<(), ApiError> {
        let (_, client) = self.require_client()?;
        client
            .jukebox_start()
            .await
            .map(|_| ())
            .map_err(crate::sources::source_error)
    }

    async fn pause(&self) -> Result<(), ApiError> {
        let (_, client) = self.require_client()?;
        client
            .jukebox_stop()
            .await
            .map(|_| ())
            .map_err(crate::sources::source_error)
    }

    async fn seek(&self, _position_ms: u64) -> Result<(), ApiError> {
        // Subsonic's jukeboxControl.view API has no seek action.
        Ok(())
    }

    async fn set_volume(&self, volume: f32) -> Result<(), ApiError> {
        let (_, client) = self.require_client()?;
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        client
            .jukebox_set_gain(volume)
            .await
            .map(|_| ())
            .map_err(crate::sources::source_error)
    }

    fn has_remote_queue(&self) -> bool {
        true
    }

    async fn next(&self) -> Result<(), ApiError> {
        let (_, client) = self.require_client()?;
        let playlist = client
            .jukebox_get()
            .await
            .map_err(crate::sources::source_error)?;
        let current = playlist
            .current_index
            .and_then(|idx| usize::try_from(idx).ok())
            .unwrap_or(0);
        if current + 1 < playlist.entry.len() {
            client
                .jukebox_skip(current + 1)
                .await
                .map_err(crate::sources::source_error)?;
        }
        Ok(())
    }

    async fn previous(&self) -> Result<(), ApiError> {
        let (_, client) = self.require_client()?;
        let playlist = client
            .jukebox_get()
            .await
            .map_err(crate::sources::source_error)?;
        let current = playlist
            .current_index
            .and_then(|idx| usize::try_from(idx).ok())
            .unwrap_or(0);
        if current > 0 {
            client
                .jukebox_skip(current - 1)
                .await
                .map_err(crate::sources::source_error)?;
        }
        Ok(())
    }

    async fn stop(&self) -> Result<(), ApiError> {
        self.with_state(|state| state.playing_key = None);
        let Ok((_, client)) = self.require_client() else {
            return Ok(());
        };
        client
            .jukebox_stop()
            .await
            .map(|_| ())
            .map_err(crate::sources::source_error)
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    async fn mock_http(
        routes: HashMap<&'static str, (u16, String)>,
    ) -> (String, Arc<Mutex<Vec<(String, String, String)>>>) {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = vec![0u8; 32 * 1024];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
                let (head, body_part) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
                let mut words = head.split_whitespace();
                let method = words.next().unwrap_or_default().to_string();
                let target = words.next().unwrap_or_default().to_string();
                recorded
                    .lock()
                    .unwrap()
                    .push((method, target.clone(), body_part.to_string()));
                let path = target.split('?').next().unwrap_or_default();
                let (status, body) = routes.get(path).cloned().unwrap_or((404, String::new()));
                let reply = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        });
        (format!("http://{addr}"), seen)
    }

    #[test]
    fn maps_jellyfin_playstate_and_general_commands() {
        assert_eq!(
            map_playstate(JellyfinPlaystateCommand::PlayPause, None),
            Some(PlayerCommand::Toggle)
        );
        assert_eq!(
            map_playstate(JellyfinPlaystateCommand::Seek, Some(123_450_000)),
            Some(PlayerCommand::Seek {
                position_ms: 12_345,
                expected_token: None,
            })
        );
        assert_eq!(
            map_general(JellyfinGeneralCommand::SetVolume(50), 1.0, false),
            Some(PlayerCommand::SetVolume { volume: 0.5 })
        );
        assert_eq!(
            map_general(JellyfinGeneralCommand::ToggleMute, 0.5, false),
            Some(PlayerCommand::SetMuted { muted: true })
        );
        assert_eq!(
            map_general(
                JellyfinGeneralCommand::SetRepeatMode("RepeatOne".into()),
                0.5,
                false
            ),
            Some(PlayerCommand::SetMode {
                shuffle: None,
                loop_mode: Some(LoopMode::Track),
            })
        );
        assert_eq!(
            map_general(
                JellyfinGeneralCommand::SetShuffleQueue("Shuffle".into()),
                0.5,
                false
            ),
            Some(PlayerCommand::SetMode {
                shuffle: Some(true),
                loop_mode: None,
            })
        );
    }

    #[tokio::test]
    async fn jellyfin_controllable_sessions_filters_self_and_sends_commands() {
        let (url, seen) = mock_http(HashMap::from([
            (
                "/Sessions",
                (
                    200,
                    serde_json::json!([
                        {
                            "Id": "sess-self",
                            "DeviceId": "own-dev",
                            "DeviceName": "Kopuz",
                            "Client": "Kopuz",
                            "SupportsRemoteControl": true,
                            "PlayableMediaTypes": ["Audio"]
                        },
                        {
                            "Id": "sess-pc",
                            "DeviceId": "pc-dev",
                            "DeviceName": "Living Room PC",
                            "Client": "Jellyfin Web",
                            "SupportsRemoteControl": true,
                            "PlayableMediaTypes": ["Audio", "Video"]
                        },
                        {
                            "Id": "sess-locked",
                            "DeviceId": "locked-dev",
                            "DeviceName": "Locked",
                            "Client": "Web",
                            "SupportsRemoteControl": false,
                            "PlayableMediaTypes": ["Audio"]
                        }
                    ])
                    .to_string(),
                ),
            ),
            ("/Sessions/sess-pc/Playing", (204, String::new())),
            ("/Sessions/sess-pc/Playing/Pause", (204, String::new())),
            ("/Sessions/sess-pc/Command", (204, String::new())),
        ]))
        .await;

        let client = JellyfinClient::new(&url, Some("tok"), "own-dev", Some("u1"));
        let sessions = client.controllable_sessions().await.expect("sessions");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, "sess-pc");
        assert_eq!(sessions[0].display_name(), "Living Room PC (Jellyfin Web)");

        client
            .send_play("sess-pc", &["track-1".into()], "PlayNow")
            .await
            .expect("send play");
        client
            .send_playstate("sess-pc", "Pause", None)
            .await
            .expect("pause");
        client
            .send_general_command(
                "sess-pc",
                "SetVolume",
                HashMap::from([("Volume".into(), "70".into())]),
            )
            .await
            .expect("volume");

        let requests = seen.lock().unwrap().clone();
        assert!(requests.iter().any(|(m, path, _)| {
            m == "POST" && path == "/Sessions/sess-pc/Playing?PlayCommand=PlayNow&ItemIds=track-1"
        }));
        assert!(
            requests
                .iter()
                .any(|(m, path, _)| m == "POST" && path == "/Sessions/sess-pc/Playing/Pause")
        );
        assert!(requests.iter().any(|(m, path, body)| {
            m == "POST" && path == "/Sessions/sess-pc/Command" && body.contains("\"SetVolume\"")
        }));
    }

    #[tokio::test]
    async fn subsonic_jukebox_client_checks_role_and_dispatches_actions() {
        let ok = |data: serde_json::Value| {
            let mut resp = serde_json::json!({ "status": "ok", "version": "1.16.1" });
            if let (Some(r), Some(d)) = (resp.as_object_mut(), data.as_object()) {
                r.extend(d.clone());
            }
            (
                200,
                serde_json::json!({ "subsonic-response": resp }).to_string(),
            )
        };
        let (url, seen) = mock_http(HashMap::from([
            (
                "/rest/getUser.view",
                ok(serde_json::json!({ "user": { "username": "alice", "jukeboxRole": true } })),
            ),
            (
                "/rest/jukeboxControl.view",
                ok(serde_json::json!({
                    "jukeboxStatus": { "currentIndex": 0, "playing": true, "gain": 0.75, "position": 12 }
                })),
            ),
        ]))
        .await;

        let client = SubsonicClient::new(&url, "alice", "pw");
        let user = client.get_user().await.expect("user").expect("present");
        assert!(user.jukebox_role);

        let status = client.jukebox_set(&["s-1".into()]).await.expect("set");
        assert!(status.playing);
        client.jukebox_start().await.expect("start");
        client.jukebox_set_gain(0.5).await.expect("gain");

        let requests = seen.lock().unwrap().clone();
        assert!(requests.iter().any(|(_, path, _)| {
            path.starts_with("/rest/jukeboxControl.view?")
                && path.contains("action=set")
                && path.contains("id=s-1")
        }));
        assert!(requests.iter().any(|(_, path, _)| {
            path.starts_with("/rest/jukeboxControl.view?") && path.contains("action=start")
        }));
        assert!(requests.iter().any(|(_, path, _)| {
            path.starts_with("/rest/jukeboxControl.view?")
                && path.contains("action=setGain")
                && path.contains("gain=0.500")
        }));
    }

    struct TestMaterializer;

    #[async_trait::async_trait]
    impl crate::session::QueueMaterializer for TestMaterializer {
        async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
            let QueueContext::Tracks { keys } = context else {
                return Ok(Vec::new());
            };
            Ok(keys.iter().map(|key| jellyfin_track(key, 6)).collect())
        }
    }

    fn remote_track(service: MusicService, id: &str, duration: u64) -> Track {
        Track {
            id: reader::models::TrackId::Server {
                service,
                item_id: id.to_string(),
            },
            cover: None,
            album_id: String::new(),
            title: id.to_string(),
            artist: String::new(),
            album: String::new(),
            duration,
            khz: 44,
            bitrate: 320,
            bit_depth: 0,
            bpm: None,
            track_number: None,
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            artists: Vec::new(),
            credits: Vec::new(),
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        }
    }

    fn jellyfin_track(id: &str, duration: u64) -> Track {
        remote_track(MusicService::Jellyfin, id, duration)
    }

    fn subsonic_track(id: &str, duration: u64) -> Track {
        remote_track(MusicService::Subsonic, id, duration)
    }

    fn silent_wav_factory(secs: u64) -> player::engine::SourceFactory {
        let frames = 44_100usize * secs as usize;
        let channels = 2u16;
        let data_bytes = (frames * usize::from(channels) * 2) as u32;
        let mut wav = Vec::with_capacity(44 + data_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&44_100u32.to_le_bytes());
        wav.extend_from_slice(&(44_100u32 * u32::from(channels) * 2).to_le_bytes());
        wav.extend_from_slice(&(channels * 2).to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        wav.resize(44 + data_bytes as usize, 0);
        Box::new(move || Ok(player::decoder::from_stream(std::io::Cursor::new(wav))))
    }

    fn test_session_for(service: MusicService, url: &str) -> SessionHandle {
        let server = config::MusicServer {
            id: Some("srv-1".to_string()),
            name: "Test Server".to_string(),
            service,
            url: url.to_string(),
            user_id: Some("alice".to_string()),
            access_token: Some("tok".to_string()),
            yt_browser: None,
            yt_anonymous: false,
            yt_profile: None,
            account: None,
            apple_music_storefront: "us".to_string(),
            apple_music_language: "en-US".to_string(),
            plugin_service: None,
        };
        let sources = Arc::new(server::sources::Sources {
            active: config::Source::Server("srv-1".to_string()),
            server: Some(server),
            device_id: "own-dev".to_string(),
            ..Default::default()
        });
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::default()))
                .expect("headless player");
        let services = crate::session::PlaybackServices {
            sources,
            ..Default::default()
        };
        SessionHandle::spawn_with_factory(
            Arc::new(TestMaterializer),
            player,
            services,
            Arc::new(|track| Some(silent_wav_factory(track.duration.clamp(1, 6)))),
        )
    }

    async fn mock_dynamic_http(
        handler: impl Fn(&str, &str) -> (u16, String, Duration) + Send + Sync + 'static,
    ) -> (String, Arc<Mutex<Vec<(String, String)>>>) {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let handler = Arc::new(handler);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let recorded = Arc::clone(&recorded);
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 32 * 1024];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let raw = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let head = raw.split("\r\n\r\n").next().unwrap_or(&raw);
                    let mut words = head.split_whitespace();
                    let method = words.next().unwrap_or_default().to_string();
                    let target = words.next().unwrap_or_default().to_string();
                    recorded
                        .lock()
                        .unwrap()
                        .push((method.clone(), target.clone()));
                    let (status, body, delay) = handler(&method, &target);
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                    let reply = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(reply.as_bytes()).await;
                });
            }
        });
        (format!("http://{addr}"), seen)
    }

    #[tokio::test]
    async fn jellyfin_repeat_replays_track_after_poll_reports_completion() {
        let phase = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let phase_srv = Arc::clone(&phase);
        let (url, seen) = mock_dynamic_http(move |_method, target| {
            let path = target.split('?').next().unwrap_or_default();
            match path {
                "/Sessions" => {
                    let step = phase_srv.load(Ordering::SeqCst);
                    let session = match step {
                        // Initially idle before load
                        0 => serde_json::json!([{
                            "Id": "sess-pc",
                            "DeviceId": "pc-dev",
                            "DeviceName": "Living Room",
                            "Client": "Jellyfin Web",
                            "SupportsRemoteControl": true,
                            "PlayableMediaTypes": ["Audio"]
                        }]),
                        // Mid-track playing (keeps playing_key alive while testing dedup)
                        1 => serde_json::json!([{
                            "Id": "sess-pc",
                            "DeviceId": "pc-dev",
                            "DeviceName": "Living Room",
                            "Client": "Jellyfin Web",
                            "SupportsRemoteControl": true,
                            "PlayableMediaTypes": ["Audio"],
                            "NowPlayingItem": {
                                "Id": "track-1",
                                "Name": "Song",
                                "RunTimeTicks": 100_000_000u64
                            },
                            "PlayState": {
                                "PositionTicks": 20_000_000u64,
                                "IsPaused": false
                            }
                        }]),
                        // Playing near the end of a 10s track (9s in)
                        2 => {
                            phase_srv.store(3, Ordering::SeqCst);
                            serde_json::json!([{
                                "Id": "sess-pc",
                                "DeviceId": "pc-dev",
                                "DeviceName": "Living Room",
                                "Client": "Jellyfin Web",
                                "SupportsRemoteControl": true,
                                "PlayableMediaTypes": ["Audio"],
                                "NowPlayingItem": {
                                    "Id": "track-1",
                                    "Name": "Song",
                                    "RunTimeTicks": 100_000_000u64
                                },
                                "PlayState": {
                                    "PositionTicks": 90_000_000u64,
                                    "IsPaused": false
                                }
                            }])
                        }
                        // Stopped/paused at the end while still showing the finished item
                        _ => serde_json::json!([{
                            "Id": "sess-pc",
                            "DeviceId": "pc-dev",
                            "DeviceName": "Living Room",
                            "Client": "Jellyfin Web",
                            "SupportsRemoteControl": true,
                            "PlayableMediaTypes": ["Audio"],
                            "NowPlayingItem": {
                                "Id": "track-1",
                                "Name": "Song",
                                "RunTimeTicks": 100_000_000u64
                            },
                            "PlayState": {
                                "PositionTicks": 100_000_000u64,
                                "IsPaused": true
                            }
                        }]),
                    };
                    (200, session.to_string(), Duration::ZERO)
                }
                "/Sessions/sess-pc/Playing" => {
                    let _ = phase_srv.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst);
                    (204, String::new(), Duration::ZERO)
                }
                "/Sessions/sess-pc/Playing/Stop" => (204, String::new(), Duration::ZERO),
                _ => (404, String::new(), Duration::ZERO),
            }
        })
        .await;

        let session = test_session_for(MusicService::Jellyfin, &url);
        let sink = JellyfinSink::new(session);
        sink.select_device(Some("sess-pc".into()))
            .await
            .expect("select");

        let track = jellyfin_track("track-1", 10);
        sink.load(&track, None).await.expect("first load");
        // While playing, a duplicate load is a no-op.
        sink.load(&track, None).await.expect("dedup load");
        let play_count = || {
            seen.lock()
                .unwrap()
                .iter()
                .filter(|(m, p)| m == "POST" && p.starts_with("/Sessions/sess-pc/Playing?"))
                .count()
        };
        assert_eq!(play_count(), 1);

        // Drive poll_session through playing-near-end -> completed-at-end.
        phase.store(2, Ordering::SeqCst);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while sink.with_state(|s| s.playing_key.is_some()) {
            assert!(
                tokio::time::Instant::now() < deadline,
                "poll_session did not clear playing_key on completion"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        // Replaying the same track must send PlayNow again.
        sink.load(&track, None).await.expect("replay load");
        assert_eq!(
            play_count(),
            2,
            "replay after completion must re-send PlayNow"
        );

        sink.select_device(None).await.expect("detach");
    }

    #[tokio::test]
    async fn jellyfin_rapid_select_and_detach_ignore_stale_next_refresh() {
        let (url, _seen) = mock_dynamic_http(|_method, target| {
            let path = target.split('?').next().unwrap_or_default();
            match path {
                "/Sessions" => (
                    200,
                    serde_json::json!([{
                        "Id": "sess-a",
                        "DeviceId": "a-dev",
                        "DeviceName": "Speaker A",
                        "Client": "Jellyfin Web",
                        "SupportsRemoteControl": true,
                        "PlayableMediaTypes": ["Audio"],
                        "NowPlayingItem": {
                            "Id": "stale-track",
                            "Name": "Stale Track",
                            "RunTimeTicks": 100_000_000u64
                        },
                        "PlayState": {
                            "PositionTicks": 10_000_000u64,
                            "IsPaused": false
                        }
                    }])
                    .to_string(),
                    Duration::ZERO,
                ),
                "/Sessions/sess-a/Playing/NextTrack" | "/Sessions/sess-a/Playing/Stop" => {
                    (204, String::new(), Duration::ZERO)
                }
                _ => (404, String::new(), Duration::ZERO),
            }
        })
        .await;

        let session = test_session_for(MusicService::Jellyfin, &url);
        let sink = JellyfinSink::new(session.clone());
        sink.select_device(Some("sess-a".into()))
            .await
            .expect("select A");
        sink.next().await.expect("next spawns 250ms refresh");
        // Immediately detach before the 250ms refresh fires.
        sink.select_device(None).await.expect("detach");

        tokio::time::sleep(Duration::from_millis(350)).await;
        assert!(
            sink.with_state(|s| s.selected.is_none() && s.playing_key.is_none()),
            "stale next() refresh must not repopulate playing_key after detach"
        );
        assert!(
            session.state().external.is_none(),
            "session must remain detached"
        );
    }

    #[tokio::test]
    async fn jellyfin_dispatch_play_is_non_blocking_and_supersedes_slow_fetch() {
        let (url, _seen) = mock_dynamic_http(|_method, target| {
            let path = target.split('?').next().unwrap_or_default();
            if path.ends_with("/Items/slow-1") {
                (
                    200,
                    serde_json::json!({ "Id": "slow-1", "Name": "Slow Song", "RunTimeTicks": 60_000_000u64 })
                        .to_string(),
                    Duration::from_millis(250),
                )
            } else if path.ends_with("/Items/fast-1") {
                (
                    200,
                    serde_json::json!({ "Id": "fast-1", "Name": "Fast Song", "RunTimeTicks": 60_000_000u64 })
                        .to_string(),
                    Duration::ZERO,
                )
            } else {
                (404, String::new(), Duration::ZERO)
            }
        })
        .await;

        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("jf.db")).await.expect("db");
        let registry = Arc::new(radio::registry::StationRegistry::new());
        let library = Arc::new(LibraryService::new(
            database,
            config::Source::Server("srv-1".into()),
            registry,
            dir.path().join("covers"),
        ));
        let session = test_session_for(MusicService::Jellyfin, &url);
        let client = JellyfinClient::new(&url, Some("tok"), "own-dev", Some("alice"));
        let play_gen = Arc::new(AtomicU64::new(0));

        let started = std::time::Instant::now();
        dispatch_jellyfin_command(
            session.clone(),
            library.clone(),
            client.clone(),
            play_gen.clone(),
            JellyfinRemoteCommand::Play {
                item_ids: vec!["slow-1".into()],
                play_command: JellyfinPlayCommand::PlayNow,
                start_index: Some(0),
                start_position_ticks: None,
            },
        )
        .await;
        assert!(
            started.elapsed() < Duration::from_millis(100),
            "dispatching Play must not block the WebSocket read loop"
        );

        dispatch_jellyfin_command(
            session.clone(),
            library,
            client,
            play_gen,
            JellyfinRemoteCommand::Play {
                item_ids: vec!["fast-1".into()],
                play_command: JellyfinPlayCommand::PlayNow,
                start_index: Some(0),
                start_position_ticks: None,
            },
        )
        .await;

        // Wait past slow-1's 250ms HTTP delay and verify fast-1 still owns the queue.
        tokio::time::sleep(Duration::from_millis(350)).await;
        let current = session.state().track.map(|t| t.key);
        assert_eq!(
            current.as_deref(),
            Some("fast-1"),
            "superseded slow Play must not overwrite newer Play"
        );
    }

    #[tokio::test]
    async fn jellyfin_play_with_start_position_ticks_seeks_after_commit() {
        let (url, _seen) = mock_dynamic_http(|_method, target| {
            let path = target.split('?').next().unwrap_or_default();
            if path.ends_with("/Items/track-seek") {
                (
                    200,
                    serde_json::json!({ "Id": "track-seek", "Name": "Seek Song", "RunTimeTicks": 60_000_000u64 })
                        .to_string(),
                    Duration::ZERO,
                )
            } else {
                (404, String::new(), Duration::ZERO)
            }
        })
        .await;

        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("jf-seek.db")).await.expect("db");
        let registry = Arc::new(radio::registry::StationRegistry::new());
        let library = Arc::new(LibraryService::new(
            database,
            config::Source::Server("srv-1".into()),
            registry,
            dir.path().join("covers"),
        ));
        let session = test_session_for(MusicService::Jellyfin, &url);
        let client = JellyfinClient::new(&url, Some("tok"), "own-dev", Some("alice"));
        let play_gen = Arc::new(AtomicU64::new(1));

        apply_jellyfin_command(
            &session,
            &library,
            &client,
            &play_gen,
            1,
            JellyfinRemoteCommand::Play {
                item_ids: vec!["track-seek".into()],
                play_command: JellyfinPlayCommand::PlayNow,
                start_index: Some(0),
                start_position_ticks: Some(25_000_000), // 2.5 s
            },
        )
        .await;

        let pos = session.state().position.map(|p| p.ms).unwrap_or(0);
        assert!(
            pos >= 2_500,
            "expected post-commit seek to >= 2500ms, got {pos}ms"
        );
    }

    #[tokio::test]
    async fn jellyfin_play_last_after_slow_play_now_is_preserved() {
        let (url, _seen) = mock_dynamic_http(|_method, target| {
            let path = target.split('?').next().unwrap_or_default();
            if path.ends_with("/Items/slow-a") {
                (
                    200,
                    serde_json::json!({ "Id": "slow-a", "Name": "Slow A", "RunTimeTicks": 60_000_000u64 })
                        .to_string(),
                    Duration::from_millis(200),
                )
            } else if path.ends_with("/Items/fast-b") {
                (
                    200,
                    serde_json::json!({ "Id": "fast-b", "Name": "Fast B", "RunTimeTicks": 60_000_000u64 })
                        .to_string(),
                    Duration::ZERO,
                )
            } else {
                (404, String::new(), Duration::ZERO)
            }
        })
        .await;

        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("jf-order.db")).await.expect("db");
        let registry = Arc::new(radio::registry::StationRegistry::new());
        let library = Arc::new(LibraryService::new(
            database,
            config::Source::Server("srv-1".into()),
            registry,
            dir.path().join("covers"),
        ));
        let session = test_session_for(MusicService::Jellyfin, &url);
        let client = JellyfinClient::new(&url, Some("tok"), "own-dev", Some("alice"));
        let dispatcher = JellyfinCommandDispatcher::new(
            session.clone(),
            library,
            client,
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicU64::new(0)),
        );

        dispatcher
            .dispatch(JellyfinRemoteCommand::Play {
                item_ids: vec!["slow-a".into()],
                play_command: JellyfinPlayCommand::PlayNow,
                start_index: Some(0),
                start_position_ticks: None,
            })
            .await;
        dispatcher
            .dispatch(JellyfinRemoteCommand::Play {
                item_ids: vec!["fast-b".into()],
                play_command: JellyfinPlayCommand::PlayLast,
                start_index: None,
                start_position_ticks: None,
            })
            .await;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        loop {
            let window = session
                .queue_window(api::Page {
                    offset: 0,
                    limit: 10,
                })
                .await
                .expect("window");
            let keys: Vec<&str> = window.items.iter().map(|i| i.track.key.as_str()).collect();
            if keys == ["slow-a", "fast-b"] {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "expected [slow-a, fast-b] in queue, got {keys:?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        dispatcher.abort_all();
    }

    #[tokio::test]
    async fn jellyfin_seek_during_slow_play_now_targets_pending_replacement() {
        let (url, _seen) = mock_dynamic_http(|_method, target| {
            let path = target.split('?').next().unwrap_or_default();
            if path.ends_with("/Items/slow-target") {
                (
                    200,
                    serde_json::json!({ "Id": "slow-target", "Name": "Slow Target", "RunTimeTicks": 60_000_000u64 })
                        .to_string(),
                    Duration::from_millis(180),
                )
            } else {
                (404, String::new(), Duration::ZERO)
            }
        })
        .await;

        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("jf-pending-seek.db"))
            .await
            .expect("db");
        let registry = Arc::new(radio::registry::StationRegistry::new());
        let library = Arc::new(LibraryService::new(
            database,
            config::Source::Server("srv-1".into()),
            registry,
            dir.path().join("covers"),
        ));
        let session = test_session_for(MusicService::Jellyfin, &url);
        let client = JellyfinClient::new(&url, Some("tok"), "own-dev", Some("alice"));
        let dispatcher = JellyfinCommandDispatcher::new(
            session.clone(),
            library,
            client,
            Arc::new(AtomicU64::new(0)),
            Arc::new(AtomicU64::new(0)),
        );

        dispatcher
            .dispatch(JellyfinRemoteCommand::Play {
                item_ids: vec!["slow-target".into()],
                play_command: JellyfinPlayCommand::PlayNow,
                start_index: Some(0),
                start_position_ticks: None,
            })
            .await;
        // Seek arrives while slow-target is still fetching metadata.
        dispatcher
            .dispatch(JellyfinRemoteCommand::Playstate {
                command: JellyfinPlaystateCommand::Seek,
                seek_position_ticks: Some(25_000_000), // 2.5 s
            })
            .await;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        loop {
            let state = session.state();
            let key = state.track.as_ref().map(|t| t.key.as_str());
            let pos = state.position.map(|p| p.ms).unwrap_or(0);
            if key == Some("slow-target") && pos >= 2_500 {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "expected slow-target seeked to >= 2500ms, got key={key:?} pos={pos}ms"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        dispatcher.abort_all();
    }

    #[tokio::test]
    async fn subsonic_jukebox_completed_poll_clears_playing_key_and_select_none_detaches() {
        let phase = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let phase_srv = Arc::clone(&phase);
        let (url, seen) = mock_dynamic_http(move |_method, target| {
            let ok = |data: serde_json::Value| {
                let mut resp = serde_json::json!({ "status": "ok", "version": "1.16.1" });
                if let (Some(r), Some(d)) = (resp.as_object_mut(), data.as_object()) {
                    r.extend(d.clone());
                }
                (
                    200,
                    serde_json::json!({ "subsonic-response": resp }).to_string(),
                    Duration::ZERO,
                )
            };
            if target.contains("action=get") {
                let step = phase_srv.load(Ordering::SeqCst);
                let playlist = match step {
                    0 => serde_json::json!({
                        "jukeboxPlaylist": { "currentIndex": 0, "playing": false, "gain": 1.0, "position": 0, "entry": [] }
                    }),
                    1 => serde_json::json!({
                        "jukeboxPlaylist": {
                            "currentIndex": 0,
                            "playing": true,
                            "gain": 1.0,
                            "position": 2,
                            "entry": [{ "id": "s-1", "title": "Track", "duration": 10 }]
                        }
                    }),
                    2 => {
                        phase_srv.store(3, Ordering::SeqCst);
                        serde_json::json!({
                            "jukeboxPlaylist": {
                                "currentIndex": 0,
                                "playing": true,
                                "gain": 1.0,
                                "position": 9,
                                "entry": [{ "id": "s-1", "title": "Track", "duration": 10 }]
                            }
                        })
                    }
                    _ => serde_json::json!({
                        "jukeboxPlaylist": {
                            "currentIndex": 0,
                            "playing": false,
                            "gain": 1.0,
                            "position": 10,
                            "entry": [{ "id": "s-1", "title": "Track", "duration": 10 }]
                        }
                    }),
                };
                ok(playlist)
            } else {
                if target.contains("action=set") {
                    let _ = phase_srv.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst);
                }
                ok(serde_json::json!({
                    "jukeboxStatus": { "currentIndex": 0, "playing": true, "gain": 1.0, "position": 0 }
                }))
            }
        })
        .await;

        let session = test_session_for(MusicService::Subsonic, &url);
        let sink = SubsonicJukeboxSink::new(session.clone());
        sink.select_device(Some(SUBSONIC_JUKEBOX_ID.into()))
            .await
            .expect("select jukebox");

        let track = subsonic_track("s-1", 10);
        sink.load(&track, None).await.expect("first load");
        sink.load(&track, None).await.expect("dedup load");
        let set_count = || {
            seen.lock()
                .unwrap()
                .iter()
                .filter(|(_, p)| p.contains("action=set"))
                .count()
        };
        assert_eq!(set_count(), 1);

        phase.store(2, Ordering::SeqCst);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while sink.with_state(|s| s.playing_key.is_some()) {
            assert!(
                tokio::time::Instant::now() < deadline,
                "poll_jukebox did not clear playing_key on completion"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        sink.load(&track, None).await.expect("replay load");
        assert_eq!(
            set_count(),
            2,
            "replay after completion must re-send action=set"
        );

        sink.select_device(None).await.expect("detach jukebox");
        assert!(sink.with_state(|s| !s.selected && s.poll.is_none()));
        let detach_deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while session.state().external.is_some() {
            assert!(
                tokio::time::Instant::now() < detach_deadline,
                "session did not detach jukebox"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}
