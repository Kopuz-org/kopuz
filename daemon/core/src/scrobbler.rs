//! Announce now-playing on track commit and scrobble after 240 seconds or half
//! the track's duration, provided the same session keeps playing. Transient
//! failures are queued and retried after a successful submission.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use api::{Intent, Phase, PlayerState, PositionAnchor};
use reader::Track;
use server::playback_ref::PlaybackItemRef;

use crate::credentials::CredentialStore;
use crate::session::SessionHandle;

const NOW_PLAYING_INTERVAL_SECS: u64 = 30;
const NOW_PLAYING_BOOT_POLL_SECS: u64 = 1;
const NOW_PLAYING_MAX_IDLE_SECS: u64 = 600;

static ACTIVE_SCROBBLERS: Mutex<Vec<Weak<Scrobbler>>> = Mutex::new(Vec::new());

/// Trigger a background queue drain on every live scrobbler (e.g. right after
/// signing into Libre.fm or ListenBrainz).
pub(crate) fn trigger_drain() {
    let live: Vec<Arc<Scrobbler>> = {
        let mut guard = ACTIVE_SCROBBLERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.retain(|w| w.strong_count() > 0);
        guard.iter().filter_map(Weak::upgrade).collect()
    };
    for scrobbler in live {
        if scrobbler.session().is_some() {
            tokio::spawn(async move {
                scrobbler.drain_queue().await;
            });
        }
    }
}

/// How long a track has to actually play before it counts as listened: four
/// minutes or half the track, whichever comes first. Scrobbles and the
/// library's own play counts both go by this, so the two agree. A track that
/// reports no duration has to play 30 seconds rather than counting at once.
pub(crate) fn listen_threshold(duration_secs: u64) -> Duration {
    if duration_secs == 0 {
        return Duration::from_secs(30);
    }
    Duration::from_secs(duration_secs.div_ceil(2).min(240))
}

/// Whether a track is eligible for external scrobbling and now-playing updates.
/// Tracks with unknown duration (`0`) are allowed and use the 30s threshold;
/// known tracks shorter than 30 seconds or missing artist/title are skipped.
pub(crate) fn scrobble_eligible(track: &Track) -> bool {
    (track.duration == 0 || track.duration >= 30)
        && !track.artist.trim().is_empty()
        && !track.title.trim().is_empty()
}

struct LiveTracker {
    heard_at: Option<u32>,
    last_anchor: Option<PositionAnchor>,
}

impl LiveTracker {
    fn seed(state: &PlayerState, token: u64, uid: &str) -> Self {
        let mut tracker = Self {
            heard_at: None,
            last_anchor: None,
        };
        let _ = tracker.is_live(state, token, uid, false);
        tracker
    }

    /// True while `token` is still the track being heard: either the active
    /// intent, actively crossfading out, or still playing at the same queue
    /// position during a deferred gapless preload (not a same-index replay).
    fn is_live(&mut self, state: &PlayerState, token: u64, uid: &str, superseded: bool) -> bool {
        let current = matches!(
            state.intent,
            Intent::Committed { token: current } | Intent::Loading { token: current, .. }
                if current == token
        );
        let same_track = state.track.as_ref().is_some_and(|track| track.uid == uid);
        if current || (self.heard_at.is_none() && same_track) {
            self.heard_at = state.queue.index;
        }
        if current {
            if let Some(pos) = state.position {
                self.last_anchor = Some(pos);
            }
            return true;
        }
        // Outgoing crossfade explicitly names the token that is still being heard.
        if state
            .fading
            .as_ref()
            .is_some_and(|fading| fading.from_token == token)
        {
            return true;
        }
        // A newer commit (without an active crossfade from us) means this token
        // was replaced, e.g. by restarting the same track at the same index.
        if superseded {
            return false;
        }
        if matches!(state.intent, Intent::Stopped) {
            return false;
        }
        // A non-deferred reload at the same index pauses/resets the anchor.
        if matches!(state.intent, Intent::Loading { .. })
            && state.position.is_some_and(|pos| !pos.playing)
        {
            return false;
        }
        if let (Some(prev), Some(curr)) = (self.last_anchor, state.position)
            && (curr.ms < prev.ms || (curr.ms == 0 && curr.at_ms > prev.at_ms))
        {
            return false;
        }
        self.heard_at.is_some() && state.queue.index == self.heard_at && same_track
    }
}

