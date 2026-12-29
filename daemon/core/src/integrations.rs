//! Jellyfin session reporting, YouTube watch-history reporting, Discord
//! presence, and source-backed playback records. Reporters follow session
//! events and run timers only while active.

use std::sync::Arc;
use std::time::{Duration, Instant};

use api::{
    ApiError, ApiEvent, ConnectKind, ErrorReason, FieldKind, FieldSpec, FieldValue, Icon,
    IntegrationInfo, Intent, Phase, PlayerState, Text, schema::ChoiceOption, value_of,
};
use reader::Track;
use tokio::sync::{broadcast, watch};

use crate::credentials::{CredentialStore, Credentials};
use crate::session::{PlaybackRecorder, SessionHandle};

const DISCORD_APP_ID: &str = "1470087339639443658";
const JELLYFIN_REPORT_SECS: u64 = 5;
const JELLYFIN_KEEPALIVE_TICKS: u32 = 6;
const DISCORD_TICK_SECS: u64 = 30;
const CLOCK_DRIFT_TOLERANCE_SECS: i64 = 3;
const YOUTUBE_REPORT_SECS: u64 = 1;

/// Durable recents + listen counts over the source a track played from,
/// matching the pump: recents record under the DB key, listen counts under the uid.
pub struct SourceRecorder;

#[async_trait::async_trait]
impl PlaybackRecorder for SourceRecorder {
    async fn record_recent(&self, source: Option<&server::source::ActiveSource>, track: &Track) {
        let Some(source) = source else {
            return;
        };
        if let Err(error) = source.record_recent(&track.id.key()).await {
            tracing::warn!(%error, "recent record failed");
        }
    }

    async fn bump_listen_count(
        &self,
        source: Option<&server::source::ActiveSource>,
        track: &Track,
    ) {
        let Some(source) = source else {
            return;
        };
        if let Err(error) = source.bump_listen_count(&track.id.key()).await {
            tracing::warn!(%error, "listen count persist failed");
        }
    }
}

/// How fast what is heard plays; an integration takes no speed from us.
pub(crate) fn heard_rate(state: &PlayerState) -> f32 {
    match state.external {
        Some(_) => 1.0,
        None => state.rate(),
    }
}

fn interpolated_ms(state: &PlayerState, received: Instant) -> u64 {
    interpolated_ms_for(state, received.elapsed())
}

fn interpolated_ms_for(state: &PlayerState, elapsed: Duration) -> u64 {
    let Some(anchor) = state.position else {
        return 0;
    };
    let raw = if anchor.playing {
        let elapsed_ms = state
            .now_ms
            .saturating_sub(anchor.at_ms)
            .saturating_add(elapsed.as_millis() as u64);
        anchor
            .ms
            .saturating_add((elapsed_ms as f64 * f64::from(heard_rate(state))) as u64)
    } else {
        anchor.ms
    };
    match state.track.as_ref().and_then(|track| track.duration_ms) {
        Some(duration_ms) if duration_ms > 0 && duration_ms != u64::MAX => raw.min(duration_ms),
        _ => raw,
    }
}

fn ms_to_ticks(ms: u64) -> u64 {
    ms.saturating_mul(10_000)
}

async fn next_state(
    events: &mut broadcast::Receiver<ApiEvent>,
    session: &SessionHandle,
) -> Option<Option<Box<PlayerState>>> {
    match events.recv().await {
        Ok(ApiEvent::PlayerState(state)) => Some(Some(state)),
        Ok(_) => Some(None),
        Err(broadcast::error::RecvError::Lagged(_)) => Some(Some(Box::new(session.state()))),
        Err(broadcast::error::RecvError::Closed) => None,
    }
}

enum DiscordEvent {
    State(Box<PlayerState>),
    Position {
        token: u64,
        anchor: api::PositionAnchor,
    },
    Ignore,
}

async fn next_discord_event(
    events: &mut broadcast::Receiver<ApiEvent>,
    session: &SessionHandle,
) -> Option<DiscordEvent> {
    match events.recv().await {
        Ok(ApiEvent::PlayerState(state)) => Some(DiscordEvent::State(state)),
        Ok(ApiEvent::PlayerPosition {
            token,
            position_ms,
            at_ms,
            playing,
        }) => Some(DiscordEvent::Position {
            token,
            anchor: api::PositionAnchor {
                ms: position_ms,
                at_ms,
                playing,
            },
        }),
        Ok(_) => Some(DiscordEvent::Ignore),
        Err(broadcast::error::RecvError::Lagged(_)) => {
            Some(DiscordEvent::State(Box::new(session.state())))
        }
        Err(broadcast::error::RecvError::Closed) => None,
    }
}

fn apply_position_anchor(state: &mut PlayerState, token: u64, anchor: api::PositionAnchor) -> bool {
    let matches = match state.intent {
        Intent::Committed { token: current } => current == token,
        Intent::Loading {
            token: current,
            from_token,
        } => current == token || from_token == Some(token),
        Intent::Stopped => false,
    };
    if !matches {
        return false;
    }
    state.now_ms = anchor.at_ms;
    state.position = Some(anchor);
    true
}

fn jellyfin_client(sources: &server::sources::Sources) -> Option<server::jellyfin::JellyfinClient> {
    let server = sources.server.as_ref()?;
    if server.service != config::MusicService::Jellyfin {
        return None;
    }
    let token = server.access_token.as_deref().filter(|t| !t.is_empty())?;
    Some(server::jellyfin::JellyfinClient::new(
        &server.url,
        Some(token),
        &sources.device_id,
        server.user_id.as_deref(),
    ))
}

fn jellyfin_is_configured(
    sources: &server::sources::Sources,
    offline: &crate::offline::OfflineIndex,
) -> bool {
    sources
        .server
        .as_ref()
        .is_some_and(|server| server.service == config::MusicService::Jellyfin)
        && !(offline.offline_mode() && crate::network::needs_internet(sources))
}

