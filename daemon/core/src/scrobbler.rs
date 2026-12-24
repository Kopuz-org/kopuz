//! Announce now-playing on track commit and scrobble after the configured
//! threshold, provided the same session keeps playing. Transient failures are
//! queued and retried after a successful submission.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use api::{Intent, Phase};
use reader::{Track, TrackId};
use server::playback_ref::PlaybackItemRef;

use crate::credentials::{CredentialStore, Credentials};
use crate::session::SessionHandle;

const NOW_PLAYING_INTERVAL_SECS: u64 = 30;
const NOW_PLAYING_MAX_IDLE_SECS: u64 = 600;

/// How long a track has to actually play before it counts as listened: four
/// minutes or half the track, whichever comes first. The library's own play
/// counts go by this. A track that reports no duration has to play 30 seconds
/// rather than counting at once.
pub(crate) fn listen_threshold(duration_secs: u64) -> Duration {
    scrobble_threshold(
        duration_secs,
        config::DEFAULT_SCROBBLE_THRESHOLD_PERCENT,
        true,
    )
}

/// How long a track has to play before external scrobblers submit it, according
/// to the user's configured percentage (50–100%) and optional 4-minute cap.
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
        secs = secs.min(duration_secs.saturating_sub(1));
    }
    Duration::from_secs(secs.max(1))
}

/// How long a track has to play before its own server is told, whatever the settings for external scrobblers say.
pub(crate) fn native_scrobble_threshold(duration_secs: u64) -> Duration {
    scrobble_threshold(
        duration_secs,
        config::DEFAULT_SCROBBLE_THRESHOLD_PERCENT,
        true,
    )
}

/// Whether external scrobbling should be skipped for `track` under the active
/// source, matching either configured source ids or service slugs (e.g.
/// `"subsonic"`, `"jellyfin"`, `"folders"`, `"local"`).
pub(crate) fn is_provider_skipped(
    skip_providers: &[String],
    track: &Track,
    sources: &server::sources::Sources,
) -> bool {
    if skip_providers.is_empty() {
        return false;
    }
    let active_id = sources.active.as_str();
    let matches_any = |candidate: &str| {
        skip_providers
            .iter()
            .any(|entry| entry.trim().eq_ignore_ascii_case(candidate))
    };
    if matches_any(active_id) {
        return true;
    }
    match &track.id {
        TrackId::Local(_) => matches_any(crate::services::FOLDERS),
        TrackId::Server { service, .. } => {
            if matches_any(service.id()) {
                return true;
            }
            if *service == config::MusicService::Plugin
                && let Some(slug) = sources
                    .server
                    .as_ref()
                    .and_then(|server| server.plugin_service.as_deref())
                && matches_any(slug)
            {
                return true;
            }
            false
        }
    }
}

/// Accumulate how much of the track was played until `threshold`, or give up
/// once play `token` is no longer the one being heard. Paused stretches do not count.
///
/// A gapless preload or a crossfade publishes the next track's token while
/// this one is still playing, so `heard` answers the audible play's token
/// beside the state.
pub(crate) async fn accumulate_playtime(
    heard: impl Fn() -> (api::PlayerState, u64),
    threshold: Duration,
    token: u64,
) -> bool {
    const TICK: Duration = Duration::from_secs(1);
    const SHORTEST_TICK: Duration = Duration::from_millis(100);
    let mut played = Duration::ZERO;
    let mut rate = crate::integrations::heard_rate(&heard().0);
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
        rate = crate::integrations::heard_rate(&state);
        if state.phase == Phase::Playing {
            // Capped, or a computer waking from sleep would count the night.
            played += began.elapsed().min(TICK * 2).mul_f32(rate);
        }
    }
    true
}

pub struct Scrobbler {
    db: db::Db,
    credentials: CredentialStore,
    session: OnceLock<SessionHandle>,
}

fn credited_artists(track: &Track) -> Vec<&str> {
    if !track.credits.is_empty() {
        let names: Vec<&str> = track
            .credits
            .iter()
            .map(|credit| credit.name.trim())
            .filter(|name| !name.is_empty())
            .collect();
        if !names.is_empty() {
            return names;
        }
    }
    if !track.artists.is_empty() {
        let names: Vec<&str> = track
            .artists
            .iter()
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
            .collect();
        if !names.is_empty() {
            return names;
        }
    }
    let artist = track.artist.trim();
    if artist.is_empty() {
        Vec::new()
    } else {
        vec![artist]
    }
}