/// Accumulate playing time until `threshold`, or give up once the track is no
/// longer the one being heard. Paused stretches do not count.
///
/// A gapless preload or a crossfade publishes the next track's token while
/// this one is still playing, so the track also stays live during deferred
/// transitions, while a same-index replay exits cleanly.
pub(crate) async fn accumulate_playtime(
    state: impl Fn() -> PlayerState,
    threshold: Duration,
    token: u64,
    uid: &str,
) -> bool {
    accumulate_playtime_with(state, threshold, token, uid, || false).await
}

async fn accumulate_playtime_with(
    state: impl Fn() -> PlayerState,
    threshold: Duration,
    token: u64,
    uid: &str,
    superseded: impl Fn() -> bool,
) -> bool {
    let tick = Duration::from_secs(1);
    let mut played = Duration::ZERO;
    let mut tracker = LiveTracker::seed(&state(), token, uid);
    while played < threshold {
        tokio::time::sleep(tick).await;
        let snapshot = state();
        if !tracker.is_live(&snapshot, token, uid, superseded()) {
            return false;
        }
        if snapshot.phase == Phase::Playing {
            played += tick;
        }
    }
    true
}

pub struct Scrobbler {
    db: db::Db,
    credentials: CredentialStore,
    session: OnceLock<SessionHandle>,
    latest_token: AtomicU64,
    drain_lock: tokio::sync::Mutex<()>,
}

fn listen_additional_info(
    track: &Track,
    include_ids: bool,
) -> HashMap<&'static str, serde_json::Value> {
    let mut map = HashMap::new();
    map.insert("media_player", serde_json::Value::from("kopuz"));
    map.insert("submission_client", serde_json::Value::from("kopuz"));
    map.insert(
        "submission_client_version",
        serde_json::Value::from(env!("CARGO_PKG_VERSION")),
    );
    if track.duration > 0 {
        map.insert(
            "duration_ms",
            serde_json::Value::from(track.duration * 1000),
        );
    }
    if include_ids {
        if let Some(mbid) = &track.musicbrainz_release_id {
            map.insert("release_mbid", serde_json::Value::from(mbid.as_str()));
        }
        if let Some(mbid) = &track.musicbrainz_recording_id {
            map.insert("recording_mbid", serde_json::Value::from(mbid.as_str()));
        }
        if let Some(mbid) = &track.musicbrainz_track_id {
            map.insert("track_mbid", serde_json::Value::from(mbid.as_str()));
        }
    }
    map
}

impl Scrobbler {
    pub fn new(db: db::Db, credentials: CredentialStore) -> Arc<Self> {
        let scrobbler = Arc::new(Self {
            db,
            credentials,
            session: OnceLock::new(),
            latest_token: AtomicU64::new(0),
            drain_lock: tokio::sync::Mutex::new(()),
        });
        let mut guard = ACTIVE_SCROBBLERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.retain(|w| w.strong_count() > 0);
        guard.push(Arc::downgrade(&scrobbler));
        scrobbler
    }

    pub fn attach_session(&self, session: SessionHandle) {
        let _ = self.session.set(session);
    }

    fn session(&self) -> Option<&SessionHandle> {
        self.session.get()
    }

    fn is_superseded(&self, token: u64) -> bool {
        let latest = self.latest_token.load(Ordering::SeqCst);
        latest != 0 && latest != token
    }

