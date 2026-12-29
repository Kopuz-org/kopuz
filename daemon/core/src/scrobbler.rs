//! Announce now-playing on track commit and scrobble after the configured
//! threshold, provided the same play stays audible. External scrobbles are
//! persisted in the queue before sending and removed once delivered.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::Duration;

use api::{Intent, Phase, PlayerState};
use reader::{Track, TrackId};
use server::playback_ref::PlaybackItemRef;

use crate::credentials::{CredentialStore, Credentials};
use crate::session::SessionHandle;

const NOW_PLAYING_INTERVAL_SECS: u64 = 30;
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
/// minutes or half the track, whichever comes first. Library play counts and
/// native server scrobbles follow this rule regardless of external settings.
pub(crate) fn listen_threshold(duration_secs: u64) -> Duration {
    scrobble_threshold(
        duration_secs,
        config::DEFAULT_SCROBBLE_THRESHOLD_PERCENT,
        true,
    )
}

/// How long a track has to play before external scrobblers submit it, according
/// to the configured percentage (50-100%) and optional 4-minute cap.
pub(crate) fn scrobble_threshold(
    duration_secs: u64,
    percent: u8,
    four_minute_rule: bool,
) -> Duration {
    if duration_secs == 0 {
        return Duration::from_secs(30);
    }
    let pct = u64::from(percent.clamp(
        config::MIN_SCROBBLE_THRESHOLD_PERCENT,
        config::MAX_SCROBBLE_THRESHOLD_PERCENT,
    ));
    let mut secs = duration_secs.saturating_mul(pct).div_ceil(100);
    if four_minute_rule {
        secs = secs.min(240);
    }
    if duration_secs > 1 {
        secs = secs.min(duration_secs - 1);
    }
    Duration::from_secs(secs.max(1))
}

/// Whether a track is eligible for external scrobbling and now-playing updates.
/// Unknown-duration (`0`) tracks are allowed and use the 30s threshold; live
/// streams (`u64::MAX`), short tracks (<30s), or blank metadata are skipped.
pub(crate) fn scrobble_eligible(track: &Track) -> bool {
    track.duration != u64::MAX
        && (track.duration == 0 || track.duration >= 30)
        && !track.artist.trim().is_empty()
        && !track.title.trim().is_empty()
}

/// Whether external scrobbling is excluded for `track` under `sources`.
pub(crate) fn is_provider_skipped(
    skip_providers: &[String],
    track: &Track,
    sources: &server::sources::Sources,
) -> bool {
    if skip_providers.is_empty() {
        return false;
    }
    let matches_any = |candidate: &str| {
        skip_providers
            .iter()
            .any(|entry| entry.trim().eq_ignore_ascii_case(candidate))
    };
    if matches_any(sources.active.as_str()) {
        return true;
    }
    match &track.id {
        TrackId::Local(_) => matches_any(crate::services::FOLDERS),
        TrackId::Server { service, .. } => {
            if matches_any(service.id()) {
                return true;
            }
            *service == config::MusicService::Plugin
                && sources
                    .server
                    .as_ref()
                    .and_then(|server| server.plugin_service.as_deref())
                    .is_some_and(matches_any)
        }
    }
}

fn playback_rate(state: &PlayerState) -> f32 {
    if state.speed.is_finite() && state.speed > 0.0 {
        state.speed
    } else {
        1.0
    }
}

/// Accumulate audible playtime until `threshold`, or return `false` once play
/// `token` is no longer being heard. Paused stretches do not count.
pub(crate) async fn accumulate_playtime(
    heard: impl Fn() -> (PlayerState, u64),
    threshold: Duration,
    token: u64,
) -> bool {
    const TICK: Duration = Duration::from_secs(1);
    const SHORTEST_TICK: Duration = Duration::from_millis(100);
    let mut played = Duration::ZERO;
    let mut rate = playback_rate(&heard().0);
    while played < threshold {
        let left = (threshold - played).div_f32(rate);
        let began = tokio::time::Instant::now();
        tokio::time::sleep(left.clamp(SHORTEST_TICK, TICK)).await;
        let (state, audible) = heard();
        let current = matches!(
            state.intent,
            Intent::Committed { token: current } | Intent::Loading { token: current, .. }
                if current == token
        );
        if !current && audible != token {
            return false;
        }
        rate = playback_rate(&state);
        if state.phase == Phase::Playing {
            played += began.elapsed().min(TICK * 2).mul_f32(rate);
        }
    }
    true
}