struct ServiceMetadata {
    domain: Option<&'static str>,
    name: &'static str,
    origin_url: Option<String>,
    spotify_id: Option<String>,
    youtube_id: Option<String>,
}

fn service_metadata(track: &Track) -> Option<ServiceMetadata> {
    let TrackId::Server { service, item_id } = &track.id else {
        return None;
    };
    let clean_id = item_id.trim();
    match service {
        config::MusicService::Spotify => {
            let url = service.song_url(clean_id);
            Some(ServiceMetadata {
                domain: Some("spotify.com"),
                name: "Spotify",
                origin_url: url.clone(),
                spotify_id: url,
                youtube_id: None,
            })
        }
        config::MusicService::YtMusic => Some(ServiceMetadata {
            domain: Some("music.youtube.com"),
            name: "YouTube Music",
            origin_url: service.song_url(clean_id),
            spotify_id: None,
            youtube_id: (!clean_id.is_empty()).then(|| clean_id.to_string()),
        }),
        config::MusicService::AppleMusic => Some(ServiceMetadata {
            domain: Some("music.apple.com"),
            name: "Apple Music",
            origin_url: service.song_url(clean_id),
            spotify_id: None,
            youtube_id: None,
        }),
        config::MusicService::SoundCloud => Some(ServiceMetadata {
            domain: Some("soundcloud.com"),
            name: "SoundCloud",
            origin_url: None,
            spotify_id: None,
            youtube_id: None,
        }),
        config::MusicService::Plex => Some(ServiceMetadata {
            domain: None,
            name: "Plex",
            origin_url: None,
            spotify_id: None,
            youtube_id: None,
        }),
        config::MusicService::Jellyfin => Some(ServiceMetadata {
            domain: None,
            name: "Jellyfin",
            origin_url: None,
            spotify_id: None,
            youtube_id: None,
        }),
        config::MusicService::Subsonic | config::MusicService::Custom => Some(ServiceMetadata {
            domain: None,
            name: "Subsonic",
            origin_url: None,
            spotify_id: None,
            youtube_id: None,
        }),
        config::MusicService::Nextcloud => Some(ServiceMetadata {
            domain: None,
            name: "Nextcloud",
            origin_url: None,
            spotify_id: None,
            youtube_id: None,
        }),
        _ => None,
    }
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
    if let Some(service) = service_metadata(track) {
        map.insert("music_service_name", serde_json::Value::from(service.name));
        if let Some(domain) = service.domain {
            map.insert("music_service", serde_json::Value::from(domain));
        }
        if let Some(origin_url) = service.origin_url {
            map.insert("origin_url", serde_json::Value::from(origin_url));
        }
        if let Some(spotify_id) = service.spotify_id {
            map.insert("spotify_id", serde_json::Value::from(spotify_id));
        }
        if let Some(youtube_id) = service.youtube_id {
            map.insert("youtube_id", serde_json::Value::from(youtube_id));
        }
    }
    if let Some(isrc) = isrc.map(str::trim).filter(|s| !s.is_empty()) {
        map.insert("isrc", serde_json::Value::from(isrc));
    }
    if let Some(mbid) = track
        .musicbrainz_release_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        map.insert("release_mbid", serde_json::Value::from(mbid));
    }
    if let Some(mbid) = track
        .musicbrainz_recording_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        map.insert("recording_mbid", serde_json::Value::from(mbid));
    }
    if let Some(mbid) = track
        .musicbrainz_track_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        map.insert("track_mbid", serde_json::Value::from(mbid));
    }
    map
}

async fn resolve_track_isrc(track: &Track) -> Option<String> {
    let path = track.id.local_path()?.to_path_buf();
    tokio::task::spawn_blocking(move || reader::metadata::read_isrc(&path))
        .await
        .ok()
        .flatten()
}

impl Scrobbler {
    pub fn new(db: db::Db, credentials: CredentialStore) -> Arc<Self> {
        Arc::new(Self {
            db,
            credentials,
            session: OnceLock::new(),
        })
    }

    pub fn attach_session(&self, session: SessionHandle) {
        let _ = self.session.set(session);
    }

    fn session(&self) -> Option<&SessionHandle> {
        self.session.get()
    }

    /// True while the given session token is still the committed intent.
    fn token_live(session: &SessionHandle, token: u64) -> bool {
        matches!(
            session.state().intent,
            Intent::Committed { token: current } | Intent::Loading { token: current, .. }
                if current == token
        )
    }

    fn playing(session: &SessionHandle) -> bool {
        session.state().phase == Phase::Playing
    }