async fn jellyfin_playback_report(
    session: &SessionHandle,
    state: &PlayerState,
    item_id: String,
    position_ms: u64,
    is_paused: bool,
) -> server::jellyfin::PlaybackStateReport {
    let mirror = session.queue_mirror().await;
    let total = mirror.tracks.len();
    let mut now_playing_queue = Vec::new();
    let mut playlist_item_id = None;
    if total > 0 {
        // Send up to 50 Jellyfin queue entries centered around the active
        // track so Jellyfin Web enables Next/Previous and shows the queue.
        let pos = mirror.position.min(total - 1);
        let start = pos.saturating_sub(10);
        let end = (start + 50).min(total);
        for idx in start..end {
            let track = &mirror.tracks[idx];
            if let reader::TrackId::Server {
                service: config::MusicService::Jellyfin,
                item_id: ref id,
            } = track.id
            {
                let entry_id = format!("playlistItem{idx}");
                if idx == pos {
                    playlist_item_id = Some(entry_id.clone());
                }
                now_playing_queue.push(server::jellyfin::QueueItemPayload {
                    id: id.clone(),
                    playlist_item_id: entry_id,
                });
            }
        }
    }
    let repeat_mode = match state.queue.loop_mode {
        api::LoopMode::Queue => "RepeatAll",
        api::LoopMode::Track => "RepeatOne",
        api::LoopMode::None => "RepeatNone",
    };
    server::jellyfin::PlaybackStateReport {
        item_id,
        position_ticks: ms_to_ticks(position_ms),
        is_paused,
        volume_level: Some((state.volume.clamp(0.0, 1.0) * 100.0).round() as u32),
        is_muted: Some(state.muted),
        repeat_mode: Some(repeat_mode),
        playlist_item_id,
        now_playing_queue,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum JellyfinAction {
    Stop {
        item_id: String,
        position_ticks: u64,
    },
    Start {
        item_id: String,
        position_ms: u64,
        is_paused: bool,
    },
    Progress {
        item_id: String,
        position_ms: u64,
        is_paused: bool,
    },
    Ping,
}

/// Pure state machine for Jellyfin playback reporting: orders Stop before Start
/// on track or server/user transitions and stops periodic progress/ping ticks
/// while paused.
struct JellyfinTracker {
    active_item: Option<String>,
    active_target: Option<(String, Option<String>)>,
    last_state: Option<(Box<PlayerState>, Instant)>,
    was_playing: bool,
    ticks_until_keepalive: u32,
}

impl JellyfinTracker {
    fn new() -> Self {
        Self {
            active_item: None,
            active_target: None,
            last_state: None,
            was_playing: false,
            ticks_until_keepalive: 0,
        }
    }

    fn is_playing(&self) -> bool {
        self.active_item.is_some() && self.was_playing
    }

    fn on_state(
        &mut self,
        state: Box<PlayerState>,
        received: Instant,
        jellyfin_configured: bool,
        target: Option<(&str, Option<&str>)>,
    ) -> Vec<JellyfinAction> {
        let mut actions = Vec::new();
        let next_target = target.map(|(url, user)| (url.to_string(), user.map(str::to_string)));
        let current_id = (jellyfin_configured && next_target.is_some() && state.external.is_none())
            .then(|| {
                state
                    .track
                    .as_ref()
                    .and_then(|track| track.uid.strip_prefix("jellyfin:"))
                    .map(str::to_string)
            })
            .flatten();
        let playing = state.phase == Phase::Playing;
        let position_ms = interpolated_ms_for(&state, Duration::ZERO);

        let item_changed = current_id.as_deref() != self.active_item.as_deref();
        let target_changed =
            self.active_item.is_some() && current_id.is_some() && next_target != self.active_target;

        if item_changed || target_changed {
            if let Some(old_id) = self.active_item.take() {
                self.active_target = None;
                let stopped_ms = self
                    .last_state
                    .as_ref()
                    .map(|(prev, prev_at)| {
                        interpolated_ms_for(prev, received.saturating_duration_since(*prev_at))
                    })
                    .unwrap_or_default();
                actions.push(JellyfinAction::Stop {
                    item_id: old_id,
                    position_ticks: ms_to_ticks(stopped_ms),
                });
            }
            if let Some(new_id) = current_id
                && let Some(target_key) = next_target
            {
                actions.push(JellyfinAction::Start {
                    item_id: new_id.clone(),
                    position_ms,
                    is_paused: !playing,
                });
                self.active_item = Some(new_id);
                self.active_target = Some(target_key);
            }
            self.ticks_until_keepalive = 0;
        } else if playing != self.was_playing
            && let Some(id) = self.active_item.clone()
        {
            actions.push(JellyfinAction::Progress {
                item_id: id,
                position_ms,
                is_paused: !playing,
            });
        }

        self.was_playing = playing;
        self.last_state = Some((state, received));
        actions
    }

    fn on_tick(&mut self, jellyfin_configured: bool, now: Instant) -> Vec<JellyfinAction> {
        if !jellyfin_configured || !self.was_playing {
            return Vec::new();
        }
        let Some(id) = self.active_item.clone() else {
            return Vec::new();
        };
        let position_ms = self
            .last_state
            .as_ref()
            .map(|(state, received)| {
                let elapsed = now.saturating_duration_since(*received);
                interpolated_ms_for(state, elapsed)
            })
            .unwrap_or(0);
        let mut actions = vec![JellyfinAction::Progress {
            item_id: id,
            position_ms,
            is_paused: false,
        }];
        if self.ticks_until_keepalive == 0 {
            self.ticks_until_keepalive = JELLYFIN_KEEPALIVE_TICKS;
            actions.push(JellyfinAction::Ping);
        }
        self.ticks_until_keepalive = self.ticks_until_keepalive.saturating_sub(1);
        actions
    }
}

enum JellyfinOp {
    Stop {
        client: Arc<server::jellyfin::JellyfinClient>,
        item_id: String,
        position_ticks: u64,
    },
    Start {
        client: Arc<server::jellyfin::JellyfinClient>,
        payload: server::jellyfin::PlaybackStateReport,
    },
    Progress {
        client: Arc<server::jellyfin::JellyfinClient>,
        payload: server::jellyfin::PlaybackStateReport,
    },
    Ping {
        client: Arc<server::jellyfin::JellyfinClient>,
    },
}

const MAX_JELLYFIN_TRANSITIONS: usize = 16;

#[derive(Default)]
struct JellyfinQueueState {
    transitions: std::collections::VecDeque<JellyfinOp>,
    latest_progress: Option<JellyfinOp>,
    pending_ping: Option<Arc<server::jellyfin::JellyfinClient>>,
    closed: bool,
}

/// Remove one complete, not-yet-dispatched `(Start(X), Stop(X))` pair from
/// `transitions` without touching any leading `Stop` whose `Start` was already
/// sent to Jellyfin.
fn compact_undispatched_pair(transitions: &mut std::collections::VecDeque<JellyfinOp>) {
    for i in 0..transitions.len().saturating_sub(1) {
        let pair_matches = matches!(
            (&transitions[i], &transitions[i + 1]),
            (
                JellyfinOp::Start { client: sc, payload },
                JellyfinOp::Stop { client: ec, item_id, .. }
            ) if payload.item_id == *item_id && sc.target_key() == ec.target_key()
        );
        if pair_matches {
            transitions.remove(i + 1);
            transitions.remove(i);
            return;
        }
    }
}

/// Bounded, coalescing queue for Jellyfin playback reports.
///
/// Ordered `Stop`/`Start` transitions stay FIFO (strictly preserving
/// Stop-before-Start), while periodic `Progress` and `Ping` reports coalesce
/// to the latest value and are dropped whenever a `Stop` arrives so obsolete
/// progress reports can never delay a stop against a slow server.
#[derive(Clone)]
struct JellyfinOpQueue {
    inner: Arc<(std::sync::Mutex<JellyfinQueueState>, tokio::sync::Notify)>,
}

impl JellyfinOpQueue {
    fn new() -> Self {
        Self {
            inner: Arc::new((
                std::sync::Mutex::new(JellyfinQueueState::default()),
                tokio::sync::Notify::new(),
            )),
        }
    }

    fn push(&self, op: JellyfinOp) {
        let mut state = self
            .inner
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match op {
            op @ JellyfinOp::Stop { .. } => {
                state.latest_progress = None;
                state.pending_ping = None;
                // If the matching Start for this exact item/target was never
                // dispatched yet, cancel the whole un-dispatched Start+Stop pair
                // so rapid skips stay bounded without ever dropping a Stop for
                // an already-dispatched Start.
                let cancelled_pair = matches!(
                    (state.transitions.back(), &op),
                    (
                        Some(JellyfinOp::Start { client: sc, payload }),
                        JellyfinOp::Stop { client: ec, item_id, .. }
                    ) if payload.item_id == *item_id && sc.target_key() == ec.target_key()
                );
                if cancelled_pair {
                    state.transitions.pop_back();
                } else {
                    if state.transitions.len() >= MAX_JELLYFIN_TRANSITIONS {
                        compact_undispatched_pair(&mut state.transitions);
                    }
                    state.transitions.push_back(op);
                }
            }
            op @ JellyfinOp::Start { .. } => {
                state.latest_progress = None;
                if state.transitions.len() >= MAX_JELLYFIN_TRANSITIONS {
                    compact_undispatched_pair(&mut state.transitions);
                }
                state.transitions.push_back(op);
            }
            op @ JellyfinOp::Progress { .. } => {
                state.latest_progress = Some(op);
            }
            JellyfinOp::Ping { client } => {
                state.pending_ping = Some(client);
            }
        }
        drop(state);
        self.inner.1.notify_one();
    }

    fn close(&self) {
        let mut state = self
            .inner
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.closed = true;
        drop(state);
        self.inner.1.notify_one();
    }

    #[cfg(test)]
    fn try_pop(&self) -> Option<JellyfinOp> {
        let mut state = self
            .inner
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(op) = state.transitions.pop_front() {
            return Some(op);
        }
        if let Some(op) = state.latest_progress.take() {
            return Some(op);
        }
        state
            .pending_ping
            .take()
            .map(|client| JellyfinOp::Ping { client })
    }

    async fn pop(&self) -> Option<JellyfinOp> {
        loop {
            let notified = self.inner.1.notified();
            {
                let mut state = self
                    .inner
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if let Some(op) = state.transitions.pop_front() {
                    return Some(op);
                }
                if let Some(op) = state.latest_progress.take() {
                    return Some(op);
                }
                if let Some(client) = state.pending_ping.take() {
                    return Some(JellyfinOp::Ping { client });
                }
                if state.closed {
                    return None;
                }
            }
            notified.await;
        }
    }
}

async fn run_jellyfin_ops(queue: JellyfinOpQueue) {
    while let Some(op) = queue.pop().await {
        match op {
            JellyfinOp::Stop {
                client,
                item_id,
                position_ticks,
            } => {
                let _ = client
                    .report_playback_stopped(&item_id, position_ticks)
                    .await;
            }
            JellyfinOp::Start { client, payload } => {
                let _ = client.report_playback_start_full(&payload).await;
            }
            JellyfinOp::Progress { client, payload } => {
                let _ = client.report_playback_progress_full(&payload).await;
            }
            JellyfinOp::Ping { client } => {
                let _ = client.ping().await;
            }
        }
    }
}

/// Jellyfin session reporting: keepalive while a Jellyfin track is playing,
/// ordered stop-before-start on track change, progress every 5 s while playing
/// and immediately on play/pause flips. Builds the Jellyfin client from
/// `sources` on demand so switching to Jellyfin after startup reports playback
/// (and queue state for remote controls) without restarting the daemon, and
/// stays quiet while playback is delegated to another remote device.
pub fn spawn_jellyfin_reporter(
    session: &SessionHandle,
    _db: db::Db,
    mut sources: watch::Receiver<Arc<server::sources::Sources>>,
) -> tokio::task::JoinHandle<()> {
    let mut events = session.subscribe();
    let session = session.clone();
    let offline = session.offline().clone();
    tokio::spawn(async move {
        let ops_queue = JellyfinOpQueue::new();
        tokio::spawn(run_jellyfin_ops(ops_queue.clone()));

        let mut tracker = JellyfinTracker::new();
        let mut active_client: Option<Arc<server::jellyfin::JellyfinClient>> = None;
        let mut report = tokio::time::interval(Duration::from_secs(JELLYFIN_REPORT_SECS));
        report.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut sources_open = true;

        loop {
            let jellyfin_configured = jellyfin_is_configured(&sources.borrow(), &offline);

            tokio::select! {
                state = next_state(&mut events, &session) => {
                    let Some(state) = state else { break };
                    let Some(state) = state else { continue };
                    let received = Instant::now();
                    let was_playing = tracker.is_playing();
                    let next_client = jellyfin_configured
                        .then(|| jellyfin_client(&sources.borrow()).map(Arc::new))
                        .flatten();
                    let state_snap = state.as_ref().clone();
                    let actions = tracker.on_state(
                        state,
                        received,
                        jellyfin_configured,
                        next_client.as_deref().map(server::jellyfin::JellyfinClient::target_key),
                    );
                    dispatch_jellyfin_actions(
                        &session,
                        &ops_queue,
                        &mut active_client,
                        next_client.clone(),
                        &state_snap,
                        actions,
                    )
                    .await;
                    if tracker.active_item.is_some()
                        && let Some(client) = next_client
                        && active_client
                            .as_deref()
                            .is_some_and(|cur| cur.target_key() == client.target_key())
                    {
                        active_client = Some(client);
                    }
                    if !was_playing && tracker.is_playing() {
                        report.reset();
                    }
                }
                changed = sources.changed(), if sources_open => {
                    if changed.is_err() {
                        sources_open = false;
                        continue;
                    }
                    let jellyfin_configured = jellyfin_is_configured(&sources.borrow(), &offline);
                    let received = Instant::now();
                    let state = Box::new(session.state());
                    let state_snap = state.as_ref().clone();
                    let was_playing = tracker.is_playing();
                    let next_client = jellyfin_configured
                        .then(|| jellyfin_client(&sources.borrow()).map(Arc::new))
                        .flatten();
                    let actions = tracker.on_state(
                        state,
                        received,
                        jellyfin_configured,
                        next_client.as_deref().map(server::jellyfin::JellyfinClient::target_key),
                    );
                    dispatch_jellyfin_actions(
                        &session,
                        &ops_queue,
                        &mut active_client,
                        next_client.clone(),
                        &state_snap,
                        actions,
                    )
                    .await;
                    if tracker.active_item.is_some()
                        && let Some(client) = next_client
                        && active_client
                            .as_deref()
                            .is_some_and(|cur| cur.target_key() == client.target_key())
                    {
                        active_client = Some(client);
                    }
                    if !was_playing && tracker.is_playing() {
                        report.reset();
                    }
                }
                _ = report.tick(), if jellyfin_configured && tracker.is_playing() => {
                    let now = Instant::now();
                    let state_snap = tracker
                        .last_state
                        .as_ref()
                        .map(|(state, _)| state.as_ref().clone())
                        .unwrap_or_else(|| session.state());
                    let actions = tracker.on_tick(jellyfin_configured, now);
                    dispatch_jellyfin_actions(
                        &session,
                        &ops_queue,
                        &mut active_client,
                        None,
                        &state_snap,
                        actions,
                    )
                    .await;
                }
            }
        }
        ops_queue.close();
    })
}

async fn dispatch_jellyfin_actions(
    session: &SessionHandle,
    ops_queue: &JellyfinOpQueue,
    active_client: &mut Option<Arc<server::jellyfin::JellyfinClient>>,
    next_client: Option<Arc<server::jellyfin::JellyfinClient>>,
    state_snap: &PlayerState,
    actions: Vec<JellyfinAction>,
) {
    for action in actions {
        match action {
            JellyfinAction::Stop {
                item_id,
                position_ticks,
            } => {
                if let Some(client) = active_client.take() {
                    ops_queue.push(JellyfinOp::Stop {
                        client,
                        item_id,
                        position_ticks,
                    });
                }
            }
            JellyfinAction::Start {
                item_id,
                position_ms,
                is_paused,
            } => {
                if let Some(client) = next_client.clone() {
                    let payload = jellyfin_playback_report(
                        session,
                        state_snap,
                        item_id,
                        position_ms,
                        is_paused,
                    )
                    .await;
                    ops_queue.push(JellyfinOp::Start {
                        client: client.clone(),
                        payload,
                    });
                    *active_client = Some(client);
                }
            }
            JellyfinAction::Progress {
                item_id,
                position_ms,
                is_paused,
            } => {
                if let Some(client) = active_client.clone() {
                    let payload = jellyfin_playback_report(
                        session,
                        state_snap,
                        item_id,
                        position_ms,
                        is_paused,
                    )
                    .await;
                    ops_queue.push(JellyfinOp::Progress { client, payload });
                }
            }
            JellyfinAction::Ping => {
                if let Some(client) = active_client.clone() {
                    ops_queue.push(JellyfinOp::Ping { client });
                }
            }
        }
    }
}

fn youtube_signed_in(sources: &server::sources::Sources) -> bool {
    matches!(sources.active, config::Source::Server(_))
        && sources.server.as_ref().is_some_and(|server| {
            server.service == config::MusicService::YtMusic
                && !server.yt_anonymous
                && server
                    .access_token
                    .as_deref()
                    .is_some_and(|t| !t.is_empty())
        })
}

/// The active YouTube video id if watch-history reporting should stay live for
/// this state. Keeps the session alive across mid-track buffering/loading
/// (`Phase::Idle` while `Intent::Loading`), stopping only on true stop/end,
/// track change, sign-out, or paused watch history.
fn youtube_live_id(state: &PlayerState, signed_in: bool, history_paused: bool) -> Option<String> {
    let phase_live = matches!(state.phase, Phase::Playing | Phase::Paused)
        || (state.phase == Phase::Idle && matches!(state.intent, Intent::Loading { .. }));
    (signed_in && !history_paused && phase_live)
        .then(|| {
            state
                .track
                .as_ref()
                .and_then(|track| track.uid.strip_prefix("ytmusic:"))
                .map(str::to_string)
        })
        .flatten()
}

/// Reports plays to YouTube History while a signed-in YouTube Music source is
/// active and `pause_watch_history` is off. Watches both `settings` and
/// `sources` so pausing watch history or signing out takes effect immediately.
pub fn spawn_youtube_reporter(
    session: &SessionHandle,
    db: db::Db,
    mut sources: watch::Receiver<Arc<server::sources::Sources>>,
    mut settings: watch::Receiver<config::Settings>,
) -> tokio::task::JoinHandle<()> {
    let mut events = session.subscribe();
    let session = session.clone();
    tokio::spawn(async move {
        let mut current: Option<(String, server::source::ActiveSource)> = None;
        let mut last_state: Option<(Box<PlayerState>, Instant)> = None;
        let mut report = tokio::time::interval(Duration::from_secs(YOUTUBE_REPORT_SECS));
        report.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut settings_open = true;
        let mut sources_open = true;

        loop {
            let playing = last_state
                .as_ref()
                .is_some_and(|(state, _)| state.phase == Phase::Playing);
            let history_paused_now =
                settings.borrow().playback.pause_watch_history || session.offline().offline_mode();

            tokio::select! {
                event = events.recv() => {
                    // A missed state can be the one that started the clock.
                    let state = match event {
                        Ok(ApiEvent::PlayerState(state)) => state,
                        Ok(_) => continue,
                        Err(broadcast::error::RecvError::Lagged(_)) => Box::new(session.state()),
                        Err(broadcast::error::RecvError::Closed) => break,
                    };
                    let received = Instant::now();
                    let signed_in = youtube_signed_in(&sources.borrow());
                    let history_paused = settings.borrow().playback.pause_watch_history
                        || session.offline().offline_mode();
                    let live_id = youtube_live_id(&state, signed_in, history_paused);

                    if let Some((id, source)) =
                        current.take_if(|(id, _)| live_id.as_deref() != Some(id.as_str()))
                    {
                        // The final pings are what write the history entry.
                        if !history_paused {
                            let ended_ms = last_state
                                .as_ref()
                                .map(|(state, received)| interpolated_ms(state, *received))
                                .unwrap_or_default();
                            let _ = source
                                .report_playback_stopped(&id, ms_to_ticks(ended_ms))
                                .await;
                        }
                    }
                    if current.is_none()
                        && state.phase == Phase::Playing
                        && let Some(id) = live_id
                    {
                        let source: server::source::ActiveSource =
                            Arc::from(server::source::active(db.clone(), &sources.borrow()));
                        let _ = source.report_playback_start(&id).await;
                        current = Some((id, source));
                    }
                    if let Some((id, source)) = &current {
                        let position_ms = interpolated_ms(&state, received);
                        let paused = state.phase != Phase::Playing;
                        let _ = source
                            .report_playback_progress(id, ms_to_ticks(position_ms), paused)
                            .await;
                    }
                    last_state = Some((state, received));
                }
                changed = settings.changed(), if settings_open => {
                    if changed.is_err() {
                        settings_open = false;
                        continue;
                    }
                    let history_paused = settings.borrow().playback.pause_watch_history
                        || session.offline().offline_mode();
                    if history_paused {
                        // Drop active watch without flushing history while paused.
                        current = None;
                    } else if current.is_none()
                        && let Some((state, received)) = &last_state
                        && state.phase == Phase::Playing
                    {
                        let signed_in = youtube_signed_in(&sources.borrow());
                        if let Some(id) = youtube_live_id(state, signed_in, false) {
                            let source: server::source::ActiveSource =
                                Arc::from(server::source::active(db.clone(), &sources.borrow()));
                            let _ = source.report_playback_start(&id).await;
                            let position_ms = interpolated_ms(state, *received);
                            let _ = source
                                .report_playback_progress(&id, ms_to_ticks(position_ms), false)
                                .await;
                            current = Some((id, source));
                        }
                    }
                }
                changed = sources.changed(), if sources_open => {
                    if changed.is_err() {
                        sources_open = false;
                        continue;
                    }
                    let signed_in = youtube_signed_in(&sources.borrow());
                    if !signed_in
                        && let Some((id, source)) = current.take()
                        && !history_paused_now
                    {
                        let ended_ms = last_state
                            .as_ref()
                            .map(|(state, received)| interpolated_ms(state, *received))
                            .unwrap_or_default();
                        let _ = source
                            .report_playback_stopped(&id, ms_to_ticks(ended_ms))
                            .await;
                    }
                }
                _ = report.tick(), if playing && current.is_some() && !history_paused_now => {
                    let (Some((id, source)), Some((state, received))) = (&current, &last_state)
                    else {
                        continue;
                    };
                    let position_ms = interpolated_ms(state, *received);
                    let _ = source
                        .report_playback_progress(id, ms_to_ticks(position_ms), false)
                        .await;
                }
            }
        }
    })
}

/// Sink abstraction over `discord_presence::Presence` so the projection state
/// machine can be unit-tested without touching Discord IPC sockets.
trait PresenceSink {
    fn set_activity(&self, update: discord_presence::ActivityUpdate<'_>);
    fn clear_activity(&self);
}

impl PresenceSink for discord_presence::Presence {
    fn set_activity(&self, update: discord_presence::ActivityUpdate<'_>) {
        let _ = discord_presence::Presence::set_activity(self, update);
    }

    fn clear_activity(&self) {
        let _ = discord_presence::Presence::clear_activity(self);
    }
}

struct DiscordState {
    last_title: String,
    last_track_key: String,
    was_playing: bool,
    last_enabled: bool,
    last_signature: String,
    /// Unix timestamps of the start and end last sent to Discord while playing a
    /// finite-duration track, used to detect loops, gapless resets, seeks and speed changes.
    sent_times: Option<(i64, i64)>,
    /// The track the newest anchor was taken for and that anchor's `at_ms`, so the
    /// outgoing track's anchor carried on a gapless `PlayerState` transition is ignored.
    anchored: Option<(String, u64)>,
    cover: Option<String>,
    artist_photo: Option<String>,
    cover_song_key: String,
    cover_lookup_attempted: bool,
    cover_task: Option<tokio::task::JoinHandle<()>>,
    /// The song and what follows it, when the active source can put them in a link.
    listen: Option<Listen>,
    /// The queue revision `listen` was read at, or is being read at.
    listen_rev: Option<u64>,
    listen_task: Option<tokio::task::JoinHandle<()>>,
    /// Who the song's album is billed to, when the library files that album.
    album_artist: Option<String>,
    db: db::Db,
    sources: watch::Receiver<Arc<server::sources::Sources>>,
    /// Fetches a track's cover (signed, within the source's hosts) for upload.
    artwork: Option<Arc<crate::ArtworkService>>,
}

type Listen = (config::MusicService, Vec<String>);

/// What a lookup for the playing song came back with.
enum Found {
    Cover {
        cover: Option<String>,
        artist_photo: Option<String>,
    },
    Album {
        artist: Option<String>,
    },
    Listen(Option<Listen>),
}

impl DiscordState {
    fn new(
        db: db::Db,
        sources: watch::Receiver<Arc<server::sources::Sources>>,
        artwork: Option<Arc<crate::ArtworkService>>,
    ) -> Self {
        Self {
            last_title: String::new(),
            last_track_key: String::new(),
            was_playing: false,
            last_enabled: false,
            last_signature: String::new(),
            sent_times: None,
            anchored: None,
            cover: None,
            artist_photo: None,
            cover_song_key: String::new(),
            cover_lookup_attempted: false,
            cover_task: None,
            listen: None,
            listen_rev: None,
            listen_task: None,
            album_artist: None,
            db,
            sources,
            artwork,
        }
    }

    fn cancel_cover_lookup(&mut self) {
        if let Some(task) = self.cover_task.take() {
            task.abort();
        }
    }

    fn cancel_listen_lookup(&mut self) {
        self.listen_rev = None;
        if let Some(task) = self.listen_task.take() {
            task.abort();
        }
    }

    fn take_found(&mut self, found: Found) {
        match found {
            Found::Cover {
                cover,
                artist_photo,
            } => {
                self.cover_task.take();
                if cover.is_some() {
                    self.cover = cover;
                }
                self.artist_photo = artist_photo;
            }
            Found::Album { artist } => self.album_artist = artist,
            Found::Listen(listen) => self.listen = listen,
        }
    }
}

/// The song's own picture put on a public host, since Discord cannot reach this
/// machine or a private server and must not see a signed URL: the one embedded
/// in its file, else the cover Kopuz shows for it.
async fn uploaded_own_cover(
    artwork: &crate::ArtworkService,
    sources: &server::sources::Sources,
    track: &reader::Track,
    cover_server: Option<&str>,
) -> Option<String> {
    if let Some(path) = track.id.local_path()
        && let Some(url) =
            discord_presence::cover_upload::uploaded_cover_url(path, cover_server).await
    {
        return Some(url);
    }
    let cover = reader::CoverRef::for_track(track);
    if !needs_upload(&cover) {
        return None;
    }
    if let reader::CoverRef::Local(path) = &cover {
        return discord_presence::cover_upload::uploaded_cover_url_from_image_file(
            path,
            cover_server,
        )
        .await;
    }
    let server = sources.server.as_ref();
    let cover_key = format!(
        "{}|{cover:?}",
        server.map_or("", |server| server.url.as_str())
    );
    match artwork.fetch_cover(server, cover, false).await {
        Ok(payload) => {
            discord_presence::cover_upload::uploaded_cover_url_for_bytes(
                &cover_key,
                payload.bytes,
                cover_server,
            )
            .await
        }
        Err(error) => {
            tracing::debug!(%error, "cover unavailable for Discord");
            None
        }
    }
}

/// Covers that Discord cannot reach directly and must be uploaded when
/// `upload_cover` is enabled: local image files (folder art & Nextcloud cache)
/// and private media server items (Subsonic & Jellyfin). Public URLs are left
/// to the direct/MusicBrainz/iTunes path.
fn needs_upload(cover: &reader::CoverRef) -> bool {
    matches!(
        cover,
        reader::CoverRef::SubsonicItem { .. }
            | reader::CoverRef::JellyfinItem { .. }
            | reader::CoverRef::PlexThumb { .. }
            | reader::CoverRef::Local(_)
    )
}

/// The first credited artist's photo that is on a public host, else one filed under the artist line's name.
fn public_artist_photo(
    photos: &std::collections::HashMap<(String, String), reader::ArtistImageRef>,
    source: &str,
    credits: &[reader::ArtistCredit],
    artist: &str,
) -> Option<String> {
    let public = |photo: &reader::ArtistImageRef| match photo {
        reader::ArtistImageRef::Remote(url)
            if discord_presence::cover_art::is_public_image(url) =>
        {
            Some(url.clone())
        }
        _ => None,
    };
    let credited = credits
        .iter()
        .filter_map(|credit| credit.key.clone())
        .find_map(|key| photos.get(&(source.to_string(), key)).and_then(public));
    credited.or_else(|| {
        let normalized = utils::artist::normalize_artist_key(artist);
        let plain = artist.trim().to_lowercase();
        photos
            .iter()
            .filter(|((filed_source, key), _)| {
                let key = key.trim().to_lowercase();
                filed_source == source && (key == normalized || key == plain)
            })
            .find_map(|(_, photo)| public(photo))
    })
}

/// The song `key` and what plays after it, when the active source's keys mean the same song on another install.
fn listen_queue(
    db: db::Db,
    sources: &server::sources::Sources,
    mirror: &crate::session::QueueMirrorSnapshot,
    key: &str,
) -> Option<Listen> {
    let service = sources.active_service()?;
    if !server::source::active(db, sources).listen_links() {
        return None;
    }
    let start = match mirror.tracks.get(mirror.position) {
        Some(track) if track.id.key() == key => mirror.position,
        _ => mirror
            .tracks
            .iter()
            .position(|track| track.id.key() == key)?,
    };
    let keys: Vec<String> = mirror.tracks[start..]
        .iter()
        .filter(|track| track.id.service() == Some(service))
        .map(|track| track.id.key().into_owned())
        .collect();
    (keys.first().map(String::as_str) == Some(key)).then_some((service, keys))
}

impl Drop for DiscordState {
    fn drop(&mut self) {
        self.cancel_cover_lookup();
        self.cancel_listen_lookup();
    }
}

/// Update Discord presence from playback state and preferences. Cover results
/// are keyed by track so late responses cannot overwrite the current picture.
pub fn spawn_discord_presence(
    session: &SessionHandle,
    db: db::Db,
    mut config: watch::Receiver<config::Settings>,
    mut sources: watch::Receiver<Arc<server::sources::Sources>>,
    mut paused: watch::Receiver<bool>,
    artwork: Arc<crate::ArtworkService>,
) -> tokio::task::JoinHandle<()> {
    let mut events = session.subscribe();
    let session = session.clone();
    tokio::spawn(async move {
        let mut presence = None;
        let initial_options = PresenceOptions::of(&config.borrow(), &paused);
        if !hold_connection(&mut presence, initial_options.enabled) {
            return;
        }
        let (cover_tx, mut cover_rx) = tokio::sync::mpsc::unbounded_channel::<(String, Found)>();
        let mut discord = DiscordState::new(db, sources.clone(), Some(artwork));
        let mut last_state: Option<(Box<PlayerState>, Instant)> = None;
        let mut keepalive = tokio::time::interval(Duration::from_secs(DISCORD_TICK_SECS));
        keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut pause_open = true;
        let mut config_open = true;
        let mut sources_open = true;

        loop {
            tokio::select! {
                event = next_discord_event(&mut events, &session) => {
                    let Some(event) = event else { break };
                    match event {
                        DiscordEvent::State(state) => {
                            let received = Instant::now();
                            let service = sources.borrow().active_service();
                            let options = PresenceOptions::of(&config.borrow(), &paused);
                            if !present(&mut presence, &options, service, &state, received, &mut discord, &session, &cover_tx) {
                                break;
                            }
                            last_state = Some((state, received));
                        }
                        DiscordEvent::Position { token, anchor } => {
                            if let Some((state, received)) = &mut last_state
                                && apply_position_anchor(state, token, anchor)
                            {
                                *received = Instant::now();
                                let service = sources.borrow().active_service();
                                let options = PresenceOptions::of(&config.borrow(), &paused);
                                if !present(&mut presence, &options, service, state, *received, &mut discord, &session, &cover_tx) {
                                    break;
                                }
                            }
                        }
                        DiscordEvent::Ignore => continue,
                    }
                }
                resolved = cover_rx.recv() => {
                    let Some((song_key, found)) = resolved else { break };
                    if song_key == discord.cover_song_key {
                        discord.take_found(found);
                        if let Some((state, received)) = &last_state {
                            let service = sources.borrow().active_service();
                            let options = PresenceOptions::of(&config.borrow(), &paused);
                            if !present(&mut presence, &options, service, state, *received, &mut discord, &session, &cover_tx) {
                                break;
                            }
                        }
                    }
                }
                changed = paused.changed(), if pause_open => {
                    if changed.is_err() {
                        pause_open = false;
                        continue;
                    }
                    if let Some((state, received)) = &last_state {
                        let service = sources.borrow().active_service();
                        let options = PresenceOptions::of(&config.borrow(), &paused);
                        if !present(&mut presence, &options, service, state, *received, &mut discord, &session, &cover_tx) {
                            break;
                        }
                    }
                }
                changed = config.changed(), if config_open => {
                    if changed.is_err() {
                        config_open = false;
                        continue;
                    }
                    let options = PresenceOptions::of(&config.borrow(), &paused);
                    let kept = match &last_state {
                        Some((state, received)) => {
                            let service = sources.borrow().active_service();
                            present(&mut presence, &options, service, state, *received, &mut discord, &session, &cover_tx)
                        }
                        None => hold_connection(&mut presence, options.enabled),
                    };
                    if !kept {
                        break;
                    }
                }
                changed = sources.changed(), if sources_open => {
                    if changed.is_err() {
                        sources_open = false;
                        continue;
                    }
                    if let Some((state, received)) = &last_state {
                        let service = sources.borrow().active_service();
                        let options = PresenceOptions::of(&config.borrow(), &paused);
                        if !present(&mut presence, &options, service, state, *received, &mut discord, &session, &cover_tx) {
                            break;
                        }
                    }
                }
                _ = keepalive.tick(), if discord.last_enabled => {
                    if let Some(presence) = &presence {
                        presence.tick();
                    }
                }
            }
        }
    })
}

/// Hold the Discord IPC connection only while presence is enabled; answers false when presence cannot exist on this platform.
fn hold_connection(slot: &mut Option<Arc<discord_presence::Presence>>, enabled: bool) -> bool {
    match (enabled, slot.is_some()) {
        (true, false) => match discord_presence::Presence::new(DISCORD_APP_ID) {
            Ok(presence) => {
                *slot = Some(Arc::new(presence));
                true
            }
            Err(error) => {
                if cfg!(target_os = "android") {
                    tracing::debug!(%error, "discord presence unavailable");
                } else {
                    tracing::info!(%error, "discord presence unavailable");
                }
                false
            }
        },
        (false, true) => {
            if let Some(presence) = slot.take()
                && let Err(error) = presence.disconnect()
            {
                tracing::debug!(%error, "closing the discord connection failed");
            }
            true
        }
        _ => true,
    }
}

/// Project `state` over a connection opened for it, clearing the card before a disable closes the connection.
#[allow(clippy::too_many_arguments)]
fn present(
    slot: &mut Option<Arc<discord_presence::Presence>>,
    options: &PresenceOptions,
    service: Option<config::MusicService>,
    state: &PlayerState,
    received: Instant,
    discord: &mut DiscordState,
    session: &SessionHandle,
    cover_tx: &tokio::sync::mpsc::UnboundedSender<(String, Found)>,
) -> bool {
    if options.enabled && !hold_connection(slot, true) {
        return false;
    }
    match slot.as_deref() {
        Some(presence) => project(
            presence, options, service, state, received, discord, session, cover_tx,
        ),
        None => {
            discord.cancel_cover_lookup();
            discord.cancel_listen_lookup();
            discord.cover_lookup_attempted = false;
            discord.was_playing = state.phase == Phase::Playing;
            discord.last_enabled = false;
            discord.sent_times = None;
            discord.last_signature.clear();
        }
    }
    hold_connection(slot, options.enabled)
}

/// What the presence card shows: its settings, and the pause toggle the daemon keeps beside them.
#[derive(Clone)]
struct PresenceOptions {
    enabled: bool,
    paused: bool,
    source: bool,
    upload_cover: bool,
    own_cover_only: bool,
    listen_button: bool,
    name_template: config::DiscordNameTemplate,
    small_badge: config::DiscordSmallBadge,
    show_album: bool,
    hide_details: bool,
    hide_remote: bool,
    provider_links: bool,
    cover_server: String,
}

impl PresenceOptions {
    fn of(config: &config::Settings, paused: &watch::Receiver<bool>) -> Self {
        Self {
            enabled: config.integrations.discord_presence.unwrap_or(true),
            paused: *paused.borrow(),
            source: config.integrations.discord_presence_source.unwrap_or(true),
            upload_cover: config
                .integrations
                .discord_presence_upload_cover
                .unwrap_or(false),
            own_cover_only: config.integrations.discord_presence_own_cover_only,
            listen_button: config
                .integrations
                .discord_presence_listen_button
                .unwrap_or(true),
            name_template: config.integrations.discord_presence_name_template,
            small_badge: config.integrations.discord_presence_small_badge,
            show_album: config.integrations.discord_presence_show_album,
            hide_details: config.integrations.discord_presence_hide_details,
            hide_remote: config.integrations.discord_presence_hide_remote,
            provider_links: config.integrations.discord_presence_provider_links,
            cover_server: config.integrations.discord_presence_cover_server.clone(),
        }
    }
}

const KOPUZ_ICON_URL: &str =
    "https://raw.githubusercontent.com/Kopuz-org/kopuz/master/apps/kopuz/assets/logo.png";

fn provider_link(
    track_uid: &str,
    service: Option<config::MusicService>,
) -> Option<(String, String)> {
    let service = service?;
    let (prefix, item_id) = track_uid.split_once(':')?;
    if !prefix.eq_ignore_ascii_case(service.id()) {
        return None;
    }
    let url = service.song_url(item_id)?;
    Some((format!("Open on {}", service.display_name()), url))
}

fn small_badge_asset(
    badge: config::DiscordSmallBadge,
    artist: &str,
    artist_photo: Option<&str>,
    hide_details: bool,
) -> (Option<String>, Option<String>) {
    use config::DiscordSmallBadge as B;
    if hide_details {
        return match badge {
            B::KopuzIcon => (Some(KOPUZ_ICON_URL.to_string()), Some("Kopuz".to_string())),
            _ => (None, None),
        };
    }
    match badge {
        B::Off => (None, None),
        B::KopuzIcon => (Some(KOPUZ_ICON_URL.to_string()), Some("Kopuz".to_string())),
        B::ArtistPhoto => match artist_photo {
            Some(url) => (
                Some(url.to_string()),
                (!artist.trim().is_empty()).then(|| artist.to_string()),
            ),
            None => (None, None),
        },
    }
}

/// The artist line of a paused card, cut so that Discord's limit never takes the word "Paused".
fn paused_line(artist: &str) -> String {
    const SUFFIX: &str = " • Paused";
    let artist = match artist.trim() {
        "" => "Kopuz",
        artist => artist,
    };
    let room = discord_presence::MAX_TEXT_CHARS - SUFFIX.chars().count();
    let kept: String = artist.chars().take(room).collect();
    format!("{}{SUFFIX}", kept.trim_end())
}

#[allow(clippy::too_many_arguments)]
fn project(
    presence: &dyn PresenceSink,
    options: &PresenceOptions,
    service: Option<config::MusicService>,
    state: &PlayerState,
    received: Instant,
    discord: &mut DiscordState,
    session: &SessionHandle,
    cover_tx: &tokio::sync::mpsc::UnboundedSender<(String, Found)>,
) {
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    project_at(
        presence,
        options,
        service,
        state,
        received,
        now_secs,
        discord,
        Some(session),
        cover_tx,
    );
}

#[allow(clippy::too_many_arguments)]
fn project_at(
    presence: &dyn PresenceSink,
    options: &PresenceOptions,
    service: Option<config::MusicService>,
    state: &PlayerState,
    received: Instant,
    now_secs: i64,
    discord: &mut DiscordState,
    session: Option<&SessionHandle>,
    cover_tx: &tokio::sync::mpsc::UnboundedSender<(String, Found)>,
) {
    let elsewhere = state
        .external
        .as_ref()
        .is_some_and(|it| it.device.is_some());
    let suppressed_remote = options.hide_remote && elsewhere;
    let enabled = options.enabled && !suppressed_remote;
    let paused_enabled = options.paused;
    let provider_name = config::MusicService::card_name(service);
    let playing = state.phase == Phase::Playing;
    let paused = state.phase == Phase::Paused;
    let track = state.track.as_ref();
    let title = track.map(|t| t.title.clone()).unwrap_or_default();
    let artist = track.map(|t| t.artist.clone()).unwrap_or_default();
    let album = track.map(|t| t.album.clone()).unwrap_or_default();
    let track_uid = track.map(|t| t.uid.as_str()).unwrap_or_default();
    let source_key = discord.sources.borrow().active.as_str().to_string();
    let track_key = track.map_or("", |t| t.key.as_str());
    let song_key = format!(
        "{source_key}|{track_key}|{title}|{artist}|{album}|{}|{}|{}",
        options.upload_cover, options.own_cover_only, options.cover_server
    );
    if song_key != discord.cover_song_key {
        discord.cancel_cover_lookup();
        discord.cancel_listen_lookup();
        discord.cover_song_key = song_key.clone();
        discord.cover_lookup_attempted = false;
        discord.cover = None;
        discord.artist_photo = None;
        discord.listen = None;
        discord.album_artist = None;
    }

    let is_loading = enabled && !playing && matches!(state.intent, Intent::Loading { .. });
    let wants_card = enabled && !title.is_empty() && (playing || (paused && paused_enabled));
    if !wants_card && !is_loading {
        discord.cancel_cover_lookup();
        discord.cover_lookup_attempted = false;
    }

    let duration_secs = track
        .and_then(|t| t.duration_ms)
        .map(|ms| ms / 1000)
        .unwrap_or(u64::MAX);
    let stale_anchor = state.position.is_some_and(|anchor| {
        discord
            .anchored
            .as_ref()
            .is_some_and(|(uid, at_ms)| *at_ms == anchor.at_ms && uid != track_uid)
    });
    if let Some(anchor) = state.position
        && !stale_anchor
    {
        discord.anchored = Some((track_uid.to_string(), anchor.at_ms));
    }
    let progress_ms = if duration_secs == u64::MAX || stale_anchor {
        0
    } else {
        interpolated_ms(state, received)
    };
    let listen_url = discord
        .listen
        .as_ref()
        .filter(|_| options.listen_button && !options.hide_details)
        .and_then(|(service, keys)| {
            crate::listen_link::ListenLink::url(
                *service,
                crate::listen_link::At::now(progress_ms / 1000, playing),
                keys.iter().map(String::as_str),
            )
        });
    let provider_button = (options.provider_links && !options.hide_details)
        .then(|| provider_link(track_uid, service))
        .flatten();

    let named_artist = match options.name_template {
        config::DiscordNameTemplate::AlbumArtist => {
            discord.album_artist.as_deref().unwrap_or(&artist)
        }
        _ => artist.as_str(),
    };
    let activity_name = options.name_template.activity_name(
        options.source,
        provider_name,
        &title,
        named_artist,
        options.hide_details,
    );
    let (small_image, small_text) = small_badge_asset(
        options.small_badge,
        &artist,
        discord.artist_photo.as_deref(),
        options.hide_details,
    );
    let name_in_status = options.name_template != config::DiscordNameTemplate::Kopuz;
    let details = if options.hide_details {
        "Listening to music".to_string()
    } else {
        title.clone()
    };
    let base_state = if options.hide_details {
        "Kopuz".to_string()
    } else {
        artist.clone()
    };
    let large_image = (!options.hide_details)
        .then_some(discord.cover.as_deref())
        .flatten();
    let large_text = (!options.hide_details && options.show_album && large_image.is_some())
        .then_some(album.as_str());

    let buttons: Vec<(&str, &str)> = listen_url
        .as_deref()
        .map(|url| ("Listen on Kopuz", url))
        .into_iter()
        .chain(
            provider_button
                .as_ref()
                .map(|(label, url)| (label.as_str(), url.as_str())),
        )
        .collect();

    let listen_sig = listen_url.as_deref().and_then(|url| url.rsplit('/').next());
    let signature = format!(
        "{enabled}|{playing}|{details}|{base_state}|{activity_name:?}|{large_image:?}|{large_text:?}|{small_image:?}|{small_text:?}|{listen_sig:?}|{provider_button:?}"
    );
    let payload_changed = signature != discord.last_signature;

    if wants_card
        && options.listen_button
        && !options.hide_details
        && discord.listen_rev != Some(state.queue.rev)
        && let Some(session) = session
    {
        let settle = match discord.listen_rev.replace(state.queue.rev) {
            Some(_) => Duration::from_secs(1),
            None => Duration::ZERO,
        };
        let (session, tx) = (session.clone(), cover_tx.clone());
        let (db, sources) = (discord.db.clone(), discord.sources.borrow().clone());
        let (song_key, key) = (song_key.clone(), track_key.to_string());
        let lookup = tokio::spawn(async move {
            tokio::time::sleep(settle).await;
            let mirror = session.queue_mirror().await;
            let listen = listen_queue(db, &sources, &mirror, &key);
            let _ = tx.send((song_key, Found::Listen(listen)));
        });
        if let Some(older) = discord.listen_task.replace(lookup) {
            older.abort();
        }
    }

    if wants_card && !options.hide_details && !discord.cover_lookup_attempted {
        discord.cover_lookup_attempted = true;
        if let Some(session) = session {
            let tx = cover_tx.clone();
            let (artist_c, album_c) = (artist.clone(), album.clone());
            let session = session.clone();
            let key = track.map(|t| t.key.clone()).unwrap_or_default();
            let album_id = track.map(|t| t.album_id.clone()).unwrap_or_default();
            let upload_cover = options.upload_cover;
            let own_cover_only = options.own_cover_only;
            let cover_server =
                (!options.cover_server.trim().is_empty()).then(|| options.cover_server.clone());
            let (db, sources) = (discord.db.clone(), discord.sources.borrow().clone());
            let artwork = discord.artwork.clone();
            discord.cover_task = Some(tokio::spawn(async move {
                let mirror = session.queue_mirror().await;
                let album = db.album(&sources.active, &album_id).await.ok().flatten();
                let album_artist = album
                    .map(|album| album.artist)
                    .filter(|artist| !artist.trim().is_empty());
                let _ = tx.send((
                    song_key.clone(),
                    Found::Album {
                        artist: album_artist,
                    },
                ));
                let track = mirror
                    .tracks
                    .into_iter()
                    .find(|track| track.id.key() == key);
                let resolved = match track
                    .as_ref()
                    .and_then(discord_presence::cover_art::source_cover_art_url)
                {
                    Some(url) => Some(url),
                    None if session.offline().offline_mode() => None,
                    None => {
                        let found = if upload_cover && own_cover_only {
                            None
                        } else {
                            let mbid = track
                                .as_ref()
                                .and_then(|track| track.musicbrainz_release_id.clone());
                            discord_presence::cover_art::resolve_cover_art_url_cached(
                                mbid.as_deref(),
                                &artist_c,
                                &album_c,
                            )
                            .await
                        };
                        match (found, track.as_ref(), artwork.as_ref()) {
                            (None, Some(track), Some(artwork)) if upload_cover => {
                                uploaded_own_cover(
                                    artwork,
                                    &sources,
                                    track,
                                    cover_server.as_deref(),
                                )
                                .await
                            }
                            (found, ..) => found,
                        }
                    }
                };
                let credits = track.as_ref().map_or(&[][..], |track| &track.credits);
                let artist_photo = db.artist_images().await.ok().and_then(|(_, photos)| {
                    public_artist_photo(&photos, sources.active.as_str(), credits, &artist_c)
                });
                let _ = tx.send((
                    song_key,
                    Found::Cover {
                        cover: resolved,
                        artist_photo,
                    },
                ));
            }));
        }
    }

    if is_loading {
        return;
    }

    if playing && !title.is_empty() {
        if enabled {
            let song_changed = title != discord.last_title || track_key != discord.last_track_key;
            let resumed = !discord.was_playing;
            let toggled_on = !discord.last_enabled;
            let rate = f64::from(heard_rate(state));
            let start_time = now_secs - (progress_ms as f64 / 1000.0 / rate) as i64;
            let end_time = (duration_secs != u64::MAX)
                .then(|| start_time + (duration_secs as f64 / rate) as i64);
            let drifted = |sent: i64, now: i64| (now - sent).abs() > CLOCK_DRIFT_TOLERANCE_SECS;
            let clock_drifted =
                discord
                    .sent_times
                    .zip(end_time)
                    .is_some_and(|((start, end), end_time)| {
                        drifted(start, start_time) || drifted(end, end_time)
                    });
            if song_changed || resumed || toggled_on || payload_changed || clock_drifted {
                discord.last_title = title.clone();
                discord.last_track_key = track_key.to_string();
                discord.last_signature = signature;
                discord.sent_times = end_time.map(|end| (start_time, end));
                presence.set_activity(discord_presence::ActivityUpdate {
                    details: &details,
                    state: &base_state,
                    name: activity_name.as_deref(),
                    name_in_status,
                    timestamps: Some((start_time, end_time)),
                    large_image,
                    large_text,
                    small_image: small_image.as_deref(),
                    small_text: small_text.as_deref(),
                    buttons,
                });
            }
        } else if !discord.last_signature.is_empty() || discord.last_enabled {
            discord.last_signature.clear();
            discord.sent_times = None;
            presence.clear_activity();
        }
    } else if enabled && paused && paused_enabled && !title.is_empty() {
        if discord.was_playing || !discord.last_enabled || payload_changed {
            discord.last_title = title.clone();
            discord.last_track_key = track_key.to_string();
            discord.last_signature = signature;
            discord.sent_times = None;
            let paused_state = paused_line(&base_state);
            presence.set_activity(discord_presence::ActivityUpdate {
                details: &details,
                state: &paused_state,
                name: activity_name.as_deref(),
                name_in_status,
                timestamps: None,
                large_image,
                large_text,
                small_image: small_image.as_deref(),
                small_text: small_text.as_deref(),
                buttons,
            });
        }
    } else if !discord.last_signature.is_empty() || discord.was_playing {
        discord.last_signature.clear();
        discord.sent_times = None;
        presence.clear_activity();
    }

    discord.was_playing = playing;
    discord.last_enabled = enabled;
}

/// The integration ids a client addresses these by.
const DISCORD: &str = "discord";
const LISTENBRAINZ: &str = "listenbrainz";
const LIBREFM: &str = "librefm";

/// The field keys a form and its answers agree on.
const PRESENCE: &str = "presence";
const PAUSED: &str = "paused";
const PRESENCE_SOURCE: &str = "source";
const UPLOAD_COVER: &str = "upload_cover";
const OWN_COVER_ONLY: &str = "own_cover_only";
const LISTEN_BUTTON: &str = "listen_button";
const NAME_TEMPLATE: &str = "name_template";
const SMALL_BADGE: &str = "small_badge";
const SHOW_ALBUM: &str = "show_album";
const HIDE_DETAILS: &str = "hide_details";
const HIDE_REMOTE: &str = "hide_remote";
const PROVIDER_LINKS: &str = "provider_links";
const COVER_SERVER: &str = "cover_server";
const TOKEN: &str = "token";

fn toggle_field(key: &str, config_key: &str, value: bool) -> FieldSpec {
    FieldSpec {
        key: key.to_string(),
        label: Text::key(config_key),
        kind: FieldKind::Toggle,
        value: Some(value.to_string()),
        config_key: Some(config_key.to_string()),
        ..Default::default()
    }
}

/// A credential row: it carries no value out, only somewhere to type a new one. No settings layer holds a credential, so it has no settings key to lock.
fn secret_field(key: &str, label: Text, placeholder: &str) -> FieldSpec {
    FieldSpec {
        key: key.to_string(),
        label,
        placeholder: Some(Text::key(placeholder)),
        kind: FieldKind::Secret,
        ..Default::default()
    }
}

fn choice_field(key: &str, config_key: &str, value: &str, options: Vec<ChoiceOption>) -> FieldSpec {
    FieldSpec {
        key: key.to_string(),
        label: Text::key(config_key),
        kind: FieldKind::Choice {
            options,
            custom: false,
        },
        value: Some(value.to_string()),
        config_key: Some(config_key.to_string()),
        ..Default::default()
    }
}

fn choice_option(value: &str, key: &str) -> ChoiceOption {
    ChoiceOption {
        value: value.into(),
        label: Text::key(key),
        unavailable: None,
    }
}

fn text_field(
    key: &str,
    label: Text,
    placeholder: &str,
    kind: FieldKind,
    value: &str,
) -> FieldSpec {
    FieldSpec {
        key: key.to_string(),
        label,
        placeholder: Some(Text::key(placeholder)),
        kind,
        value: Some(value.to_string()),
        ..Default::default()
    }
}

fn discord(config: &config::Settings, paused: bool) -> IntegrationInfo {
    let presence = config.integrations.discord_presence.unwrap_or(true);
    let name_options = vec![
        choice_option(
            config::DiscordNameTemplate::Kopuz.value_str(),
            "discord_name_kopuz",
        ),
        choice_option(
            config::DiscordNameTemplate::Provider.value_str(),
            "discord_name_provider",
        ),
        choice_option(config::DiscordNameTemplate::Music.value_str(), "music"),
        choice_option(
            config::DiscordNameTemplate::TrackTitle.value_str(),
            "track_title",
        ),
        choice_option(config::DiscordNameTemplate::Artist.value_str(), "artist"),
        choice_option(
            config::DiscordNameTemplate::AlbumArtist.value_str(),
            "album_artist",
        ),
        choice_option(
            config::DiscordNameTemplate::ArtistTitle.value_str(),
            "discord_name_artist_title",
        ),
    ];
    let badge_options = vec![
        choice_option(config::DiscordSmallBadge::Off.value_str(), "crossfade_off"),
        choice_option(
            config::DiscordSmallBadge::ArtistPhoto.value_str(),
            "discord_badge_artist",
        ),
        choice_option(
            config::DiscordSmallBadge::KopuzIcon.value_str(),
            "discord_badge_kopuz",
        ),
    ];
    IntegrationInfo {
        id: DISCORD.to_string(),
        name: Text::key("discord_presence"),
        icon: Icon::Class("fa-brands fa-discord".into()),
        configured: presence,
        connect: ConnectKind::None,
        fields: vec![
            toggle_field(PRESENCE, "discord_presence", presence),
            FieldSpec {
                config_key: None,
                ..toggle_field(PAUSED, "discord_presence_paused", paused)
            },
            choice_field(
                NAME_TEMPLATE,
                "discord_presence_name_template",
                config
                    .integrations
                    .discord_presence_name_template
                    .value_str(),
                name_options,
            ),
            choice_field(
                SMALL_BADGE,
                "discord_presence_small_badge",
                config.integrations.discord_presence_small_badge.value_str(),
                badge_options,
            ),
            toggle_field(
                PRESENCE_SOURCE,
                "discord_presence_source",
                config.integrations.discord_presence_source.unwrap_or(true),
            ),
            toggle_field(
                SHOW_ALBUM,
                "discord_presence_show_album",
                config.integrations.discord_presence_show_album,
            ),
            toggle_field(
                HIDE_DETAILS,
                "discord_presence_hide_details",
                config.integrations.discord_presence_hide_details,
            ),
            toggle_field(
                HIDE_REMOTE,
                "discord_presence_hide_remote",
                config.integrations.discord_presence_hide_remote,
            ),
            FieldSpec {
                help: Some(Text::key("discord_presence_listen_button_help")),
                ..toggle_field(
                    LISTEN_BUTTON,
                    "discord_presence_listen_button",
                    config
                        .integrations
                        .discord_presence_listen_button
                        .unwrap_or(true),
                )
            },
            toggle_field(
                PROVIDER_LINKS,
                "discord_presence_provider_links",
                config.integrations.discord_presence_provider_links,
            ),
            FieldSpec {
                help: Some(Text::key("discord_presence_upload_cover_help")),
                ..toggle_field(
                    UPLOAD_COVER,
                    "discord_presence_upload_cover",
                    config
                        .integrations
                        .discord_presence_upload_cover
                        .unwrap_or(false),
                )
            },
            FieldSpec {
                help: Some(Text::key("discord_presence_own_cover_only_help")),
                show_when: Some(FieldValue::new(UPLOAD_COVER, "true")),
                ..toggle_field(
                    OWN_COVER_ONLY,
                    "discord_presence_own_cover_only",
                    config.integrations.discord_presence_own_cover_only,
                )
            },
            FieldSpec {
                config_key: Some("discord_presence_cover_server".to_string()),
                help: Some(Text::key("discord_presence_cover_server_help")),
                show_when: Some(FieldValue::new(UPLOAD_COVER, "true")),
                ..text_field(
                    COVER_SERVER,
                    Text::key("discord_presence_cover_server"),
                    "discord_presence_cover_server_placeholder",
                    FieldKind::Text,
                    &config.integrations.discord_presence_cover_server,
                )
            },
        ],
    }
}

fn listenbrainz(credentials: &Credentials) -> IntegrationInfo {
    IntegrationInfo {
        id: LISTENBRAINZ.to_string(),
        name: Text::key("listenbrainz"),
        icon: Icon::Class("fa-solid fa-compact-disc".into()),
        configured: !credentials.musicbrainz_token.trim().is_empty(),
        // Android has no desktop browser profile to take a session from.
        connect: if cfg!(target_os = "android") {
            ConnectKind::None
        } else {
            ConnectKind::BrowserProfile
        },
        fields: vec![secret_field(
            TOKEN,
            Text::key("listenbrainz"),
            "listenbrainz_token_placeholder",
        )],
    }
}

fn librefm(credentials: &Credentials) -> IntegrationInfo {
    IntegrationInfo {
        id: LIBREFM.to_string(),
        name: Text::key("librefm"),
        icon: Icon::Class("fa-solid fa-music".into()),
        configured: !credentials.librefm_session_key.trim().is_empty(),
        // Android does not yet wire the browser callback flow for Libre.fm.
        connect: if cfg!(target_os = "android") {
            ConnectKind::None
        } else {
            ConnectKind::WebSignIn
        },
        fields: Vec::new(),
    }
}

/// What this build publishes, in the order a settings page lists it.
fn all(config: &config::Settings, credentials: &Credentials, paused: bool) -> Vec<IntegrationInfo> {
    let mut published = Vec::new();

    if !cfg!(target_os = "android") {
        published.push(discord(config, paused));
    }
    published.push(listenbrainz(credentials));
    published.push(librefm(credentials));
    published.extend(crate::plugin_integrations::infos(credentials));
    published
}

fn info_of(
    id: &str,
    config: &config::Settings,
    credentials: &Credentials,
    paused: bool,
) -> Result<IntegrationInfo, ApiError> {
    all(config, credentials, paused)
        .into_iter()
        .find(|info| info.id == id)
        .ok_or_else(|| ApiError::not_found("no such integration"))
}

/// The settings keys an answer set would actually write. A field nobody
/// answered writes nothing, and neither does a secret answered empty.
fn write_keys(info: &IntegrationInfo, values: &[FieldValue]) -> Vec<config::SettingKey> {
    info.fields
        .iter()
        .filter(|field| match value_of(values, &field.key) {
            Some(value) => !matches!(field.kind, FieldKind::Secret) || !value.trim().is_empty(),
            None => false,
        })
        .filter_map(|field| field.config_key.as_deref())
        .filter_map(config::SettingKey::named)
        .collect()
}

/// Keep what is stored unless a new secret was actually typed; emptying a
/// field is not how a credential is dropped.
fn set_secret(values: &[FieldValue], key: &str, stored: &mut String) {
    if let Some(value) = value_of(values, key).map(str::trim)
        && !value.is_empty()
    {
        *stored = value.to_string();
    }
}

fn set_toggle(values: &[FieldValue], key: &str, stored: &mut Option<bool>) {
    if let Some(value) = value_of(values, key) {
        *stored = Some(value == "true");
    }
}

fn apply_presence(values: &[FieldValue], config: &mut config::Settings) {
    set_toggle(values, PRESENCE, &mut config.integrations.discord_presence);
    set_toggle(
        values,
        PRESENCE_SOURCE,
        &mut config.integrations.discord_presence_source,
    );
    set_toggle(
        values,
        UPLOAD_COVER,
        &mut config.integrations.discord_presence_upload_cover,
    );
    set_toggle(
        values,
        LISTEN_BUTTON,
        &mut config.integrations.discord_presence_listen_button,
    );
    if let Some(value) = value_of(values, NAME_TEMPLATE) {
        config.integrations.discord_presence_name_template =
            config::DiscordNameTemplate::from_value_str(value);
    }
    if let Some(value) = value_of(values, SMALL_BADGE) {
        config.integrations.discord_presence_small_badge =
            config::DiscordSmallBadge::from_value_str(value);
    }
    if let Some(value) = value_of(values, SHOW_ALBUM) {
        config.integrations.discord_presence_show_album = value == "true";
    }
    if let Some(value) = value_of(values, HIDE_DETAILS) {
        config.integrations.discord_presence_hide_details = value == "true";
    }
    if let Some(value) = value_of(values, HIDE_REMOTE) {
        config.integrations.discord_presence_hide_remote = value == "true";
    }
    if let Some(value) = value_of(values, PROVIDER_LINKS) {
        config.integrations.discord_presence_provider_links = value == "true";
    }
    if let Some(value) = value_of(values, OWN_COVER_ONLY) {
        config.integrations.discord_presence_own_cover_only = value == "true";
    }
    if let Some(value) = value_of(values, COVER_SERVER) {
        config.integrations.discord_presence_cover_server = value.trim().to_string();
    }
}

fn apply_credentials(id: &str, values: &[FieldValue], credentials: &mut Credentials) {
    if id == LISTENBRAINZ {
        set_secret(values, TOKEN, &mut credentials.musicbrainz_token);
    }
}

/// Clearing drops more than an integration publishes: a session key is held but never rendered.
fn clear_credentials(id: &str, credentials: &mut Credentials) {
    match id {
        LISTENBRAINZ => credentials.musicbrainz_token.clear(),
        LIBREFM => credentials.librefm_session_key.clear(),
        _ => {}
    }
}

fn database_error(error: db::DbError) -> ApiError {
    ApiError::internal(format!("database error: {error}"))
}

/// Whether Discord presence stays up while playback is paused; stored before the presence task sees it.
#[derive(Clone)]
pub struct PresencePause {
    db: db::Db,
    held: Arc<watch::Sender<bool>>,
    writer: Arc<tokio::sync::Mutex<()>>,
}

impl PresencePause {
    pub async fn load(db: &db::Db) -> Result<Self, db::DbError> {
        let paused = db.discord_presence_paused().await?.unwrap_or(true);
        Ok(Self {
            db: db.clone(),
            held: Arc::new(watch::channel(paused).0),
            writer: Arc::new(tokio::sync::Mutex::new(())),
        })
    }

    pub fn get(&self) -> bool {
        *self.held.borrow()
    }

    pub fn watch(&self) -> watch::Receiver<bool> {
        self.held.subscribe()
    }

    pub async fn set(&self, paused: bool) -> Result<(), db::DbError> {
        let _writing = self.writer.lock().await;
        self.db.set_discord_presence_paused(paused).await?;
        self.held.send_replace(paused);
        Ok(())
    }
}

/// Scrobbling, metadata and presence accounts.
///
/// Credentials are write-only: callers answer a published field list and ask
/// whether an account is configured, never what it holds.
pub struct IntegrationService {
    config: Arc<crate::config_service::ConfigService>,
    credentials: CredentialStore,
    presence_pause: PresencePause,
    plugins: Arc<crate::plugin_integrations::PluginIntegrations>,
}

impl IntegrationService {
    pub fn new(
        config: Arc<crate::config_service::ConfigService>,
        credentials: CredentialStore,
        presence_pause: PresencePause,
    ) -> Arc<Self> {
        Arc::new(Self {
            plugins: crate::plugin_integrations::PluginIntegrations::new(credentials.clone()),
            config,
            credentials,
            presence_pause,
        })
    }

    /// The integration plugins turned on.
    pub fn plugins(&self) -> &Arc<crate::plugin_integrations::PluginIntegrations> {
        &self.plugins
    }

    /// What each running integration plugin with a panel shows now.
    pub async fn panels(&self) -> Vec<api::IntegrationPanel> {
        self.plugins.all_controls().await
    }

    /// A panel control of an integration plugin was changed.
    pub async fn act(
        &self,
        id: &str,
        section: &str,
        control: &str,
        value: f32,
        text: &str,
    ) -> Result<(), ApiError> {
        self.plugins.act(id, section, control, value, text).await
    }

    pub async fn list(&self) -> Vec<IntegrationInfo> {
        all(
            &self.config.snapshot().await,
            &self.credentials.snapshot(),
            self.presence_pause.get(),
        )
    }

    async fn info(&self, id: &str) -> Result<IntegrationInfo, ApiError> {
        info_of(
            id,
            &self.config.snapshot().await,
            &self.credentials.snapshot(),
            self.presence_pause.get(),
        )
    }

    /// Answer an integration's fields. An absent key is left alone, and so is
    /// a secret answered empty.
    pub async fn set_settings(
        &self,
        id: &str,
        values: Vec<FieldValue>,
    ) -> Result<IntegrationInfo, ApiError> {
        if id.starts_with(crate::plugin_integrations::ID_PREFIX) {
            return self.plugins.set(id, &values).await;
        }
        let info = self.info(id).await?;
        self.config
            .ensure_unlocked(&write_keys(&info, &values))
            .await?;
        if id == DISCORD {
            if let Some(urls) = value_of(&values, COVER_SERVER).map(str::trim)
                && let Err(reason) = discord_presence::cover_upload::validate_custom_servers(urls)
            {
                return Err(ApiError::invalid_input(reason));
            }
            if let Some(paused) = value_of(&values, PAUSED) {
                self.presence_pause
                    .set(paused == "true")
                    .await
                    .map_err(database_error)?;
            }
            if [
                PRESENCE,
                PRESENCE_SOURCE,
                UPLOAD_COVER,
                OWN_COVER_ONLY,
                LISTEN_BUTTON,
                NAME_TEMPLATE,
                SMALL_BADGE,
                SHOW_ALBUM,
                HIDE_DETAILS,
                HIDE_REMOTE,
                PROVIDER_LINKS,
                COVER_SERVER,
            ]
            .iter()
            .any(|key| value_of(&values, key).is_some())
            {
                self.config
                    .mutate_state(&PRESENCE_KEYS, move |config| {
                        apply_presence(&values, config)
                    })
                    .await?;
            }
        } else {
            let prev_mb = self.credentials.snapshot().musicbrainz_token;
            let mut should_drain = false;
            if id == LISTENBRAINZ
                && let Some(raw) = value_of(&values, TOKEN)
                && !raw.trim().is_empty()
            {
                if !scrobble::listenbrainz::is_valid_token(raw) {
                    return Err(ApiError::invalid_input(
                        "ListenBrainz token is invalid or contains unsupported characters",
                    )
                    .because(ErrorReason::CredentialRejected));
                }
                // Only auto-drain queued listens when connecting fresh or saving
                // the same token; replacing a different account's token must not
                // replay the previous account's backlog into the new account.
                should_drain = prev_mb.trim().is_empty() || prev_mb.trim() == raw.trim();
            }
            let target = id.to_string();
            self.credentials
                .update(move |credentials| apply_credentials(&target, &values, credentials))
                .await
                .map_err(database_error)?;
            if should_drain {
                crate::scrobbler::trigger_drain();
            }
        }
        self.info(id).await
    }

    pub async fn clear(&self, id: &str) -> Result<(), ApiError> {
        if id.starts_with(crate::plugin_integrations::ID_PREFIX) {
            return self.plugins.clear(id).await;
        }
        self.info(id).await?;
        if id == DISCORD {
            self.config.ensure_unlocked(&PRESENCE_KEYS[..1]).await?;
            // Discord holds no credential, so unconfigured means presence off.
            self.config
                .mutate_state(&PRESENCE_KEYS[..1], |config| {
                    config.integrations.discord_presence = Some(false)
                })
                .await?;
        } else {
            let target = id.to_string();
            self.credentials
                .update(move |credentials| clear_credentials(&target, credentials))
                .await
                .map_err(database_error)?;
        }
        Ok(())
    }

    /// Run a service's web sign-in and keep the session key it returns.
    ///
    /// Libre.fm opens an approval page, then trades the token for a session key.
    pub async fn authenticate(&self, id: &str) -> Result<IntegrationInfo, ApiError> {
        let info = self.info(id).await?;
        if info.connect != ConnectKind::WebSignIn {
            return Err(ApiError::unsupported(
                "this integration does not connect with a web sign-in",
            )
            .because(ErrorReason::ConnectNotOffered));
        }
        let prev_key = self.credentials.snapshot().librefm_session_key;
        let session_key =
            web_sign_in(scrobble::librefm::API_KEY, scrobble::librefm::API_SECRET).await?;
        let should_drain = prev_key.trim().is_empty() || prev_key.trim() == session_key.trim();
        self.credentials
            .update(move |credentials| credentials.librefm_session_key = session_key)
            .await
            .map_err(database_error)?;
        if should_drain {
            crate::scrobbler::trigger_drain();
        }
        self.info(id).await
    }

    /// Take an integration's credential from one of [`browser_profiles`] and
    /// keep it once the service accepts it. `profile` must be one of those,
    /// so a client cannot point the daemon at any other directory.
    pub async fn connect_from_browser(
        &self,
        id: &str,
        profile: &str,
    ) -> Result<IntegrationInfo, ApiError> {
        let info = self.info(id).await?;
        // ListenBrainz is the only one offering it, so the token is its.
        if id != LISTENBRAINZ || info.connect != ConnectKind::BrowserProfile {
            return Err(ApiError::unsupported(
                "this integration does not connect from a browser profile",
            )
            .because(ErrorReason::ConnectNotOffered));
        }
        let requested = profile.to_string();
        let profile = tokio::task::spawn_blocking(move || {
            server::cookies::browser_profiles()
                .into_iter()
                .find(|candidate| candidate.dir.to_string_lossy() == requested)
        })
        .await
        .map_err(|error| ApiError::internal(format!("browser profile scan failed: {error}")))?
        .ok_or_else(|| {
            ApiError::not_found("that browser profile is no longer there")
                .because(ErrorReason::BrowserProfileGone)
        })?;
        let token = listenbrainz_token_from(&profile).await?;
        let user = scrobble::listenbrainz::validate_token(&token)
            .await
            .map_err(|error| {
                ApiError::internal(format!("could not reach ListenBrainz: {error}"))
                    .because(ErrorReason::IntegrationUnreachable)
            })?
            .ok_or_else(|| {
                ApiError::invalid_input(
                    "ListenBrainz does not recognise the token from that profile. Paste your token instead.",
                )
                .because(ErrorReason::CredentialRejected)
            })?;
        tracing::info!(%user, browser = profile.browser.id(), "connected to listenbrainz from a browser");
        let prev_mb = self.credentials.snapshot().musicbrainz_token;
        let should_drain = prev_mb.trim().is_empty() || prev_mb.trim() == token.trim();
        self.credentials
            .update(move |credentials| credentials.musicbrainz_token = token)
            .await
            .map_err(database_error)?;
        if should_drain {
            crate::scrobbler::trigger_drain();
        }
        self.info(id).await
    }
}

/// The person's own browser profiles, keyed by their directory.
pub fn browser_profiles() -> Vec<api::BrowserProfile> {
    server::cookies::browser_profiles()
        .into_iter()
        .map(|profile| api::BrowserProfile {
            id: profile.dir.to_string_lossy().into_owned(),
            browser: profile.browser.label().to_string(),
            name: profile.name,
        })
        .collect()
}

/// The ListenBrainz user token of the session in a signed-in browser profile.
async fn listenbrainz_token_from(
    profile: &server::cookies::BrowserProfile,
) -> Result<String, ApiError> {
    let scratch = server::cookies::scratch_dir();
    let cookies = server::cookies::profiles::read_cookies(profile, &scratch, "listenbrainz.org")
        .await
        .map_err(|error| {
            let reason = match error {
                server::cookies::ProfileError::BrowserOpen => ErrorReason::BrowserOpen,
                server::cookies::ProfileError::Unreadable(_) => {
                    ErrorReason::BrowserCookiesUnreadable
                }
            };
            ApiError::internal(format!(
                "could not read the cookies of {} ({}): {error}",
                profile.name,
                profile.browser.label()
            ))
            .because(reason)
        })?;
    let header = scrobble::listenbrainz::session_header(
        cookies.iter().map(|c| (c.name.as_str(), c.value.as_str())),
    )
    .ok_or_else(|| {
        ApiError::invalid_input(format!(
            "{} ({}) is not signed in to listenbrainz.org. Sign in there, or paste your token instead.",
            profile.name,
            profile.browser.label()
        ))
        .because(ErrorReason::BrowserProfileSignedOut)
    })?;
    scrobble::listenbrainz::token_from_session(&header)
        .await
        .ok_or_else(|| {
            ApiError::invalid_input(
                "listenbrainz.org did not show a token for that profile. Paste it from listenbrainz.org/settings instead.",
            )
            .because(ErrorReason::BrowserProfileNoToken)
        })
}

/// What a presence write reports as changed, so the session republishes the config.
const PRESENCE_KEYS: [config::SettingKey; 12] = [
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresence),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceSource),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceUploadCover),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceOwnCoverOnly),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceListenButton),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceNameTemplate),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceSmallBadge),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceShowAlbum),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceHideDetails),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceHideRemote),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceProviderLinks),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceCoverServer),
];