/// Wait until play `token` is actively playing, returning `false` if another
/// play replaces it or it stays idle past the timeout.
async fn wait_until_playing(state: impl Fn() -> PlayerState, token: u64) -> bool {
    for _ in 0..NOW_PLAYING_MAX_IDLE_SECS {
        let snapshot = state();
        let live = matches!(
            snapshot.intent,
            Intent::Committed { token: current } | Intent::Loading { token: current, .. }
                if current == token
        );
        if !live {
            return false;
        }
        if snapshot.phase == Phase::Playing {
            return true;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    false
}

pub struct Scrobbler {
    db: db::Db,
    credentials: CredentialStore,
    session: OnceLock<SessionHandle>,
    drain_lock: tokio::sync::Mutex<()>,
    reported_token: Mutex<String>,
}

fn credited_artists(track: &Track) -> Vec<&str> {
    fn named<'a>(names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
        names
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect()
    }
    let credits = named(track.credits.iter().map(|credit| credit.name.as_str()));
    if !credits.is_empty() {
        return credits;
    }
    let artists = named(track.artists.iter().map(String::as_str));
    if !artists.is_empty() {
        return artists;
    }
    named(std::iter::once(track.artist.as_str()))
}

fn listenbrainz_service(
    service: config::MusicService,
) -> Option<(&'static str, Option<&'static str>)> {
    use config::MusicService as S;
    let domain = match service {
        S::Spotify => Some("spotify.com"),
        S::YtMusic => Some("music.youtube.com"),
        S::AppleMusic => Some("music.apple.com"),
        S::SoundCloud => Some("soundcloud.com"),
        S::Custom => return Some((S::Subsonic.display_name(), None)),
        S::Plex | S::Jellyfin | S::Subsonic | S::Nextcloud => None,
        _ => return None,
    };
    Some((service.display_name(), domain))
}

fn listen_additional_info(
    track: &Track,
    isrc: Option<&str>,
) -> HashMap<&'static str, serde_json::Value> {
    let mut map = HashMap::new();
    map.insert("media_player", serde_json::Value::from("kopuz"));
    map.insert("submission_client", serde_json::Value::from("kopuz"));
    map.insert(
        "submission_client_version",
        serde_json::Value::from(env!("CARGO_PKG_VERSION")),
    );
    if track.duration > 0
        && track.duration != u64::MAX
        && let Some(duration_ms) = track.duration.checked_mul(1000)
    {
        map.insert("duration_ms", serde_json::Value::from(duration_ms));
    }
    let artists = credited_artists(track);
    if !artists.is_empty() {
        map.insert(
            "artist_names",
            serde_json::Value::Array(artists.into_iter().map(serde_json::Value::from).collect()),
        );
    }
    if let Some(num) = track.track_number.filter(|&n| n > 0) {
        map.insert("tracknumber", serde_json::Value::from(num));
    }
    if let Some(num) = track.disc_number.filter(|&n| n > 0) {
        map.insert("discnumber", serde_json::Value::from(num));
    }
    if let TrackId::Server { service, item_id } = &track.id
        && let Some((name, domain)) = listenbrainz_service(*service)
    {
        map.insert("music_service_name", serde_json::Value::from(name));
        if let Some(domain) = domain {
            map.insert("music_service", serde_json::Value::from(domain));
        }
        if let Some(url) = service.song_url(item_id) {
            if *service == config::MusicService::Spotify {
                map.insert("spotify_id", serde_json::Value::from(url.as_str()));
            }
            map.insert("origin_url", serde_json::Value::from(url));
        }
        let id = item_id.trim();
        if *service == config::MusicService::YtMusic && !id.is_empty() {
            map.insert("youtube_id", serde_json::Value::from(id));
        }
    }
    for (key, id) in [
        ("isrc", isrc),
        ("release_mbid", track.musicbrainz_release_id.as_deref()),
        ("recording_mbid", track.musicbrainz_recording_id.as_deref()),
        ("track_mbid", track.musicbrainz_track_id.as_deref()),
    ] {
        if let Some(id) = id.map(str::trim).filter(|id| !id.is_empty()) {
            map.insert(key, serde_json::Value::from(id));
        }
    }
    map
}