    async fn wait_for_playtime(session: &SessionHandle, threshold: Duration, token: u64) -> bool {
        accumulate_playtime(|| session.heard(), threshold, token).await
    }

    /// The accounts a play of `track` goes to as things stand, or `None` while its source is skipped.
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
        let sources = session.sources();
        let settings = session.settings_watch().borrow().integrations.clone();
        let is_server = item_ref.is_server();
        let item_id = is_server.then(|| item_ref.primary_id().unwrap_or_default().to_string());
        let source = is_server.then(|| server::source::active(self.db.clone(), &sources));

        if !session.offline().offline_mode() {
            self.spawn_playing_now_heartbeat(&session, &track, token, &sources);
        }

        let scrobbler = self.clone();
        let span = tracing::info_span!(
            "scrobble.submit",
            track = item_id.as_deref().unwrap_or(uid.as_str())
        );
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
        let duration_secs = track.duration;
        let threshold = scrobble_threshold(
            duration_secs,
            integrations_cfg.scrobble_threshold_percent,
            integrations_cfg.scrobble_four_minute_rule,
        );
        let native_threshold = native_scrobble_threshold(duration_secs);
        let started_at = utils::unix_now();

        if duration_secs < 30 || duration_secs == u64::MAX {
            return;
        }
        if track.artist.trim().is_empty() || track.title.trim().is_empty() {
            return;
        }
        // A play in offline mode is still queued below: its submissions fail as transient.
        let offline = session.offline().offline_mode();

        // Beside the waits below, since a slow server must not hold up their count.
        let announce = async {
            if !offline
                && let (Some(source), Some(id)) = (&source, item_id.as_deref())
                && let Err(error) = source.scrobble_now_playing(id).await
            {
                tracing::warn!(%error, "now-playing scrobble failed");
            }
        };

        let accounts = self
            .accounts_for(&session, &track, &sources)
            .unwrap_or_default();
        let has_librefm = !accounts.librefm_session_key.is_empty();
        let has_listenbrainz = !accounts.musicbrainz_token.trim().is_empty();

        if has_librefm && !offline {
            let artist = track.artist.clone();
            let title = track.title.clone();
            let album = track.album.clone();
            let key = accounts.librefm_session_key.clone();
            tokio::spawn(async move {
                let playing_now =
                    scrobble::librefm::make_playing_now(&artist, &title, Some(&album));
                if let Err(error) = scrobble::librefm::submit_now_playing(
                    scrobble::librefm::API_KEY,
                    scrobble::librefm::API_SECRET,
                    &key,
                    &playing_now,
                )
                .await
                {
                    tracing::warn!(%error, "Libre.fm now playing failed");
                }
            });
        }

        // A server counts plays by its own rule, so the settings for external scrobblers leave it alone.
        let native = async {
            let (Some(source), Some(id)) = (&source, item_id.as_deref()) else {
                return;
            };
            if !Self::wait_for_playtime(&session, native_threshold, token).await
                || session.offline().offline_mode()
            {
                return;
            }
            match source.scrobble(id).await {
                Ok(_) => tracing::info!("scrobbled: {} - {}", track.artist, track.title),
                Err(error) => tracing::warn!(%error, "scrobble failed"),
            }
        };