/// Open the approval page, then poll for the session key. Keeps polling only
/// while Libre.fm reports code 14 ("token not yet authorized"); fails fast on
/// network, offline, or permanent API errors.
#[cfg(not(target_os = "android"))]
async fn web_sign_in(api_key: &str, api_secret: &str) -> Result<String, ApiError> {
    let token = scrobble::librefm::get_auth_token(api_key)
        .await
        .map_err(|error| {
            ApiError::internal(format!("could not start the sign-in: {error}"))
                .because(ErrorReason::SignInNotStarted)
        })?;
    let url = scrobble::librefm::auth_url(api_key, &token);
    tokio::task::spawn_blocking(move || server::open_url::open_url(&url))
        .await
        .map_err(|error| {
            ApiError::internal(format!("could not open a browser: {error}"))
                .because(ErrorReason::BrowserNotOpened)
        })?
        .map_err(|error| {
            ApiError::internal(format!("could not open a browser: {error}"))
                .because(ErrorReason::BrowserNotOpened)
        })?;
    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        match scrobble::librefm::get_session_key(api_key, api_secret, &token).await {
            Ok(session) => return Ok(session),
            Err(error) if error.is_token_not_authorized() => continue,
            Err(error) => {
                let reason = match error {
                    scrobble::librefm::LibreFmError::Api { .. } => ErrorReason::CredentialRejected,
                    _ => ErrorReason::IntegrationUnreachable,
                };
                return Err(ApiError::internal(format!(
                    "could not complete the Libre.fm sign-in: {error}"
                ))
                .because(reason));
            }
        }
    }
    Err(ApiError::internal("the sign-in was not approved in time")
        .because(ErrorReason::SignInTimedOut))
}