pub(crate) async fn resolve_track_isrc(track: &Track) -> Option<String> {
    let path = track.id.local_path()?.to_path_buf();
    tokio::task::spawn_blocking(move || reader::metadata::read_isrc(&path))
        .await
        .ok()
        .flatten()
}

impl Scrobbler {
    pub fn new(db: db::Db, credentials: CredentialStore) -> Arc<Self> {
        let scrobbler = Arc::new(Self {
            db,
            credentials,
            session: OnceLock::new(),
            drain_lock: tokio::sync::Mutex::new(()),
            reported_token: Mutex::default(),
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

    fn is_offline(session: &SessionHandle) -> bool {
        session.offline().offline_mode() || utils::http::offline()
    }

    fn accounts_for(
        &self,
        session: &SessionHandle,
        track: &Track,
        sources: &server::sources::Sources,
    ) -> Option<Credentials> {
        let skipped = is_provider_skipped(
            &session
                .settings_watch()
                .borrow()
                .integrations
                .scrobble_skip_providers,
            track,
            sources,
        );
        (!skipped).then(|| self.credentials.snapshot())
    }

    async fn wait_for_playtime(session: &SessionHandle, threshold: Duration, token: u64) -> bool {
        accumulate_playtime(|| session.heard(), threshold, token).await
    }

    /// Called by the session on every committed track.
    pub fn track_committed(self: &Arc<Self>, track: Track, token: u64) {
        let Some(session) = self.session().cloned() else {
            return;
        };
        let uid = track.id.uid();
        let item_ref = PlaybackItemRef::from_id(&track.id);
        if item_ref.is_radio() || track.duration == u64::MAX {
            return;
        }
        let is_server = item_ref.is_server();
        let external_eligible = scrobble_eligible(&track);
        if !is_server && !external_eligible {
            return;
        }
        let sources = session.sources();
        let settings = session.settings_watch().borrow().integrations.clone();
        let item_id = is_server.then(|| item_ref.primary_id().unwrap_or_default().to_string());
        let source = is_server.then(|| server::source::active(self.db.clone(), &sources));

        if external_eligible {
            self.spawn_playing_now_heartbeat(&session, &track, token, &sources);
        }

        let scrobbler = self.clone();
        let span = tracing::info_span!("scrobble", track = uid.as_str());
        tokio::spawn(tracing::Instrument::instrument(
            async move {
                scrobbler
                    .submit_flow(session, track, token, item_id, settings, sources, source)
                    .await;
            },
            span,
        ));
    }

    #[allow(clippy::too_many_arguments)]
    async fn submit_flow(
        &self,
        session: SessionHandle,
        track: Track,
        token: u64,
        item_id: Option<String>,
        integrations_cfg: config::Integrations,
        sources: Arc<server::sources::Sources>,
        source: Option<Box<dyn server::source::MediaSource>>,
    ) {
        let external_eligible = scrobble_eligible(&track);
        let threshold = scrobble_threshold(
            track.duration,
            integrations_cfg.scrobble_threshold_percent,
            integrations_cfg.scrobble_four_minute_rule,
        );
        let native_threshold = listen_threshold(track.duration);
        let started_at = utils::unix_now();
        let offline = Self::is_offline(&session);

        let initial_accounts = if external_eligible {
            self.accounts_for(&session, &track, &sources)
                .unwrap_or_default()
        } else {
            Credentials::default()
        };

        let announce_native = async {
            if !offline
                && let (Some(source), Some(id)) = (&source, item_id.as_deref())
                && let Err(error) = source.scrobble_now_playing(id).await
            {
                tracing::warn!(%error, "now-playing scrobble failed");
            }
        };

        let announce_librefm = async {
            if !external_eligible || offline || initial_accounts.librefm_session_key.is_empty() {
                return;
            }
            let playing_now = scrobble::librefm::make_playing_now(
                &track.artist,
                &track.title,
                Some(&track.album),
            );
            if let Err(error) = scrobble::librefm::submit_now_playing(
                scrobble::librefm::API_KEY,
                scrobble::librefm::API_SECRET,
                &initial_accounts.librefm_session_key,
                &playing_now,
            )
            .await
            {
                tracing::warn!(%error, "Libre.fm now playing failed");
            }
        };

        let native = async {
            let (Some(source), Some(id)) = (&source, item_id.as_deref()) else {
                return;
            };
            if !Self::wait_for_playtime(&session, native_threshold, token).await
                || Self::is_offline(&session)
            {
                return;
            }
            match source.scrobble(id).await {
                Ok(_) => tracing::info!("scrobbled: {} - {}", track.artist, track.title),
                Err(error) => tracing::warn!(%error, "scrobble failed"),
            }
        };

        let external = async {
            if !external_eligible {
                return;
            }
            if initial_accounts.librefm_session_key.is_empty()
                && initial_accounts.musicbrainz_token.trim().is_empty()
            {
                return;
            }
            if !Self::wait_for_playtime(&session, threshold, token).await {
                tracing::info!(
                    "scrobble skipped: track changed before {}s: {} - {}",
                    threshold.as_secs(),
                    track.artist,
                    track.title
                );
                return;
            }
            self.submit_external(&session, &track, &sources, &initial_accounts, started_at)
                .await;
        };

        tokio::join!(announce_native, announce_librefm, native, external);
    }

    async fn submit_external(
        &self,
        session: &SessionHandle,
        track: &Track,
        sources: &server::sources::Sources,
        initial: &Credentials,
        started_at: i64,
    ) {
        use scrobble::queue::ScrobbleService;

        let Some(current) = self.accounts_for(session, track, sources) else {
            return;
        };
        let has_librefm = !current.librefm_session_key.is_empty()
            && current.librefm_session_key == initial.librefm_session_key;
        let token_mb = current.musicbrainz_token.trim();
        let has_listenbrainz = !token_mb.is_empty() && token_mb == initial.musicbrainz_token.trim();
        if !has_librefm && !has_listenbrainz {
            return;
        }

        if has_librefm {
            scrobble::queue::enqueue(
                &self.db,
                ScrobbleService::LibreFm,
                &track.artist,
                &track.title,
                Some(&track.album),
                started_at,
                None,
            )
            .await;
        }
        if has_listenbrainz {
            let isrc = resolve_track_isrc(track).await;
            let queued_info: serde_json::Map<String, serde_json::Value> =
                listen_additional_info(track, isrc.as_deref())
                    .into_iter()
                    .map(|(key, value)| (key.to_string(), value))
                    .collect();
            scrobble::queue::enqueue(
                &self.db,
                ScrobbleService::ListenBrainz,
                &track.artist,
                &track.title,
                Some(&track.album),
                started_at,
                Some(queued_info),
            )
            .await;
        }

        if self.drain_queue().await {
            let mut reported = self
                .reported_token
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if *reported != token_mb {
                *reported = token_mb.to_string();
                session.emit_event(api::ApiEvent::Notice {
                    level: api::NoticeLevel::Error,
                    code: "listenbrainz_token_refused".to_string(),
                    message: None,
                });
            }
        }
    }

    fn spawn_playing_now_heartbeat(
        self: &Arc<Self>,
        session: &SessionHandle,
        track: &Track,
        token: u64,
        sources: &Arc<server::sources::Sources>,
    ) {
        if !scrobble_eligible(track) {
            return;
        }
        let Some(initial_mb_token) = self
            .accounts_for(session, track, sources)
            .map(|accounts| accounts.musicbrainz_token)
            .filter(|token| !token.trim().is_empty())
        else {
            return;
        };
        let (scrobbler, session, track, sources) = (
            self.clone(),
            session.clone(),
            track.clone(),
            sources.clone(),
        );
        let span = tracing::info_span!("scrobble.playing_now", track = track.id.uid().as_str());
        tokio::spawn(tracing::Instrument::instrument(
            async move {
                let isrc = resolve_track_isrc(&track).await;
                let mut announced = false;
                while wait_until_playing(|| session.state(), token).await {
                    let Some(mb_token) = scrobbler
                        .accounts_for(&session, &track, &sources)
                        .map(|accounts| accounts.musicbrainz_token)
                        .filter(|token| !token.trim().is_empty() && *token == initial_mb_token)
                    else {
                        return;
                    };
                    if !Self::is_offline(&session) {
                        let now_info = listen_additional_info(&track, isrc.as_deref());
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
                    tokio::time::sleep(Duration::from_secs(NOW_PLAYING_INTERVAL_SECS)).await;
                }
            },
            span,
        ));
    }

    /// Resubmit queued listens, serialized so concurrent callers cannot
    /// double-scrobble. Returns `true` if ListenBrainz refused the token.
    pub async fn drain_queue(&self) -> bool {
        let _guard = self.drain_lock.lock().await;
        if self
            .session()
            .is_some_and(|session| session.offline().offline_mode())
            || utils::http::offline()
        {
            return false;
        }
        let held = self.credentials.snapshot();
        let non_empty = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
        let creds = scrobble::queue::Credentials {
            librefm_session_key: non_empty(&held.librefm_session_key),
            listenbrainz_token: non_empty(&held.musicbrainz_token),
        };
        scrobble::queue::drain(&self.db, &creds).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reader::ArtistCredit;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn sample_track(id: TrackId) -> Track {
        Track {
            id,
            cover: None,
            album_id: "alb-1".into(),
            title: "Time".into(),
            artist: "Pink Floyd".into(),
            album: "The Dark Side of the Moon".into(),
            duration: 413,
            khz: 44_100,
            bitrate: 1000,
            bit_depth: 16,
            bpm: None,
            track_number: Some(4),
            disc_number: Some(1),
            musicbrainz_release_id: Some("rel-1".into()),
            musicbrainz_recording_id: Some("rec-1".into()),
            musicbrainz_track_id: Some("trk-1".into()),
            playlist_item_id: None,
            artists: vec!["Pink Floyd".into()],
            credits: vec![
                ArtistCredit::unlinked("Pink Floyd"),
                ArtistCredit::unlinked("Clare Torry"),
            ],
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        }
    }

    fn playing(intent: Intent, speed: f32) -> PlayerState {
        PlayerState {
            phase: Phase::Playing,
            intent,
            speed,
            ..Default::default()
        }
    }

    #[test]
    fn threshold_and_eligibility_honor_percent_cap_and_unknown_duration() {
        assert_eq!(scrobble_threshold(200, 50, true), Duration::from_secs(100));
        assert_eq!(scrobble_threshold(200, 75, true), Duration::from_secs(150));
        assert_eq!(scrobble_threshold(600, 50, true), Duration::from_secs(240));
        assert_eq!(scrobble_threshold(600, 50, false), Duration::from_secs(300));
        assert_eq!(scrobble_threshold(600, 80, false), Duration::from_secs(480));
        assert_eq!(
            scrobble_threshold(180, 100, false),
            Duration::from_secs(179)
        );
        assert_eq!(scrobble_threshold(0, 75, true), Duration::from_secs(30));
        assert_eq!(listen_threshold(600), Duration::from_secs(240));
        assert_eq!(listen_threshold(200), Duration::from_secs(100));

        let mut track = sample_track(TrackId::Local("/music/time.flac".into()));
        track.duration = 0;
        assert!(scrobble_eligible(&track));
        track.duration = 30;
        assert!(scrobble_eligible(&track));
        track.duration = 29;
        assert!(!scrobble_eligible(&track));
        track.duration = u64::MAX;
        assert!(!scrobble_eligible(&track));
    }

    #[tokio::test(start_paused = true)]
    async fn double_speed_reaches_threshold_before_track_ends() {
        let began = tokio::time::Instant::now();
        let state = playing(Intent::Committed { token: 1 }, 2.0);
        let threshold = scrobble_threshold(30, 100, true);
        assert!(accumulate_playtime(|| (state.clone(), 1), threshold, 1).await);
        let took = began.elapsed().as_secs_f32();
        assert!((14.4..15.0).contains(&took), "{took}");
    }

    #[tokio::test(start_paused = true)]
    async fn play_counts_through_preload_but_not_into_restart() {
        let began = tokio::time::Instant::now();
        let heard = |cut: u64| {
            move || {
                let at = began.elapsed().as_secs();
                let intent = Intent::Committed {
                    token: if at < 10 { 1 } else { 2 },
                };
                (playing(intent, 1.0), if at < cut { 1 } else { 2 })
            }
        };
        let threshold = Duration::from_secs(15);
        let (heard_out, restarted) = tokio::join!(
            accumulate_playtime(heard(30), threshold, 1),
            accumulate_playtime(heard(12), threshold, 1),
        );
        assert!(heard_out);
        assert!(!restarted);
    }

    #[tokio::test(start_paused = true)]
    async fn track_announced_as_soon_as_heard() {
        let began = tokio::time::Instant::now();
        let state = || PlayerState {
            phase: match began.elapsed().as_secs() {
                0..2 => Phase::Idle,
                _ => Phase::Playing,
            },
            ..playing(Intent::Committed { token: 1 }, 1.0)
        };
        assert!(wait_until_playing(state, 1).await);
        assert_eq!(began.elapsed().as_secs(), 2);
        assert!(!wait_until_playing(state, 2).await, "another track plays");
    }

    #[test]
    fn provider_skip_matches_source_id_and_service_slugs() {
        let local_track = sample_track(TrackId::Local("/music/time.flac".into()));
        let mut sources = server::sources::Sources::default();
        assert!(!is_provider_skipped(&[], &local_track, &sources));
        assert!(is_provider_skipped(
            &["local".into()],
            &local_track,
            &sources
        ));
        assert!(is_provider_skipped(
            &["folders".into()],
            &local_track,
            &sources
        ));

        let subsonic_track = sample_track(TrackId::Server {
            service: config::MusicService::Subsonic,
            item_id: "song-1".into(),
        });
        sources.active = config::Source::Server("navidrome-home".into());
        assert!(is_provider_skipped(
            &["subsonic".into()],
            &subsonic_track,
            &sources
        ));
        assert!(is_provider_skipped(
            &["navidrome-home".into()],
            &subsonic_track,
            &sources
        ));
        assert!(!is_provider_skipped(
            &["jellyfin".into()],
            &subsonic_track,
            &sources
        ));
    }

    #[test]
    fn listenbrainz_additional_info_includes_rich_metadata() {
        let spotify = sample_track(TrackId::Server {
            service: config::MusicService::Spotify,
            item_id: "3TO7bbrUKrOSPGRTB5MeCz".into(),
        });
        let info = listen_additional_info(&spotify, Some("GBN9Y1100079"));
        assert_eq!(info["music_service"], "spotify.com");
        assert_eq!(info["music_service_name"], "Spotify");
        assert_eq!(
            info["origin_url"],
            "https://open.spotify.com/track/3TO7bbrUKrOSPGRTB5MeCz"
        );
        assert_eq!(
            info["spotify_id"],
            "https://open.spotify.com/track/3TO7bbrUKrOSPGRTB5MeCz"
        );
        assert_eq!(info["isrc"], "GBN9Y1100079");
        assert_eq!(info["tracknumber"], 4);
        assert_eq!(info["discnumber"], 1);
        assert_eq!(
            info["artist_names"],
            serde_json::json!(["Pink Floyd", "Clare Torry"])
        );
        assert_eq!(info["recording_mbid"], "rec-1");
        assert_eq!(info["release_mbid"], "rel-1");
        assert_eq!(info["track_mbid"], "trk-1");

        let ytm = sample_track(TrackId::Server {
            service: config::MusicService::YtMusic,
            item_id: "dQw4w9WgXcQ".into(),
        });
        let ytm_info = listen_additional_info(&ytm, None);
        assert_eq!(ytm_info["music_service"], "music.youtube.com");
        assert_eq!(
            ytm_info["origin_url"],
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(ytm_info["youtube_id"], "dQw4w9WgXcQ");

        let uploaded_am = sample_track(TrackId::Server {
            service: config::MusicService::AppleMusic,
            item_id: "i.abc123".into(),
        });
        let am_info = listen_additional_info(&uploaded_am, None);
        assert_eq!(am_info["music_service"], "music.apple.com");
        assert!(!am_info.contains_key("origin_url"));
    }

    async fn signed_in(
        skip_providers: &[&str],
    ) -> (tempfile::TempDir, db::Db, SessionHandle, Arc<Scrobbler>) {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = db::init(&dir.path().join("scrobbles.db"))
            .await
            .expect("db");
        let credentials = CredentialStore::load(&db).await.expect("credentials");
        credentials
            .update(|held| {
                held.librefm_session_key = "session".into();
                held.musicbrainz_token = "token".into();
            })
            .await
            .expect("accounts");
        let library = Arc::new(crate::LibraryService::new(
            db.clone(),
            config::Source::default(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.path().join("covers"),
        ));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("player");
        let mut services = crate::PlaybackServices::default();
        services.settings.integrations.scrobble_skip_providers =
            skip_providers.iter().map(ToString::to_string).collect();
        let session = SessionHandle::spawn_with_player(library, player, services);
        let scrobbler = Scrobbler::new(db.clone(), credentials);
        scrobbler.attach_session(session.clone());
        (dir, db, session, scrobbler)
    }

    #[tokio::test]
    async fn listen_is_persisted_before_sending() {
        let (_dir, db, session, scrobbler) = signed_in(&[]).await;
        let track = sample_track(TrackId::Local("/music/time.flac".into()));
        let initial = scrobbler.credentials.snapshot();
        let _sending = scrobbler.drain_lock.lock().await;
        let sources = session.sources();
        let submit = scrobbler.submit_external(&session, &track, &sources, &initial, 1_000);
        let _ = tokio::time::timeout(Duration::from_secs(1), submit).await;
        let saved = db.scrobble_queue_all().await.expect("queue");
        assert_eq!(saved.len(), 2);
    }

    #[tokio::test]
    async fn offline_play_queues_unless_source_is_skipped() {
        let (_dir, db, session, scrobbler) = signed_in(&[]).await;
        let initial = scrobbler.credentials.snapshot();
        session.offline().set_offline_mode(true);
        let track = sample_track(TrackId::Local("/music/time.flac".into()));
        scrobbler
            .submit_external(&session, &track, &session.sources(), &initial, 1_000)
            .await;
        session.offline().set_offline_mode(false);

        let mut queued: Vec<_> = db
            .scrobble_queue_all()
            .await
            .expect("queue")
            .into_iter()
            .map(|row| (row.service.label(), row.listened_at, row.listen_info))
            .collect();
        queued.sort();
        let [
            ("Libre.fm", 1_000, None),
            ("ListenBrainz", 1_000, Some(info)),
        ] = queued.as_slice()
        else {
            panic!("expected one row per service: {queued:?}");
        };
        assert!(info.contains("rec-1"), "{info}");

        let (_dir2, db2, session2, scrobbler2) = signed_in(&["local"]).await;
        let initial2 = scrobbler2.credentials.snapshot();
        session2.offline().set_offline_mode(true);
        scrobbler2
            .submit_external(&session2, &track, &session2.sources(), &initial2, 1_000)
            .await;
        session2.offline().set_offline_mode(false);
        assert!(db2.scrobble_queue_all().await.expect("queue").is_empty());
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