    /// Called by the session on every committed track.
    pub fn track_committed(self: &Arc<Self>, track: Track, token: u64) {
        // Always record the latest committed token so any prior task for an
        // earlier play (e.g. same-index replay) stops accumulating immediately.
        self.latest_token.store(token, Ordering::SeqCst);

        let Some(session) = self.session().cloned() else {
            return;
        };
        let uid = track.id.uid();
        let item_ref = PlaybackItemRef::from_id(&track.id);
        if item_ref.is_radio() {
            return;
        }
        let is_server = item_ref.is_server();
        let external_eligible = scrobble_eligible(&track);
        if !is_server && !external_eligible {
            return;
        }
        let item_id = is_server.then(|| item_ref.primary_id().unwrap_or_default().to_string());
        let source = is_server.then(|| server::source::active(self.db.clone(), &session.sources()));
        let include_ids = !is_server;

        if external_eligible {
            self.spawn_playing_now_heartbeat(&session, &track, token, include_ids);
        }

        let scrobbler = self.clone();
        let span = tracing::info_span!(
            "scrobble.submit",
            track = item_id.as_deref().unwrap_or(uid.as_str())
        );
        tokio::spawn(tracing::Instrument::instrument(
            async move {
                scrobbler
                    .submit_flow(session, track, token, item_id, include_ids, source)
                    .await;
            },
            span,
        ));
    }

    async fn submit_flow(
        self: Arc<Self>,
        session: SessionHandle,
        track: Track,
        token: u64,
        item_id: Option<String>,
        include_ids: bool,
        source: Option<Box<dyn server::source::MediaSource>>,
    ) {
        let external_eligible = scrobble_eligible(&track);
        let threshold = listen_threshold(track.duration);
        let started_at = utils::unix_now();
        let offline = session.offline().offline_mode() || utils::http::offline();

        if !offline
            && let (Some(source), Some(id)) = (&source, item_id.as_deref())
            && let Err(error) = source.scrobble_now_playing(id).await
        {
            tracing::warn!(%error, "now-playing scrobble failed");
        }

        let initial_creds = self.credentials.snapshot();
        if external_eligible && !initial_creds.librefm_session_key.is_empty() && !offline {
            let playing_now = scrobble::librefm::make_playing_now(
                &track.artist,
                &track.title,
                Some(&track.album),
            );
            if let Err(error) = scrobble::librefm::submit_now_playing(
                scrobble::librefm::API_KEY,
                scrobble::librefm::API_SECRET,
                &initial_creds.librefm_session_key,
                &playing_now,
            )
            .await
            {
                tracing::warn!(%error, "Libre.fm now playing failed");
            }
        }

        let uid = track.id.uid();
        if !accumulate_playtime_with(
            || session.state(),
            threshold,
            token,
            &uid,
            || self.is_superseded(token),
        )
        .await
        {
            tracing::info!(
                "scrobble skipped: track changed before {}s: {} - {}",
                threshold.as_secs(),
                track.artist,
                track.title
            );
            return;
        }

        // Re-read credentials and offline state at submit time so mid-track
        // sign-ins, sign-outs, and offline toggles take effect immediately.
        let offline = session.offline().offline_mode() || utils::http::offline();
        let creds = self.credentials.snapshot();

        if !offline && let (Some(source), Some(id)) = (&source, item_id.as_deref()) {
            match source.scrobble(id).await {
                Ok(_) => tracing::info!("scrobbled: {} - {}", track.artist, track.title),
                Err(error) => tracing::warn!(%error, "scrobble failed"),
            }
        }

        if !external_eligible {
            return;
        }

        let mut scrobble_ok = false;
        // Bind submission to the account that started the play: signing out
        // stops submission, and switching to a different account mid-track does
        // not attribute the outgoing account's play to the new account.
        let librefm_same_account = !creds.librefm_session_key.is_empty()
            && creds.librefm_session_key == initial_creds.librefm_session_key;
        if librefm_same_account {
            if offline {
                scrobble::queue::enqueue(
                    &self.db,
                    scrobble::queue::ScrobbleService::LibreFm,
                    &track.artist,
                    &track.title,
                    Some(&track.album),
                    started_at,
                    None,
                )
                .await;
            } else {
                let submission = scrobble::librefm::make_scrobble_at(
                    &track.artist,
                    &track.title,
                    Some(&track.album),
                    started_at,
                );
                match scrobble::librefm::submit_scrobble(
                    scrobble::librefm::API_KEY,
                    scrobble::librefm::API_SECRET,
                    &creds.librefm_session_key,
                    &submission,
                )
                .await
                {
                    Ok(_) => {
                        scrobble_ok = true;
                        tracing::info!("Libre.fm scrobbled: {} - {}", track.artist, track.title);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "Libre.fm scrobble failed");
                        if error.is_transient() {
                            scrobble::queue::enqueue(
                                &self.db,
                                scrobble::queue::ScrobbleService::LibreFm,
                                &track.artist,
                                &track.title,
                                Some(&track.album),
                                started_at,
                                None,
                            )
                            .await;
                        }
                    }
                }
            }
        }