#[cfg(target_os = "android")]
async fn web_sign_in(_api_key: &str, _api_secret: &str) -> Result<String, ApiError> {
    Err(
        ApiError::unsupported("web sign-in runs in the app on Android")
            .because(ErrorReason::ConnectNotOffered),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn player_state(
        phase: Phase,
        intent: Intent,
        uid: Option<&str>,
        title: &str,
        artist: &str,
        pos_ms: u64,
        duration_ms: Option<u64>,
    ) -> PlayerState {
        PlayerState {
            phase,
            intent,
            track: uid.map(|u| api::TrackInfo {
                uid: u.into(),
                key: u.into(),
                title: title.into(),
                artist: artist.into(),
                album: "Album".into(),
                duration_ms,
                ..Default::default()
            }),
            position: uid.map(|_| api::PositionAnchor {
                ms: pos_ms,
                at_ms: 0,
                playing: phase == Phase::Playing,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn interpolated_ms_clamps_to_duration_and_saturates() {
        let playing = player_state(
            Phase::Playing,
            Intent::Committed { token: 1 },
            Some("jellyfin:1"),
            "Song",
            "Artist",
            50_000,
            Some(60_000),
        );
        assert_eq!(
            interpolated_ms_for(&playing, Duration::from_secs(5)),
            55_000
        );
        assert_eq!(
            interpolated_ms_for(&playing, Duration::from_secs(30)),
            60_000,
            "playing position must clamp to track duration"
        );

        let paused = player_state(
            Phase::Paused,
            Intent::Committed { token: 1 },
            Some("jellyfin:1"),
            "Song",
            "Artist",
            12_000,
            Some(60_000),
        );
        assert_eq!(
            interpolated_ms_for(&paused, Duration::from_secs(100)),
            12_000,
            "paused position does not advance"
        );

        let live = player_state(
            Phase::Playing,
            Intent::Committed { token: 1 },
            Some("radio:1"),
            "Live",
            "Station",
            10_000,
            Some(u64::MAX),
        );
        assert_eq!(interpolated_ms_for(&live, Duration::from_secs(5)), 15_000);

        assert_eq!(ms_to_ticks(u64::MAX), u64::MAX);
        assert_eq!(ms_to_ticks(1_000), 10_000_000);
    }

    #[test]
    fn jellyfin_tracker_orders_stop_before_start_and_stops_ticks_while_paused() {
        let mut tracker = JellyfinTracker::new();
        let t0 = Instant::now();
        let target_a = Some(("http://jellyfin-a.test", Some("user-1")));
        let target_b = Some(("http://jellyfin-b.test", Some("user-2")));

        // Start Track A
        let s1 = player_state(
            Phase::Playing,
            Intent::Committed { token: 1 },
            Some("jellyfin:track-a"),
            "A",
            "Artist",
            1_000,
            Some(120_000),
        );
        assert_eq!(
            tracker.on_state(Box::new(s1), t0, true, target_a),
            vec![JellyfinAction::Start {
                item_id: "track-a".into(),
                position_ms: 1_000,
                is_paused: false,
            }]
        );
        assert!(tracker.is_playing());

        // First 5s tick while playing emits Progress + Ping (keepalive counter = 0)
        assert_eq!(
            tracker.on_tick(true, t0 + Duration::from_secs(5)),
            vec![
                JellyfinAction::Progress {
                    item_id: "track-a".into(),
                    position_ms: 6_000,
                    is_paused: false,
                },
                JellyfinAction::Ping,
            ]
        );
        // Next 5s tick emits Progress only
        assert_eq!(
            tracker.on_tick(true, t0 + Duration::from_secs(10)),
            vec![JellyfinAction::Progress {
                item_id: "track-a".into(),
                position_ms: 11_000,
                is_paused: false,
            }]
        );

        // Pause -> sends Progress(is_paused: true) and suppresses further 5s ticks
        let s2 = player_state(
            Phase::Paused,
            Intent::Committed { token: 1 },
            Some("jellyfin:track-a"),
            "A",
            "Artist",
            15_000,
            Some(120_000),
        );
        assert_eq!(
            tracker.on_state(Box::new(s2), t0 + Duration::from_secs(14), true, target_a),
            vec![JellyfinAction::Progress {
                item_id: "track-a".into(),
                position_ms: 15_000,
                is_paused: true,
            }]
        );
        assert!(!tracker.is_playing());
        assert!(
            tracker
                .on_tick(true, t0 + Duration::from_secs(19))
                .is_empty()
        );

        // Track A -> Track B: Stop(A) strictly precedes Start(B)
        let s3 = player_state(
            Phase::Playing,
            Intent::Committed { token: 2 },
            Some("jellyfin:track-b"),
            "B",
            "Artist",
            0,
            Some(180_000),
        );
        assert_eq!(
            tracker.on_state(Box::new(s3), t0 + Duration::from_secs(20), true, target_a),
            vec![
                JellyfinAction::Stop {
                    item_id: "track-a".into(),
                    position_ticks: ms_to_ticks(15_000),
                },
                JellyfinAction::Start {
                    item_id: "track-b".into(),
                    position_ms: 0,
                    is_paused: false,
                },
            ]
        );

        // Replacing Jellyfin server/user while same item is playing emits Stop (old) + Start (new)
        let s3_handoff = player_state(
            Phase::Playing,
            Intent::Committed { token: 2 },
            Some("jellyfin:track-b"),
            "B",
            "Artist",
            3_000,
            Some(180_000),
        );
        assert_eq!(
            tracker.on_state(
                Box::new(s3_handoff),
                t0 + Duration::from_secs(23),
                true,
                target_b
            ),
            vec![
                JellyfinAction::Stop {
                    item_id: "track-b".into(),
                    position_ticks: ms_to_ticks(3_000),
                },
                JellyfinAction::Start {
                    item_id: "track-b".into(),
                    position_ms: 3_000,
                    is_paused: false,
                },
            ]
        );

        // Source switches away from Jellyfin -> emits Stop(B)
        let s4 = player_state(
            Phase::Playing,
            Intent::Committed { token: 2 },
            Some("jellyfin:track-b"),
            "B",
            "Artist",
            5_000,
            Some(180_000),
        );
        let actions = tracker.on_state(Box::new(s4), t0 + Duration::from_secs(25), false, None);
        assert!(matches!(
            actions.as_slice(),
            [JellyfinAction::Stop { item_id, .. }] if item_id == "track-b"
        ));

        // Token cleared while Jellyfin remains the configured service -> emits Stop and halts ticks
        let s5 = player_state(
            Phase::Playing,
            Intent::Committed { token: 3 },
            Some("jellyfin:track-c"),
            "C",
            "Artist",
            1_000,
            Some(180_000),
        );
        assert_eq!(
            tracker.on_state(Box::new(s5), t0 + Duration::from_secs(30), true, target_a),
            vec![JellyfinAction::Start {
                item_id: "track-c".into(),
                position_ms: 1_000,
                is_paused: false,
            }]
        );
        let s6 = player_state(
            Phase::Playing,
            Intent::Committed { token: 3 },
            Some("jellyfin:track-c"),
            "C",
            "Artist",
            4_000,
            Some(180_000),
        );
        let cleared = tracker.on_state(Box::new(s6), t0 + Duration::from_secs(33), true, None);
        assert!(matches!(
            cleared.as_slice(),
            [JellyfinAction::Stop { item_id, .. }] if item_id == "track-c"
        ));
        assert!(!tracker.is_playing());
        assert!(
            tracker
                .on_tick(true, t0 + Duration::from_secs(38))
                .is_empty()
        );
    }

    #[test]
    fn jellyfin_op_queue_coalesces_progress_and_preserves_stop_before_start() {
        let client = Arc::new(server::jellyfin::JellyfinClient::new(
            "http://jellyfin.test",
            Some("tok"),
            "dev-1",
            Some("user-1"),
        ));
        let report = |id: &str, ticks: u64| server::jellyfin::PlaybackStateReport {
            item_id: id.into(),
            position_ticks: ticks,
            is_paused: false,
            volume_level: None,
            is_muted: None,
            repeat_mode: None,
            playlist_item_id: None,
            now_playing_queue: Vec::new(),
        };

        let queue = JellyfinOpQueue::new();
        queue.push(JellyfinOp::Progress {
            client: client.clone(),
            payload: report("track-a", 10),
        });
        queue.push(JellyfinOp::Progress {
            client: client.clone(),
            payload: report("track-a", 20),
        });
        queue.push(JellyfinOp::Ping {
            client: client.clone(),
        });
        queue.push(JellyfinOp::Ping {
            client: client.clone(),
        });

        // Coalesced to latest progress (20) and one ping.
        match queue.try_pop().expect("latest progress") {
            JellyfinOp::Progress { payload, .. } => assert_eq!(payload.position_ticks, 20),
            _ => panic!("expected coalesced progress"),
        }
        assert!(matches!(queue.try_pop(), Some(JellyfinOp::Ping { .. })));
        assert!(queue.try_pop().is_none());

        // Pending obsolete progress/ping are dropped when Stop arrives, and
        // Stop strictly precedes Start.
        queue.push(JellyfinOp::Progress {
            client: client.clone(),
            payload: report("track-a", 30),
        });
        queue.push(JellyfinOp::Ping {
            client: client.clone(),
        });
        queue.push(JellyfinOp::Stop {
            client: client.clone(),
            item_id: "track-a".into(),
            position_ticks: 40,
        });
        queue.push(JellyfinOp::Start {
            client: client.clone(),
            payload: report("track-b", 0),
        });
        queue.push(JellyfinOp::Progress {
            client,
            payload: report("track-b", 50),
        });

        assert!(matches!(
            queue.try_pop(),
            Some(JellyfinOp::Stop { ref item_id, position_ticks: 40, .. }) if item_id == "track-a"
        ));
        assert!(matches!(
            queue.try_pop(),
            Some(JellyfinOp::Start { ref payload, .. }) if payload.item_id == "track-b"
        ));
        assert!(matches!(
            queue.try_pop(),
            Some(JellyfinOp::Progress { ref payload, .. }) if payload.item_id == "track-b" && payload.position_ticks == 50
        ));
        assert!(queue.try_pop().is_none());

        // Rapid track skipping while an earlier Start(A) was already dispatched:
        // intermediate un-dispatched Start+Stop pairs cancel out so Stop(A) is
        // NEVER evicted even after > MAX_JELLYFIN_TRANSITIONS skips.
        let client = Arc::new(server::jellyfin::JellyfinClient::new(
            "http://jellyfin.test",
            Some("tok"),
            "dev-1",
            Some("user-1"),
        ));
        queue.push(JellyfinOp::Stop {
            client: client.clone(),
            item_id: "track-a".into(),
            position_ticks: 99,
        });
        for i in 0..25 {
            let id = format!("skip-{i}");
            queue.push(JellyfinOp::Start {
                client: client.clone(),
                payload: report(&id, 0),
            });
            queue.push(JellyfinOp::Stop {
                client: client.clone(),
                item_id: id,
                position_ticks: 1,
            });
        }
        queue.push(JellyfinOp::Start {
            client,
            payload: report("final-track", 0),
        });
        assert!(matches!(
            queue.try_pop(),
            Some(JellyfinOp::Stop { ref item_id, position_ticks: 99, .. }) if item_id == "track-a"
        ));
        assert!(matches!(
            queue.try_pop(),
            Some(JellyfinOp::Start { ref payload, .. }) if payload.item_id == "final-track"
        ));
        assert!(queue.try_pop().is_none());
    }

    #[test]
    fn youtube_live_id_survives_buffering_and_respects_pause_watch_history() {
        let playing = player_state(
            Phase::Playing,
            Intent::Committed { token: 1 },
            Some("ytmusic:vid123"),
            "Song",
            "Artist",
            5_000,
            Some(180_000),
        );
        assert_eq!(
            youtube_live_id(&playing, true, false).as_deref(),
            Some("vid123")
        );
        assert_eq!(youtube_live_id(&playing, true, true), None);

        // Mid-track buffering/reloading: Phase::Idle + Intent::Loading stays live
        let buffering = player_state(
            Phase::Idle,
            Intent::Loading {
                token: 1,
                from_token: None,
            },
            Some("ytmusic:vid123"),
            "Song",
            "Artist",
            5_000,
            Some(180_000),
        );
        assert_eq!(
            youtube_live_id(&buffering, true, false).as_deref(),
            Some("vid123")
        );

        // True stop clears live_id
        let stopped = player_state(
            Phase::Idle,
            Intent::Stopped,
            Some("ytmusic:vid123"),
            "Song",
            "Artist",
            5_000,
            Some(180_000),
        );
        assert_eq!(youtube_live_id(&stopped, true, false), None);
    }

    #[derive(Debug, PartialEq, Eq)]
    enum PresenceCall {
        Activity {
            details: String,
            state: String,
            name: Option<String>,
            timestamps: Option<(i64, Option<i64>)>,
            card: String,
        },
        Clear,
    }

    #[derive(Default)]
    struct RecordingPresence {
        calls: Mutex<Vec<PresenceCall>>,
    }

    impl RecordingPresence {
        fn take(&self) -> Vec<PresenceCall> {
            std::mem::take(&mut *self.calls.lock().unwrap())
        }
    }

    impl PresenceSink for RecordingPresence {
        fn set_activity(&self, update: discord_presence::ActivityUpdate<'_>) {
            let card = format!("{update:?}");
            self.calls.lock().unwrap().push(PresenceCall::Activity {
                details: update.details.to_string(),
                state: update.state.to_string(),
                name: update.name.map(str::to_string),
                timestamps: update.timestamps,
                card,
            });
        }

        fn clear_activity(&self) {
            self.calls.lock().unwrap().push(PresenceCall::Clear);
        }
    }

    async fn test_discord_state() -> (tempfile::TempDir, DiscordState) {
        let dir = tempfile::tempdir().unwrap();
        let db = db::init(&dir.path().join("discord-proj.db")).await.unwrap();
        let (_src_tx, src_rx) = watch::channel(Arc::new(server::sources::Sources::default()));
        (dir, DiscordState::new(db, src_rx, None))
    }

    fn test_options(paused: bool) -> PresenceOptions {
        PresenceOptions {
            enabled: true,
            paused,
            source: true,
            upload_cover: false,
            own_cover_only: false,
            listen_button: false,
            name_template: config::DiscordNameTemplate::Kopuz,
            small_badge: config::DiscordSmallBadge::Off,
            show_album: true,
            hide_details: false,
            hide_remote: false,
            provider_links: true,
            cover_server: String::new(),
        }
    }

    #[tokio::test]
    async fn discord_project_handles_stop_pause_toggle_buffering_seek_and_same_title() {
        let (_dir, mut discord) = test_discord_state().await;
        let (cover_tx, _cover_rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = RecordingPresence::default();
        let mut opts = test_options(false);
        let t0 = Instant::now();

        let paused_start = player_state(
            Phase::Paused,
            Intent::Committed { token: 1 },
            Some("local:1"),
            "Intro",
            "Artist A",
            0,
            Some(180_000),
        );
        project_at(
            &sink,
            &opts,
            None,
            &paused_start,
            t0,
            1000,
            &mut discord,
            None,
            &cover_tx,
        );
        assert!(sink.take().is_empty());

        opts.paused = true;
        project_at(
            &sink,
            &opts,
            None,
            &paused_start,
            t0,
            1000,
            &mut discord,
            None,
            &cover_tx,
        );
        let calls = sink.take();
        assert_eq!(calls.len(), 1);
        assert!(matches!(
            &calls[0],
            PresenceCall::Activity {
                details,
                state,
                name,
                timestamps: None,
                ..
            } if details == "Intro" && state == "Artist A • Paused" && name.as_deref() == Some("Kopuz - on Local")
        ));

        opts.paused = false;
        project_at(
            &sink,
            &opts,
            None,
            &paused_start,
            t0,
            1000,
            &mut discord,
            None,
            &cover_tx,
        );
        assert_eq!(sink.take(), vec![PresenceCall::Clear]);

        let playing_a = player_state(
            Phase::Playing,
            Intent::Committed { token: 1 },
            Some("local:1"),
            "Intro",
            "Artist A",
            5_000,
            Some(180_000),
        );
        project_at(
            &sink,
            &opts,
            None,
            &playing_a,
            t0,
            1000,
            &mut discord,
            None,
            &cover_tx,
        );
        let calls = sink.take();
        assert_eq!(calls.len(), 1);
        assert!(matches!(
            &calls[0],
            PresenceCall::Activity {
                details,
                state,
                timestamps: Some((995, Some(1175))),
                ..
            } if details == "Intro" && state == "Artist A"
        ));

        let buffering = player_state(
            Phase::Idle,
            Intent::Loading {
                token: 1,
                from_token: None,
            },
            Some("local:1"),
            "Intro",
            "Artist A",
            5_000,
            Some(180_000),
        );
        project_at(
            &sink,
            &opts,
            None,
            &buffering,
            t0,
            1000,
            &mut discord,
            None,
            &cover_tx,
        );
        assert!(sink.take().is_empty());

        let seeked = player_state(
            Phase::Playing,
            Intent::Committed { token: 1 },
            Some("local:1"),
            "Intro",
            "Artist A",
            45_000,
            Some(180_000),
        );
        project_at(
            &sink,
            &opts,
            None,
            &seeked,
            t0,
            1000,
            &mut discord,
            None,
            &cover_tx,
        );
        let calls = sink.take();
        assert_eq!(calls.len(), 1);
        assert!(matches!(
            &calls[0],
            PresenceCall::Activity {
                timestamps: Some((955, Some(1135))),
                ..
            }
        ));

        let playing_b = player_state(
            Phase::Playing,
            Intent::Committed { token: 2 },
            Some("local:2"),
            "Intro",
            "Artist B",
            0,
            Some(180_000),
        );
        project_at(
            &sink,
            &opts,
            None,
            &playing_b,
            t0,
            1000,
            &mut discord,
            None,
            &cover_tx,
        );
        let calls = sink.take();
        assert_eq!(calls.len(), 1);
        assert!(matches!(
            &calls[0],
            PresenceCall::Activity {
                details,
                state,
                name,
                ..
            } if details == "Intro" && state == "Artist B" && name.as_deref() == Some("Kopuz - on Local")
        ));

        opts.source = false;
        project_at(
            &sink,
            &opts,
            None,
            &playing_b,
            t0,
            1000,
            &mut discord,
            None,
            &cover_tx,
        );
        let calls = sink.take();
        assert_eq!(calls.len(), 1);
        assert!(matches!(
            &calls[0],
            PresenceCall::Activity { name: None, .. }
        ));

        let stopped = player_state(Phase::Idle, Intent::Stopped, None, "", "", 0, None);
        project_at(
            &sink,
            &opts,
            None,
            &stopped,
            t0,
            1000,
            &mut discord,
            None,
            &cover_tx,
        );
        assert_eq!(sink.take(), vec![PresenceCall::Clear]);
    }

    #[tokio::test]
    async fn discord_position_event_updates_repeat_one_loop_and_gapless_switch() {
        let (_dir, mut discord) = test_discord_state().await;
        let (cover_tx, _cover_rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = RecordingPresence::default();
        let opts = test_options(true);
        let t0 = Instant::now();

        let mut state = player_state(
            Phase::Playing,
            Intent::Committed { token: 1 },
            Some("local:1"),
            "Loop Song",
            "Artist A",
            0,
            Some(120_000),
        );
        project_at(
            &sink,
            &opts,
            None,
            &state,
            t0,
            1000,
            &mut discord,
            None,
            &cover_tx,
        );
        assert!(matches!(
            sink.take().as_slice(),
            [PresenceCall::Activity {
                timestamps: Some((1000, Some(1120))),
                ..
            }]
        ));

        assert!(!apply_position_anchor(
            &mut state,
            999,
            api::PositionAnchor {
                ms: 0,
                at_ms: 119_000,
                playing: true,
            },
        ));
        assert!(apply_position_anchor(
            &mut state,
            1,
            api::PositionAnchor {
                ms: 0,
                at_ms: 119_000,
                playing: true,
            },
        ));
        project_at(
            &sink,
            &opts,
            None,
            &state,
            t0,
            1119,
            &mut discord,
            None,
            &cover_tx,
        );
        assert!(matches!(
            sink.take().as_slice(),
            [PresenceCall::Activity {
                timestamps: Some((1119, Some(1239))),
                ..
            }]
        ));

        let mut next = player_state(
            Phase::Playing,
            Intent::Committed { token: 2 },
            Some("local:2"),
            "Next Song",
            "Artist B",
            118_000,
            Some(200_000),
        );
        next.position = Some(api::PositionAnchor {
            ms: 118_000,
            at_ms: 119_000,
            playing: true,
        });
        project_at(
            &sink,
            &opts,
            None,
            &next,
            t0,
            1237,
            &mut discord,
            None,
            &cover_tx,
        );
        assert!(matches!(
            sink.take().as_slice(),
            [PresenceCall::Activity {
                details,
                timestamps: Some((1237, Some(1437))),
                ..
            }] if details == "Next Song"
        ));

        assert!(apply_position_anchor(
            &mut next,
            2,
            api::PositionAnchor {
                ms: 0,
                at_ms: 237_000,
                playing: true,
            },
        ));
        project_at(
            &sink,
            &opts,
            None,
            &next,
            t0,
            1237,
            &mut discord,
            None,
            &cover_tx,
        );
        assert!(sink.take().is_empty());
    }

    #[test]
    fn provider_links_open_the_song_on_its_service() {
        assert_eq!(
            provider_link("spotify:abc123", Some(config::MusicService::Spotify)),
            Some((
                "Open on Spotify".to_string(),
                "https://open.spotify.com/track/abc123".to_string()
            ))
        );
        assert_eq!(
            provider_link("ytmusic:dQw4w9WgXcQ", Some(config::MusicService::YtMusic)),
            Some((
                "Open on YouTube Music".to_string(),
                "https://music.youtube.com/watch?v=dQw4w9WgXcQ".to_string()
            ))
        );
        assert_eq!(
            provider_link("subsonic:42", Some(config::MusicService::Subsonic)),
            None
        );
    }

    #[test]
    fn paused_line_keeps_paused_suffix_within_discord_limit() {
        let long_artist = "A".repeat(discord_presence::MAX_TEXT_CHARS + 20);
        let line = paused_line(&long_artist);
        assert!(line.ends_with(" • Paused"));
        assert!(line.chars().count() <= discord_presence::MAX_TEXT_CHARS);
        assert_eq!(paused_line("  "), "Kopuz • Paused");
    }

    #[tokio::test]
    async fn a_failed_second_lookup_keeps_the_cover_already_found() {
        let (_dir, mut discord) = test_discord_state().await;
        let url = "https://covers.example.org/time.jpg";
        for cover in [Some(url.to_string()), None] {
            discord.take_found(Found::Cover {
                cover,
                artist_photo: None,
            });
            assert_eq!(discord.cover.as_deref(), Some(url));
        }
    }

    #[tokio::test]
    async fn hiding_remote_playback_keeps_spotify_on_this_computer() {
        let sink = RecordingPresence::default();
        let mut state = player_state(
            Phase::Playing,
            Intent::Committed { token: 1 },
            Some("spotify:t1"),
            "Track 1",
            "Pink Floyd",
            0,
            Some(600_000),
        );
        for (device, shown) in [(None, true), (Some("Kitchen".to_string()), false)] {
            let (_dir, mut discord) = test_discord_state().await;
            state.external = Some(api::ExternalPlayback {
                kind: "spotify".into(),
                device,
            });
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            project_at(
                &sink,
                &PresenceOptions {
                    hide_remote: true,
                    ..test_options(true)
                },
                None,
                &state,
                Instant::now(),
                1000,
                &mut discord,
                None,
                &tx,
            );
            assert_eq!(!sink.take().is_empty(), shown);
        }
    }

    #[tokio::test]
    async fn hiding_song_details_keeps_the_song_off_the_whole_card() {
        let (_dir, mut discord) = test_discord_state().await;
        let sink = RecordingPresence::default();
        let mut state = player_state(
            Phase::Playing,
            Intent::Committed { token: 1 },
            Some("ytmusic:dQw4w9WgXcQ"),
            "Track 1",
            "Pink Floyd",
            0,
            Some(600_000),
        );
        state.track.as_mut().expect("a track").album = "Dark Side".into();
        let mut send = |discord: &mut DiscordState, phase, hide_details| {
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            state.phase = phase;
            project_at(
                &sink,
                &PresenceOptions {
                    hide_details,
                    listen_button: true,
                    small_badge: config::DiscordSmallBadge::ArtistPhoto,
                    name_template: config::DiscordNameTemplate::ArtistTitle,
                    ..test_options(true)
                },
                Some(config::MusicService::YtMusic),
                &state,
                Instant::now(),
                1000,
                discord,
                None,
                &tx,
            );
            match sink.take().pop() {
                Some(PresenceCall::Activity { card, .. }) => card,
                _ => String::new(),
            }
        };
        send(&mut discord, Phase::Playing, true);
        discord.cover = Some("https://covers.example.org/1.jpg".into());
        discord.artist_photo = Some("https://photos.example.org/1.jpg".into());
        discord.listen = Some((config::MusicService::YtMusic, vec!["9bZkp7q19f0".into()]));

        for (phase, hidden) in [
            (Phase::Paused, true),
            (Phase::Playing, true),
            (Phase::Paused, false),
            (Phase::Playing, false),
        ] {
            let card = send(&mut discord, phase, hidden);
            assert!(!card.is_empty(), "a card was sent");
            for told in [
                "Track 1",
                "Pink Floyd",
                "Dark Side",
                "covers.example.org",
                "photos.example.org",
                "dQw4w9WgXcQ",
                "9bZkp7q19f0",
            ] {
                assert_eq!(card.contains(told), !hidden, "{told}: {card}");
            }
            assert_eq!(discord.cover_lookup_attempted, !hidden);
        }
    }

    #[tokio::test]
    async fn playback_speed_scales_the_cards_clock() {
        let (_dir, mut discord) = test_discord_state().await;
        let sink = RecordingPresence::default();
        let mut state = player_state(
            Phase::Playing,
            Intent::Committed { token: 1 },
            Some("local:1"),
            "Track 1",
            "Pink Floyd",
            60_000,
            Some(240_000),
        );
        state.speed = 2.0;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        project_at(
            &sink,
            &test_options(true),
            None,
            &state,
            Instant::now(),
            1000,
            &mut discord,
            None,
            &tx,
        );
        assert!(matches!(
            sink.take().as_slice(),
            [PresenceCall::Activity {
                timestamps: Some((970, Some(1090))),
                ..
            }]
        ));
    }

    #[test]
    fn private_and_local_covers_are_eligible_for_discord_upload() {
        use reader::CoverRef;
        assert!(needs_upload(&CoverRef::SubsonicItem {
            item_id: "al-1".into()
        }));
        assert!(needs_upload(&CoverRef::JellyfinItem {
            item_id: "abc".into(),
            tag: None
        }));
        assert!(needs_upload(&CoverRef::PlexThumb {
            path: "/library/metadata/1/thumb/2".into()
        }));
        assert!(needs_upload(&CoverRef::Local("/music/a.jpg".into())));
        assert!(!needs_upload(&CoverRef::EmbeddedUrl(
            "https://i.scdn.co/image/abc".into()
        )));
        assert!(!needs_upload(&CoverRef::None));
    }

    fn youtube(token: &str, anonymous: bool) -> server::sources::Sources {
        let mut sources = server::sources::Sources {
            active: config::Source::Server("yt".into()),
            ..Default::default()
        };
        sources.server = Some(config::MusicServer {
            service: config::MusicService::YtMusic,
            access_token: Some(token.into()),
            yt_anonymous: anonymous,
            ..config::MusicServer::new("YouTube Music".into(), String::new())
        });
        sources
    }

    #[test]
    fn only_a_signed_in_youtube_source_reports_plays() {
        assert!(youtube_signed_in(&youtube("SAPISID=abc", false)));
        assert!(!youtube_signed_in(&youtube("", true)));
        assert!(!youtube_signed_in(&youtube("", false)));
        let mut local = youtube("SAPISID=abc", false);
        local.active = config::Source::LocalLibrary("local".into());
        assert!(!youtube_signed_in(&local));
    }

    fn answer(key: &str, value: &str) -> FieldValue {
        FieldValue {
            key: key.to_string(),
            value: value.to_string(),
        }
    }

    #[test]
    fn a_disabled_presence_opens_no_connection() {
        let mut slot = None;
        assert!(hold_connection(&mut slot, false));
        assert!(
            slot.is_none(),
            "nothing dials Discord while presence is off"
        );
    }

    #[tokio::test]
    async fn a_pause_toggle_reaches_the_presence_task_and_the_database() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("presence.db")).await.expect("db");
        let config = Arc::new(crate::config_service::ConfigService::new(
            database.clone(),
            dir.path().join("settings.toml"),
            config::Settings::default(),
        ));
        let credentials = CredentialStore::load(&database).await.expect("credentials");
        let pause = PresencePause::load(&database).await.expect("pause");
        assert!(pause.get(), "presence stays up while paused by default");
        let mut presence_task = pause.watch();
        let service = IntegrationService::new(config.clone(), credentials, pause.clone());

        let info = service
            .set_settings(DISCORD, vec![answer(PAUSED, "false")])
            .await
            .expect("toggle");

        presence_task
            .changed()
            .await
            .expect("the presence task hears it");
        assert!(!*presence_task.borrow());
        let field = info
            .fields
            .iter()
            .find(|field| field.key == PAUSED)
            .expect("paused field");
        assert_eq!(field.value.as_deref(), Some("false"));
        assert_eq!(field.config_key, None);
        assert_eq!(
            database.discord_presence_paused().await.expect("stored"),
            Some(false)
        );
        let reloaded = PresencePause::load(&database).await.expect("reload");
        assert!(!reloaded.get(), "the toggle survives a restart");
        assert_eq!(
            config.snapshot().await.integrations.discord_presence,
            Some(true),
            "the presence setting is left alone"
        );
    }

    #[tokio::test]
    async fn the_upload_cover_toggle_saves_on_its_own() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("upload.db")).await.expect("db");
        let config = Arc::new(crate::config_service::ConfigService::new(
            database.clone(),
            dir.path().join("settings.toml"),
            config::Settings::default(),
        ));
        let credentials = CredentialStore::load(&database).await.expect("credentials");
        let pause = PresencePause::load(&database).await.expect("pause");
        let service = IntegrationService::new(config.clone(), credentials, pause);

        let info = service
            .set_settings(DISCORD, vec![answer(UPLOAD_COVER, "true")])
            .await
            .expect("toggle");

        let field = info
            .fields
            .iter()
            .find(|field| field.key == UPLOAD_COVER)
            .expect("upload cover field");
        assert_eq!(field.value.as_deref(), Some("true"));
        assert_eq!(
            config
                .snapshot()
                .await
                .integrations
                .discord_presence_upload_cover,
            Some(true)
        );
    }

    #[tokio::test]
    async fn pasted_listenbrainz_token_rejects_invalid_header_characters() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("lb-tok.db")).await.expect("db");
        let config = Arc::new(crate::config_service::ConfigService::new(
            database.clone(),
            dir.path().join("settings.toml"),
            config::Settings::default(),
        ));
        let credentials = CredentialStore::load(&database).await.expect("credentials");
        let pause = PresencePause::load(&database).await.expect("pause");
        let service = IntegrationService::new(config, credentials.clone(), pause);

        let err = service
            .set_settings(LISTENBRAINZ, vec![answer(TOKEN, "bad\ntoken")])
            .await
            .expect_err("CR/LF in token must be rejected");
        assert_eq!(err.code, api::ErrorCode::InvalidInput);
        assert_eq!(err.reason, Some(ErrorReason::CredentialRejected));
        assert!(credentials.snapshot().musicbrainz_token.is_empty());

        service
            .set_settings(LISTENBRAINZ, vec![answer(TOKEN, "valid-token-123")])
            .await
            .expect("valid token accepted");
        assert_eq!(credentials.snapshot().musicbrainz_token, "valid-token-123");
    }

    #[tokio::test]
    async fn only_a_web_sign_in_integration_starts_a_web_sign_in() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("sign-in.db")).await.expect("db");
        let config = Arc::new(crate::config_service::ConfigService::new(
            database.clone(),
            dir.path().join("settings.toml"),
            config::Settings::default(),
        ));
        let credentials = CredentialStore::load(&database).await.expect("credentials");
        let pause = PresencePause::load(&database).await.expect("pause");
        let service = IntegrationService::new(config, credentials, pause);

        for id in [LISTENBRAINZ, DISCORD] {
            let refused = service
                .authenticate(id)
                .await
                .expect_err("no web sign-in to run");
            assert_eq!(refused.code, api::ErrorCode::Unsupported, "{id}");
            assert_eq!(refused.reason, Some(ErrorReason::ConnectNotOffered), "{id}");
        }
        let removed = service
            .authenticate("lastfm")
            .await
            .expect_err("Last.fm is no longer supported");
        assert_eq!(removed.code, api::ErrorCode::NotFound);
        let unknown = service
            .authenticate("nope")
            .await
            .expect_err("unknown integration");
        assert_eq!(unknown.code, api::ErrorCode::NotFound);
    }
}