        let external = async {
            if !has_librefm && !has_listenbrainz {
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
            // An account removed, or a source skipped, since the track started gets nothing.
            let Some(Credentials {
                musicbrainz_token: token_mb,
                librefm_session_key,
                ..
            }) = self.accounts_for(&session, &track, &sources)
            else {
                return;
            };
            let has_librefm = !librefm_session_key.is_empty();
            let has_listenbrainz = !token_mb.trim().is_empty();

            let isrc = resolve_track_isrc(&track).await;
            let info = listen_additional_info(&track, isrc.as_deref());
            let queued_info: serde_json::Map<String, serde_json::Value> = info
                .iter()
                .map(|(key, value)| ((*key).to_string(), value.clone()))
                .collect();

            if session.offline().offline_mode() {
                if has_librefm {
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
                if has_listenbrainz {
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
                return;
            }

            let mut scrobble_ok = false;
            if has_librefm {
                let submission = scrobble::librefm::make_scrobble_at(
                    &track.artist,
                    &track.title,
                    Some(&track.album),
                    started_at,
                );
                match scrobble::librefm::submit_scrobble(
                    scrobble::librefm::API_KEY,
                    scrobble::librefm::API_SECRET,
                    &librefm_session_key,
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
                        if scrobble::queue::is_transient(&error) {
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

            if has_listenbrainz {
                let listen = scrobble::musicbrainz::make_listen(
                    &track.artist,
                    &track.title,
                    Some(&track.album),
                    Some(info),
                    started_at,
                );
                match scrobble::musicbrainz::submit_listens(&token_mb, vec![listen], "single").await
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

            if scrobble_ok {
                self.drain_queue().await;
            }
        };
        tokio::join!(announce, native, external);
    }

    fn spawn_playing_now_heartbeat(
        self: &Arc<Self>,
        session: &SessionHandle,
        track: &Track,
        token: u64,
        sources: &Arc<server::sources::Sources>,
    ) {
        if track.duration < 30 || track.duration == u64::MAX {
            return;
        }
        let (scrobbler, session, track, sources) = (
            self.clone(),
            session.clone(),
            track.clone(),
            sources.clone(),
        );
        // Asked before every beat, since the account can go while the track plays.
        let account = move |session: &SessionHandle, track: &Track| {
            scrobbler
                .accounts_for(session, track, &sources)
                .map(|accounts| accounts.musicbrainz_token)
                .filter(|token| !token.trim().is_empty())
        };
        if account(&session, &track).is_none() {
            return;
        }
        let span = tracing::info_span!("scrobble.playing_now", track = track.id.uid().as_str());
        tokio::spawn(tracing::Instrument::instrument(
            async move {
                let isrc = resolve_track_isrc(&track).await;
                let mut announced = false;
                let mut idle_secs: u64 = 0;
                loop {
                    if !Self::token_live(&session, token) {
                        return;
                    }
                    let Some(mb_token) = account(&session, &track) else {
                        return;
                    };
                    if Self::playing(&session) {
                        idle_secs = 0;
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
                    } else {
                        idle_secs += NOW_PLAYING_INTERVAL_SECS;
                        if idle_secs >= NOW_PLAYING_MAX_IDLE_SECS {
                            return;
                        }
                    }
                    tokio::time::sleep(Duration::from_secs(NOW_PLAYING_INTERVAL_SECS)).await;
                }
            },
            span,
        ));
    }

    /// Startup drain: anything queued while offline gets resubmitted once.
    pub async fn drain_queue(&self) {
        if self
            .session()
            .is_some_and(|session| session.offline().offline_mode())
        {
            return;
        }
        let held = self.credentials.snapshot();
        let non_empty = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
        let creds = scrobble::queue::Credentials {
            librefm_session_key: non_empty(&held.librefm_session_key),
            listenbrainz_token: non_empty(&held.musicbrainz_token),
        };
        scrobble::queue::drain(&self.db, &creds).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reader::ArtistCredit;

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

    #[test]
    fn configurable_scrobble_threshold_honors_percent_and_four_minute_rule() {
        assert_eq!(scrobble_threshold(200, 50, true), Duration::from_secs(100));
        assert_eq!(scrobble_threshold(200, 75, true), Duration::from_secs(150));
        assert_eq!(scrobble_threshold(600, 50, true), Duration::from_secs(240));
        assert_eq!(scrobble_threshold(600, 50, false), Duration::from_secs(300));
        assert_eq!(scrobble_threshold(600, 80, false), Duration::from_secs(480));
        // 100% triggers 1s before EOF so a tick boundary never misses the track end.
        assert_eq!(
            scrobble_threshold(180, 100, false),
            Duration::from_secs(179)
        );
        assert_eq!(scrobble_threshold(0, 75, true), Duration::from_secs(30));
        assert_eq!(native_scrobble_threshold(600), Duration::from_secs(240));
        assert_eq!(native_scrobble_threshold(200), Duration::from_secs(100));
    }

    /// A 30-second track playing as `intent`'s token.
    fn playing(intent: Intent, speed: f32) -> api::PlayerState {
        api::PlayerState {
            phase: Phase::Playing,
            intent,
            speed,
            ..Default::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn double_speed_reaches_the_threshold_before_the_track_ends() {
        let began = tokio::time::Instant::now();
        let state = playing(Intent::Committed { token: 1 }, 2.0);
        let threshold = scrobble_threshold(30, 100, true);
        assert!(accumulate_playtime(|| (state.clone(), 1), threshold, 1).await);
        let took = began.elapsed().as_secs_f32();
        assert!((14.4..15.0).contains(&took), "{took}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_play_counts_through_a_preload_but_not_into_a_restart() {
        let began = tokio::time::Instant::now();
        // The next track is queued from 10 s on; this one is heard until `cut`.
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
    }
}