        let token_mb = creds.musicbrainz_token.trim();
        let initial_mb = initial_creds.musicbrainz_token.trim();
        if !token_mb.is_empty() && token_mb == initial_mb {
            let info = listen_additional_info(&track, include_ids);
            let queued_info: serde_json::Map<String, serde_json::Value> = info
                .iter()
                .map(|(key, value)| ((*key).to_string(), value.clone()))
                .collect();
            if offline {
                scrobble::queue::enqueue(
                    &self.db,
                    scrobble::queue::ScrobbleService::ListenBrainz,
                    &track.artist,
                    &track.title,
                    Some(&track.album),
                    started_at,
                    Some(queued_info),
                )
                .await;
            } else {
                let listen = scrobble::musicbrainz::make_listen(
                    &track.artist,
                    &track.title,
                    Some(&track.album),
                    Some(info),
                    started_at,
                );
                match scrobble::musicbrainz::submit_listens(token_mb, vec![listen], "single").await
                {
                    Ok(_) => {
                        scrobble_ok = true;
                        tracing::info!(
                            "ListenBrainz scrobbled: {} - {}",
                            track.artist,
                            track.title
                        );
                    }
                    Err(error) => {
                        tracing::warn!(%error, "ListenBrainz scrobble failed");
                        if scrobble::queue::is_transient(&error) {
                            scrobble::queue::enqueue(
                                &self.db,
                                scrobble::queue::ScrobbleService::ListenBrainz,
                                &track.artist,
                                &track.title,
                                Some(&track.album),
                                started_at,
                                Some(queued_info),
                            )
                            .await;
                        }
                    }
                }
            }
        }

        if scrobble_ok {
            self.drain_queue().await;
        }
    }

    fn spawn_playing_now_heartbeat(
        self: &Arc<Self>,
        session: &SessionHandle,
        track: &Track,
        token: u64,
        include_ids: bool,
    ) {
        if !scrobble_eligible(track) {
            return;
        }
        let initial_mb_token = self.credentials.snapshot().musicbrainz_token;
        if initial_mb_token.trim().is_empty() {
            return;
        }
        let scrobbler = self.clone();
        let session = session.clone();
        let track = track.clone();
        let uid = track.id.uid();
        let span = tracing::info_span!("scrobble.playing_now", track = uid.as_str());
        tokio::spawn(tracing::Instrument::instrument(
            async move {
                let mut announced = false;
                let mut idle_secs: u64 = 0;
                let mut tracker = LiveTracker::seed(&session.state(), token, &uid);
                loop {
                    let snapshot = session.state();
                    if !tracker.is_live(&snapshot, token, &uid, scrobbler.is_superseded(token)) {
                        return;
                    }
                    let mb_token = scrobbler.credentials.snapshot().musicbrainz_token;
                    if mb_token.trim().is_empty() || mb_token != initial_mb_token {
                        return;
                    }
                    let sleep_secs = if snapshot.phase == Phase::Playing {
                        idle_secs = 0;
                        if !session.offline().offline_mode() && !utils::http::offline() {
                            let now_info = listen_additional_info(&track, include_ids);
                            let playing_now = scrobble::musicbrainz::make_playing_now(
                                &track.artist,
                                &track.title,
                                Some(&track.album),
                                Some(now_info),
                            );
                            let sent = scrobble::musicbrainz::submit_listens(
                                &mb_token,
                                vec![playing_now],
                                "playing_now",
                            )
                            .await
                            .is_ok();
                            if sent && !announced {
                                announced = true;
                                tracing::info!(
                                    "ListenBrainz playing now: {} - {}",
                                    track.artist,
                                    track.title
                                );
                            }
                        }
                        NOW_PLAYING_INTERVAL_SECS
                    } else {
                        // Poll promptly while waiting for initial buffering to start playing.
                        let step = if announced {
                            NOW_PLAYING_INTERVAL_SECS
                        } else {
                            NOW_PLAYING_BOOT_POLL_SECS
                        };
                        idle_secs += step;
                        if idle_secs >= NOW_PLAYING_MAX_IDLE_SECS {
                            return;
                        }
                        step
                    };
                    tokio::time::sleep(Duration::from_secs(sleep_secs)).await;
                }
            },
            span,
        ));
    }

    /// Startup/reconnect drain: anything queued while offline gets resubmitted,
    /// serialized so concurrent callers cannot double-scrobble the same rows.
    pub async fn drain_queue(&self) {
        let _guard = self.drain_lock.lock().await;
        if self
            .session()
            .is_some_and(|session| session.offline().offline_mode())
            || utils::http::offline()
        {
            return;
        }
        let held = self.credentials.snapshot();
        let creds = scrobble::queue::Credentials {
            librefm_session_key: (!held.librefm_session_key.is_empty())
                .then(|| held.librefm_session_key.clone()),
            listenbrainz_token: (!held.musicbrainz_token.trim().is_empty())
                .then(|| held.musicbrainz_token.clone()),
        };
        scrobble::queue::drain(&self.db, &creds).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    fn make_track(title: &str, artist: &str, duration: u64) -> Track {
        Track {
            id: reader::TrackId::Local(std::path::PathBuf::from("/music/song.flac")),
            title: title.into(),
            artist: artist.into(),
            album: "Album".into(),
            album_id: "al-1".into(),
            duration,
            khz: 44,
            bitrate: 1000,
            bit_depth: 16,
            bpm: None,
            track_number: None,
            disc_number: None,
            cover: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            credits: Vec::new(),
            artists: Vec::new(),
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        }
    }

    fn state_with(
        token: u64,
        uid: &str,
        index: u32,
        queue_rev: u64,
        pos_ms: u64,
        pos_at_ms: u64,
    ) -> PlayerState {
        PlayerState {
            phase: Phase::Playing,
            intent: Intent::Committed { token },
            track: Some(api::TrackInfo {
                uid: uid.into(),
                ..Default::default()
            }),
            position: Some(PositionAnchor {
                ms: pos_ms,
                at_ms: pos_at_ms,
                playing: true,
            }),
            queue: api::QueueSummary {
                rev: queue_rev,
                index: Some(index),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn threshold_and_eligibility_agree_on_unknown_duration_tracks() {
        assert_eq!(listen_threshold(0), Duration::from_secs(30));
        assert_eq!(listen_threshold(60), Duration::from_secs(30));
        assert_eq!(listen_threshold(600), Duration::from_secs(240));

        assert!(scrobble_eligible(&make_track("Song", "Artist", 0)));
        assert!(scrobble_eligible(&make_track("Song", "Artist", 30)));
        assert!(!scrobble_eligible(&make_track("Song", "Artist", 29)));
        assert!(!scrobble_eligible(&make_track("   ", "Artist", 180)));
        assert!(!scrobble_eligible(&make_track("Song", "", 180)));
    }

    #[test]
    fn same_index_replay_terminates_old_tracker_while_gapless_and_crossfade_stay_live() {
        let initial = state_with(1, "track-a", 0, 1, 5_000, 10_000);
        let mut tracker = LiveTracker::seed(&initial, 1, "track-a");

        // Deferred gapless preload: next token committed, outgoing track still at same index & advancing.
        let gapless = state_with(2, "track-a", 0, 1, 6_000, 11_000);
        assert!(tracker.is_live(&gapless, 1, "track-a", false));

        // Crossfade: next token committed (superseded=true), but fading explicitly names token 1.
        let mut fading = state_with(2, "track-a", 0, 1, 7_000, 12_000);
        fading.fading = Some(api::FadingState {
            from_token: 1,
            track: api::TrackInfo {
                uid: "track-a".into(),
                ..Default::default()
            },
        });
        assert!(tracker.is_live(&fading, 1, "track-a", true));

        // Same-index replay: new token committed with superseded=true and no fading -> dead.
        let replay = state_with(2, "track-a", 0, 1, 0, 12_500);
        assert!(!tracker.is_live(&replay, 1, "track-a", true));

        // Same-index replay detected even without superseded flag (e.g. count_listen_after_playtime):
        // position jumped back to 0.
        assert!(!tracker.is_live(&replay, 1, "track-a", false));

        // Editing the queue (advancing `queue.rev`) while a deferred gapless preload
        // is armed must NOT stop tracking the still-audible outgoing track.
        let edited_queue = state_with(2, "track-a", 0, 2, 6_000, 11_000);
        assert!(tracker.is_live(&edited_queue, 1, "track-a", false));
    }

    #[tokio::test(start_paused = true)]
    async fn accumulate_playtime_exits_on_same_index_replay() {
        let state = Arc::new(Mutex::new(state_with(1, "track-a", 0, 1, 1_000, 1_000)));
        let superseded = Arc::new(AtomicBool::new(false));
        let st = state.clone();
        let sup = superseded.clone();
        let handle = tokio::spawn(async move {
            accumulate_playtime_with(
                move || st.lock().unwrap().clone(),
                Duration::from_secs(3),
                1,
                "track-a",
                move || sup.load(Ordering::SeqCst),
            )
            .await
        });

        tokio::time::advance(Duration::from_secs(1)).await;
        // Replay same track at same index with new token 2 before threshold.
        *state.lock().unwrap() = state_with(2, "track-a", 0, 1, 0, 2_000);
        superseded.store(true, Ordering::SeqCst);
        tokio::time::advance(Duration::from_secs(3)).await;

        assert!(!handle.await.unwrap());
    }

    #[tokio::test]
    async fn drain_queue_serializes_concurrent_callers() {
        let dir = tempfile::tempdir().unwrap();
        let db = db::init(&dir.path().join("scrobble-drain.db"))
            .await
            .unwrap();
        let creds = CredentialStore::load(&db).await.unwrap();
        let scrobbler = Scrobbler::new(db, creds);

        let active = Arc::new(AtomicUsize::new(0));
        let max_concurrent = Arc::new(AtomicUsize::new(0));
        let mut tasks = Vec::new();
        for _ in 0..4 {
            let scrobbler = scrobbler.clone();
            let active = active.clone();
            let max_concurrent = max_concurrent.clone();
            tasks.push(tokio::spawn(async move {
                let _guard = scrobbler.drain_lock.lock().await;
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                max_concurrent.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(10)).await;
                active.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for t in tasks {
            t.await.unwrap();
        }
        assert_eq!(max_concurrent.load(Ordering::SeqCst), 1);
    }
}
