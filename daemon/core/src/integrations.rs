//! Jellyfin session reporting, Discord presence, and source-backed playback records.
//! Reporters follow session events and run timers only while active.

use std::sync::Arc;
use std::time::{Duration, Instant};

use api::{
    ApiError, ApiEvent, ConnectKind, ErrorReason, FieldKind, FieldSpec, FieldValue, Icon,
    IntegrationInfo, Phase, PlayerState, Text, schema::ChoiceOption, value_of,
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

/// Where the track shown is now, for a `state` received at `received`, which may republish an older anchor.
fn interpolated_ms(state: &PlayerState, received: Instant) -> u64 {
    let Some(anchor) = state.position else {
        return 0;
    };
    if !anchor.playing {
        return anchor.ms;
    }
    let elapsed_ms =
        state.now_ms.saturating_sub(anchor.at_ms) + received.elapsed().as_millis() as u64;
    anchor.ms + (elapsed_ms as f64 * f64::from(heard_rate(state))) as u64
}

async fn next_state(
    events: &mut broadcast::Receiver<ApiEvent>,
) -> Option<Option<Box<PlayerState>>> {
    match events.recv().await {
        Ok(ApiEvent::PlayerState(state)) => Some(Some(state)),
        Ok(_) => Some(None),
        Err(broadcast::error::RecvError::Lagged(_)) => Some(None),
        Err(broadcast::error::RecvError::Closed) => None,
    }
}

enum PresenceEvent {
    State(Box<PlayerState>),
    Position {
        position_ms: u64,
        at_ms: u64,
        playing: bool,
    },
}

async fn next_presence_event(
    events: &mut broadcast::Receiver<ApiEvent>,
    session: &SessionHandle,
) -> Option<Option<PresenceEvent>> {
    match events.recv().await {
        Ok(ApiEvent::PlayerState(state)) => Some(Some(PresenceEvent::State(state))),
        Ok(ApiEvent::PlayerPosition {
            position_ms,
            at_ms,
            playing,
            ..
        }) => Some(Some(PresenceEvent::Position {
            position_ms,
            at_ms,
            playing,
        })),
        Ok(_) => Some(None),
        // A missed state can be the one that changed the card.
        Err(broadcast::error::RecvError::Lagged(_)) => {
            Some(Some(PresenceEvent::State(Box::new(session.state()))))
        }
        Err(broadcast::error::RecvError::Closed) => None,
    }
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
        position_ticks: position_ms.saturating_mul(10_000),
        is_paused,
        volume_level: Some((state.volume.clamp(0.0, 1.0) * 100.0).round() as u32),
        is_muted: Some(state.muted),
        repeat_mode: Some(repeat_mode),
        playlist_item_id,
        now_playing_queue,
    }
}

/// Jellyfin session reporting: keepalive while a Jellyfin track is loaded,
/// start/stop on track change, progress every 5 s and on play/pause flips.
/// Builds the Jellyfin client from `sources` on demand so switching to
/// Jellyfin after startup reports playback (and queue state for remote
/// controls) without restarting the daemon, and stays quiet while playback is
/// delegated to another remote device.
pub fn spawn_jellyfin_reporter(
    session: &SessionHandle,
    _db: db::Db,
    sources: watch::Receiver<Arc<server::sources::Sources>>,
) -> tokio::task::JoinHandle<()> {
    let mut events = session.subscribe();
    let session = session.clone();
    let offline = session.offline().clone();
    tokio::spawn(async move {
        let mut last: Option<(String, Arc<server::jellyfin::JellyfinClient>)> = None;
        let mut last_state: Option<(Box<PlayerState>, Instant)> = None;
        let mut was_playing = false;
        let mut ticks_until_keepalive = 0u32;
        let mut report = tokio::time::interval(Duration::from_secs(JELLYFIN_REPORT_SECS));
        report.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            let jellyfin_configured = {
                let sources = sources.borrow();
                sources
                    .server
                    .as_ref()
                    .is_some_and(|server| server.service == config::MusicService::Jellyfin)
                    && !(offline.offline_mode() && crate::network::needs_internet(&sources))
            };

            tokio::select! {
                state = next_state(&mut events) => {
                    let Some(state) = state else { break };
                    let Some(state) = state else { continue };
                    let received = Instant::now();
                    let current_id = (jellyfin_configured && state.external.is_none())
                        .then(|| {
                            state
                                .track
                                .as_ref()
                                .and_then(|track| track.uid.strip_prefix("jellyfin:"))
                                .map(str::to_string)
                        })
                        .flatten();
                    let playing = state.phase == Phase::Playing;
                    let position_ms = interpolated_ms(&state, received);

                    if current_id.as_deref() != last.as_ref().map(|(id, _)| id.as_str()) {
                        if let Some((old, old_client)) = last.take() {
                            let ticks = last_state
                                .as_ref()
                                .map(|(state, received)| interpolated_ms(state, *received))
                                .unwrap_or_default()
                                * 10_000;
                            tokio::spawn(async move {
                                let _ = old_client.report_playback_stopped(&old, ticks).await;
                            });
                        }
                        if let Some(new) = current_id {
                            let client = jellyfin_client(&sources.borrow()).map(Arc::new);
                            if let Some(client) = client {
                                let start_client = client.clone();
                                let payload = jellyfin_playback_report(
                                    &session,
                                    &state,
                                    new.clone(),
                                    position_ms,
                                    !playing,
                                )
                                .await;
                                tokio::spawn(async move {
                                    let _ = start_client.report_playback_start_full(&payload).await;
                                });
                                last = Some((new, client));
                            }
                        }
                        ticks_until_keepalive = 0;
                    } else if playing != was_playing
                        && let Some((id, client)) = last.as_ref()
                    {
                        let client = client.clone();
                        let payload = jellyfin_playback_report(
                            &session,
                            &state,
                            id.clone(),
                            position_ms,
                            !playing,
                        )
                        .await;
                        tokio::spawn(async move {
                            let _ = client.report_playback_progress_full(&payload).await;
                        });
                    }
                    was_playing = playing;
                    last_state = Some((state, received));
                }
                _ = report.tick(), if jellyfin_configured && last.is_some() => {
                    let Some((id, client)) = last.clone() else { continue };
                    let (state_snap, position_ms) = match last_state.as_ref() {
                        Some((state, received)) => (state.as_ref().clone(), interpolated_ms(state, *received)),
                        None => (session.state(), 0),
                    };
                    let paused = !was_playing;
                    let progress_client = client.clone();
                    let payload = jellyfin_playback_report(
                        &session,
                        &state_snap,
                        id,
                        position_ms,
                        paused,
                    )
                    .await;
                    tokio::spawn(async move {
                        let _ = progress_client.report_playback_progress_full(&payload).await;
                    });
                    if ticks_until_keepalive == 0 {
                        ticks_until_keepalive = JELLYFIN_KEEPALIVE_TICKS;
                        tokio::spawn(async move {
                            let _ = client.ping().await;
                        });
                    }
                    ticks_until_keepalive -= 1;
                }
            }
        }
    })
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

/// Reports plays to YouTube History while a signed-in YouTube Music source is
/// active and `pause_watch_history` is off. The source is built from the saved
/// sources at the start of each play, so a sign-out or pausing the history stops
/// reporting at the next state change.
pub fn spawn_youtube_reporter(
    session: &SessionHandle,
    db: db::Db,
    sources: watch::Receiver<Arc<server::sources::Sources>>,
    settings: watch::Receiver<config::Settings>,
) -> tokio::task::JoinHandle<()> {
    let mut events = session.subscribe();
    let session = session.clone();
    tokio::spawn(async move {
        let mut current: Option<(String, server::source::ActiveSource)> = None;
        let mut last_state: Option<(Box<PlayerState>, Instant)> = None;
        let mut report = tokio::time::interval(Duration::from_secs(YOUTUBE_REPORT_SECS));
        report.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            let playing = last_state
                .as_ref()
                .is_some_and(|(state, _)| state.phase == Phase::Playing);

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
                    let live_id = (signed_in
                        && !history_paused
                        && matches!(state.phase, Phase::Playing | Phase::Paused))
                    .then(|| {
                        state
                            .track
                            .as_ref()
                            .and_then(|track| track.uid.strip_prefix("ytmusic:"))
                            .map(str::to_string)
                    })
                    .flatten();

                    if let Some((id, source)) =
                        current.take_if(|(id, _)| live_id.as_deref() != Some(id.as_str()))
                    {
                        // The final pings are what write the history entry.
                        if !history_paused {
                            let ended_ms = last_state
                                .as_ref()
                                .map(|(state, received)| interpolated_ms(state, *received))
                                .unwrap_or_default();
                            let _ = source.report_playback_stopped(&id, ended_ms * 10_000).await;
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
                            .report_playback_progress(id, position_ms * 10_000, paused)
                            .await;
                    }
                    last_state = Some((state, received));
                }
                _ = report.tick(), if playing && current.is_some() => {
                    let (Some((id, source)), Some((state, received))) = (&current, &last_state)
                    else {
                        continue;
                    };
                    let position_ms = interpolated_ms(state, *received);
                    let _ = source
                        .report_playback_progress(id, position_ms * 10_000, false)
                        .await;
                }
            }
        }
    })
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
                // A resume looks the cover up again, and that can fail while the one shown still works.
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

/// Whether Discord cannot fetch `cover` itself: a picture on disk (a folder
/// image, or the cached one of a network share), or one behind a server's
/// sign-in (Subsonic, Jellyfin, Plex). Public HTTPS URLs (Spotify, Apple Music,
/// YouTube Music, SoundCloud) are sent directly or via MusicBrainz/iTunes. The
/// ref carries ids, never a signed URL, so it is safe to use as a cache key.
fn needs_upload(cover: &reader::CoverRef) -> bool {
    matches!(
        cover,
        reader::CoverRef::Local(_)
            | reader::CoverRef::SubsonicItem { .. }
            | reader::CoverRef::JellyfinItem { .. }
            | reader::CoverRef::PlexThumb { .. }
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
    sources: watch::Receiver<Arc<server::sources::Sources>>,
    mut paused: watch::Receiver<bool>,
    artwork: Arc<crate::ArtworkService>,
) -> tokio::task::JoinHandle<()> {
    let mut events = session.subscribe();
    let session = session.clone();
    tokio::spawn(async move {
        let mut presence = None;
        if !hold_connection(
            &mut presence,
            PresenceOptions::of(&config.borrow(), &paused).enabled,
        ) {
            return;
        }
        let (cover_tx, mut cover_rx) = tokio::sync::mpsc::unbounded_channel::<(String, Found)>();
        let mut discord = DiscordState::new(db, sources.clone(), Some(artwork));
        let mut last_state: Option<(Box<PlayerState>, Instant)> = None;
        let mut keepalive = tokio::time::interval(Duration::from_secs(DISCORD_TICK_SECS));
        keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut pause_open = true;
        let mut config_open = true;

        loop {
            tokio::select! {
                event = next_presence_event(&mut events, &session) => {
                    let Some(event) = event else { break };
                    let Some(event) = event else { continue };
                    match event {
                        PresenceEvent::State(state) => {
                            let received = Instant::now();
                            let service = sources.borrow().active_service();
                            let options = PresenceOptions::of(&config.borrow(), &paused);
                            if !present(&mut presence, options, service, &state, received, &mut discord, &session, &cover_tx) {
                                break;
                            }
                            last_state = Some((state, received));
                        }
                        PresenceEvent::Position {
                            position_ms,
                            at_ms,
                            playing,
                        } => {
                            if apply_position_update(
                                &mut last_state,
                                position_ms,
                                at_ms,
                                playing,
                                Instant::now(),
                            ) && let Some((state, received)) = &last_state
                            {
                                let service = sources.borrow().active_service();
                                let options = PresenceOptions::of(&config.borrow(), &paused);
                                if !present(&mut presence, options, service, state, *received, &mut discord, &session, &cover_tx) {
                                    break;
                                }
                            }
                        }
                    }
                }
                resolved = cover_rx.recv() => {
                    let Some((song_key, found)) = resolved else { break };
                    if song_key == discord.cover_song_key {
                        discord.take_found(found);
                        if let Some((state, received)) = &last_state {
                            let service = sources.borrow().active_service();
                            let options = PresenceOptions::of(&config.borrow(), &paused);
                            if !present(&mut presence, options, service, state, *received, &mut discord, &session, &cover_tx) {
                                break;
                            }
                        }
                    }
                }
                changed = paused.changed(), if pause_open => {
                    // A dropped sender would make every later `changed` return at once.
                    if changed.is_err() {
                        pause_open = false;
                        continue;
                    }
                    if let Some((state, received)) = &last_state {
                        let service = sources.borrow().active_service();
                        let options = PresenceOptions::of(&config.borrow(), &paused);
                        if !present(&mut presence, options, service, state, *received, &mut discord, &session, &cover_tx) {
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
                            present(&mut presence, options, service, state, *received, &mut discord, &session, &cover_tx)
                        }
                        None => hold_connection(&mut presence, options.enabled),
                    };
                    if !kept {
                        break;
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

/// A position always describes the track the state shows; near a track's end the intent already names the next one.
fn apply_position_update(
    last_state: &mut Option<(Box<PlayerState>, Instant)>,
    position_ms: u64,
    at_ms: u64,
    playing: bool,
    received: Instant,
) -> bool {
    let Some((state, state_received)) = last_state.as_mut() else {
        return false;
    };
    state.now_ms = at_ms;
    state.position = Some(api::PositionAnchor {
        ms: position_ms,
        at_ms,
        playing,
    });
    *state_received = received;
    true
}

trait PresenceSink {
    fn set_activity(&self, update: discord_presence::ActivityUpdate<'_>);
    fn clear_activity(&self);
}

impl PresenceSink for discord_presence::Presence {
    fn set_activity(&self, update: discord_presence::ActivityUpdate<'_>) {
        let _ = self.set_activity(update);
    }

    fn clear_activity(&self) {
        let _ = self.clear_activity();
    }
}

/// Project `state` over a connection opened for it, clearing the card before a disable closes the connection.
#[allow(clippy::too_many_arguments)]
fn present(
    slot: &mut Option<Arc<discord_presence::Presence>>,
    options: PresenceOptions,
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
            presence, &options, service, state, received, discord, session, cover_tx,
        ),
        None => {
            discord.cancel_cover_lookup();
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
    presence: &impl PresenceSink,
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
    presence: &impl PresenceSink,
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
    let track = state.track.as_ref();
    let title = track.map(|t| t.title.clone()).unwrap_or_default();
    let artist = track.map(|t| t.artist.clone()).unwrap_or_default();
    let album = track.map(|t| t.album.clone()).unwrap_or_default();
    let track_uid = track.map(|t| t.uid.as_str()).unwrap_or_default();
    // The source, track key, and cover upload options too, so a same-named song
    // from another server or a setting change looks its cover up again.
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
    let wants_card = enabled && (playing || (paused_enabled && !title.is_empty()));
    if !wants_card {
        discord.cancel_cover_lookup();
        discord.cover_lookup_attempted = false;
    }
    let duration_secs = track
        .and_then(|t| t.duration_ms)
        .map(|ms| ms / 1000)
        .unwrap_or(u64::MAX);
    // An anchor left over from the previous track during a gapless move is not
    // the new track's position; wait for its own.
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
    // The default name says nothing of the song, so the artist stays in the member list.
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

    // Only the songs that fit, without the volatile At::now timestamp before them, so
    // +-1s jitter doesn't defeat CLOCK_DRIFT_TOLERANCE_SECS.
    let listen_sig = listen_url.as_deref().and_then(|url| url.rsplit('/').next());
    let signature = format!(
        "{enabled}|{playing}|{details}|{base_state}|{activity_name:?}|{large_image:?}|{large_text:?}|{small_image:?}|{small_text:?}|{listen_sig:?}|{provider_button:?}"
    );
    let payload_changed = signature != discord.last_signature;

    if wants_card
        && options.listen_button
        && !options.hide_details
        && !title.is_empty()
        && discord.listen_rev != Some(state.queue.rev)
        && let Some(session) = session
    {
        // Edits come in bursts, and Discord takes only a few updates in a row.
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

    if wants_card && !options.hide_details && !title.is_empty() && !discord.cover_lookup_attempted {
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

    // A song still loading is neither playing nor paused, whatever came before it; the card waits.
    if enabled && !playing && matches!(state.intent, api::Intent::Loading { .. }) {
        return;
    }

    if playing {
        if enabled {
            let song_changed = title != discord.last_title || track_key != discord.last_track_key;
            let resumed = !discord.was_playing;
            let toggled_on = !discord.last_enabled;
            // Discord counts in real seconds, which at another speed are not the track's.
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
    } else if enabled && paused_enabled && !title.is_empty() {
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
            // Runtime state rather than a setting, so no settings layer can lock it.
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

fn librefm(credentials: &Credentials) -> IntegrationInfo {
    IntegrationInfo {
        id: LIBREFM.to_string(),
        name: Text::key("librefm"),
        icon: Icon::Class("fa-solid fa-music".into()),
        configured: !credentials.librefm_session_key.trim().is_empty(),
        connect: ConnectKind::WebSignIn,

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
            let token = value_of(&values, TOKEN).map(str::trim);
            if id == LISTENBRAINZ
                && let Some(token) = token.filter(|token| !token.is_empty())
            {
                listenbrainz_user(token).await?;
            }
            let target = id.to_string();
            self.credentials
                .update(move |credentials| apply_credentials(&target, &values, credentials))
                .await
                .map_err(database_error)?;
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
        let session_key =
            web_sign_in(scrobble::librefm::API_KEY, scrobble::librefm::API_SECRET).await?;
        self.credentials
            .update(move |credentials| credentials.librefm_session_key = session_key)
            .await
            .map_err(database_error)?;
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
        let profile = server::cookies::browser_profiles()
            .into_iter()
            .find(|candidate| candidate.dir.to_string_lossy() == profile)
            .ok_or_else(|| {
                ApiError::not_found("that browser profile is no longer there")
                    .because(ErrorReason::BrowserProfileGone)
            })?;
        let token = listenbrainz_token_from(&profile).await?;
        let user = listenbrainz_user(&token).await?;
        tracing::info!(%user, browser = profile.browser.id(), "connected to listenbrainz from a browser");
        self.credentials
            .update(move |credentials| credentials.musicbrainz_token = token)
            .await
            .map_err(database_error)?;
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

/// Whose account a ListenBrainz token is for; an error when the service does not know it.
async fn listenbrainz_user(token: &str) -> Result<String, ApiError> {
    scrobble::listenbrainz::validate_token(token)
        .await
        .map_err(|error| {
            ApiError::internal(format!("could not reach ListenBrainz: {error}"))
                .because(ErrorReason::IntegrationUnreachable)
        })?
        .ok_or_else(|| {
            ApiError::invalid_input("ListenBrainz does not recognise that token")
                .because(ErrorReason::CredentialRejected)
        })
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

/// Open the approval page, then poll for the session key. The person has to
/// click through in a browser, so the wait is generous and bounded.
#[cfg(not(target_os = "android"))]
async fn web_sign_in(api_key: &str, api_secret: &str) -> Result<String, ApiError> {
    let token = scrobble::librefm::get_auth_token(api_key)
        .await
        .map_err(|error| {
            ApiError::internal(format!("could not start the sign-in: {error}"))
                .because(ErrorReason::SignInNotStarted)
        })?;
    let url = scrobble::librefm::auth_url(api_key, &token);
    server::open_url::open_url(&url).map_err(|error| {
        ApiError::internal(format!("could not open a browser: {error}"))
            .because(ErrorReason::BrowserNotOpened)
    })?;
    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let session = scrobble::librefm::get_session_key(api_key, api_secret, &token).await;
        if let Ok(session) = session {
            return Ok(session);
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

    #[test]
    fn covers_discord_cannot_fetch_itself_are_uploaded() {
        use reader::CoverRef;
        assert!(needs_upload(&CoverRef::SubsonicItem {
            item_id: "al-1".into()
        }));
        assert!(needs_upload(&CoverRef::JellyfinItem {
            item_id: "abc".into(),
            tag: None
        }));
        assert!(needs_upload(&CoverRef::PlexThumb {
            path: "/library/metadata/1/thumb".into()
        }));
        assert!(!needs_upload(&CoverRef::EmbeddedUrl(
            "https://i.scdn.co/image/abc".into()
        )));
        assert!(needs_upload(&CoverRef::Local("/music/a.jpg".into())));
        assert!(!needs_upload(&CoverRef::None));
    }

    #[test]
    fn a_self_hosted_artist_photo_never_reaches_discord() {
        let signed = "https://jelly.example.org/Items/a/Images/Primary?api_key=SECRET";
        let public = "https://cdn-images.dzcdn.net/images/artist/1/1000x1000.jpg";
        let photo = |url: &str| reader::ArtistImageRef::Remote(url.into());
        let filed = |key: &str| ("home".to_string(), key.to_string());
        let credit = reader::ArtistCredit {
            key: Some("artist-id".into()),
            ..reader::ArtistCredit::unlinked("Mira Vale")
        };
        let credits = std::slice::from_ref(&credit);

        let private = std::collections::HashMap::from([
            (filed("artist-id"), photo(signed)),
            (filed("mira vale"), photo(signed)),
        ]);
        assert_eq!(
            public_artist_photo(&private, "home", credits, "Mira Vale"),
            None
        );

        let by_credit = std::collections::HashMap::from([(filed("artist-id"), photo(public))]);
        let by_name = std::collections::HashMap::from([(filed("mira vale"), photo(public))]);
        for photos in [&by_credit, &by_name] {
            assert_eq!(
                public_artist_photo(photos, "home", credits, "Mira Vale").as_deref(),
                Some(public)
            );
            assert_eq!(
                public_artist_photo(photos, "other", credits, "Mira Vale"),
                None
            );
        }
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

    #[test]
    fn provider_links_open_the_song_on_its_service() {
        assert_eq!(
            provider_link("spotify:abc123", Some(config::MusicService::Spotify)),
            Some((
                "Open on Spotify".into(),
                "https://open.spotify.com/track/abc123".into()
            ))
        );
        assert_eq!(
            provider_link("ytmusic:dQw4w9WgXcQ", Some(config::MusicService::YtMusic)),
            Some((
                "Open on YouTube Music".into(),
                "https://music.youtube.com/watch?v=dQw4w9WgXcQ".into()
            ))
        );
        let apple = Some(config::MusicService::AppleMusic);
        assert_eq!(
            provider_link("applemusic:1440833098", apple).map(|(_, url)| url),
            Some("https://music.apple.com/song/1440833098".into())
        );
        assert_eq!(provider_link("applemusic:i.ZOMr5KaurEbG7lz", apple), None);
    }

    #[test]
    fn a_paused_card_always_says_so() {
        assert_eq!(paused_line("Mira Vale"), "Mira Vale • Paused");
        assert_eq!(paused_line("  "), "Kopuz • Paused");
        let long = paused_line(&"A".repeat(140));
        assert!(long.ends_with("A • Paused"));
        assert_eq!(long.chars().count(), discord_presence::MAX_TEXT_CHARS);
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum RecordedPresence {
        Set {
            details: String,
            state: String,
            timestamps: Option<(i64, Option<i64>)>,
            large_image: Option<String>,
        },
        Clear,
    }

    #[derive(Default)]
    struct MockPresence {
        events: std::sync::Mutex<Vec<RecordedPresence>>,
        /// Every field of the last card sent.
        card: std::sync::Mutex<String>,
    }

    impl MockPresence {
        fn take(&self) -> Vec<RecordedPresence> {
            std::mem::take(&mut *self.events.lock().expect("lock"))
        }
    }

    impl PresenceSink for MockPresence {
        fn set_activity(&self, update: discord_presence::ActivityUpdate<'_>) {
            *self.card.lock().expect("lock") = format!("{update:?}");
            self.events
                .lock()
                .expect("lock")
                .push(RecordedPresence::Set {
                    details: update.details.to_string(),
                    state: update.state.to_string(),
                    timestamps: update.timestamps,
                    large_image: update.large_image.map(str::to_string),
                });
        }

        fn clear_activity(&self) {
            self.events
                .lock()
                .expect("lock")
                .push(RecordedPresence::Clear);
        }
    }

    async fn test_discord_state() -> (tempfile::TempDir, DiscordState) {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("discord-state.db"))
            .await
            .expect("db");
        let sources = watch::channel(Arc::new(server::sources::Sources::default())).1;
        (dir, DiscordState::new(database, sources, None))
    }

    fn test_options(paused: bool) -> PresenceOptions {
        PresenceOptions {
            enabled: true,
            paused,
            source: true,
            upload_cover: false,
            own_cover_only: false,
            listen_button: true,
            name_template: config::DiscordNameTemplate::Kopuz,
            small_badge: config::DiscordSmallBadge::Off,
            show_album: true,
            hide_details: false,
            hide_remote: false,
            provider_links: true,
            cover_server: String::new(),
        }
    }

    fn sample_player_state(
        key: &str,
        title: &str,
        phase: Phase,
        token: u64,
        pos_ms: u64,
        duration_ms: Option<u64>,
    ) -> PlayerState {
        PlayerState {
            phase,
            intent: api::Intent::Committed { token },
            track: Some(api::TrackInfo {
                key: key.to_string(),
                uid: key.to_string(),
                title: title.to_string(),
                artist: "Pink Floyd".to_string(),
                album: "Dark Side".to_string(),
                duration_ms,
                ..Default::default()
            }),
            position: Some(api::PositionAnchor {
                ms: pos_ms,
                at_ms: 0,
                playing: phase == Phase::Playing,
            }),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn startup_paused_card_respects_paused_toggle_and_gets_cover() {
        let (_dir, mut discord) = test_discord_state().await;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = MockPresence::default();
        let now = Instant::now();
        let state = sample_player_state("t1", "Time", Phase::Paused, 1, 30_000, Some(240_000));

        // Issue #1296: with "Show paused Discord status" off, startup shows no card.
        project_at(
            &sink,
            &test_options(false),
            None,
            &state,
            now,
            1000,
            &mut discord,
            None,
            &tx,
        );
        assert!(sink.take().is_empty());
        assert!(!discord.cover_lookup_attempted);

        // Turning "Show paused Discord status" on sends the paused card and requests its cover.
        let opts_on = test_options(true);
        project_at(
            &sink,
            &opts_on,
            None,
            &state,
            now,
            1001,
            &mut discord,
            None,
            &tx,
        );
        assert_eq!(
            sink.take(),
            vec![RecordedPresence::Set {
                details: "Time".into(),
                state: "Pink Floyd • Paused".into(),
                timestamps: None,
                large_image: None,
            }]
        );
        assert!(discord.cover_lookup_attempted);

        // Once the cover resolves, the startup paused card updates with the cover.
        discord.cover = Some("https://covers.example.org/time.jpg".into());
        project_at(
            &sink,
            &opts_on,
            None,
            &state,
            now,
            1002,
            &mut discord,
            None,
            &tx,
        );
        assert_eq!(
            sink.take(),
            vec![RecordedPresence::Set {
                details: "Time".into(),
                state: "Pink Floyd • Paused".into(),
                timestamps: None,
                large_image: Some("https://covers.example.org/time.jpg".into()),
            }]
        );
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
    async fn loop_and_gapless_position_updates_reset_discord_timestamps() {
        let (_dir, mut discord) = test_discord_state().await;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = MockPresence::default();
        let opts = test_options(true);
        let now = Instant::now();

        let state1 = sample_player_state("t1", "Track 1", Phase::Playing, 1, 0, Some(180_000));
        let mut last_state = Some((Box::new(state1.clone()), now));
        project_at(
            &sink,
            &opts,
            None,
            &state1,
            now,
            1000,
            &mut discord,
            None,
            &tx,
        );
        assert_eq!(
            sink.take(),
            vec![RecordedPresence::Set {
                details: "Track 1".into(),
                state: "Pink Floyd".into(),
                timestamps: Some((1000, Some(1180))),
                large_image: None,
            }]
        );

        // Normal progression within 3 seconds of the expected clock does not resend.
        assert!(apply_position_update(
            &mut last_state,
            51_000,
            50_000,
            true,
            now
        ));
        project_at(
            &sink,
            &opts,
            None,
            &last_state.as_ref().unwrap().0,
            now,
            1050,
            &mut discord,
            None,
            &tx,
        );
        assert!(sink.take().is_empty());

        // Repeat-one loop back to 0:00 at t=1180 resets the Discord card's start timestamp.
        assert!(apply_position_update(
            &mut last_state,
            0,
            180_000,
            true,
            now
        ));
        project_at(
            &sink,
            &opts,
            None,
            &last_state.as_ref().unwrap().0,
            now,
            1180,
            &mut discord,
            None,
            &tx,
        );
        assert_eq!(
            sink.take(),
            vec![RecordedPresence::Set {
                details: "Track 1".into(),
                state: "Pink Floyd".into(),
                timestamps: Some((1180, Some(1360))),
                large_image: None,
            }]
        );

        // A correction near the end is still on that clock.
        assert!(apply_position_update(
            &mut last_state,
            180_000,
            360_000,
            true,
            now
        ));
        project_at(
            &sink,
            &opts,
            None,
            &last_state.as_ref().unwrap().0,
            now,
            1360,
            &mut discord,
            None,
            &tx,
        );
        assert!(sink.take().is_empty());

        // Gapless next song arrives with token=2 while carrying Track 1's last anchor:
        // stale anchor is ignored so Track 2 starts cleanly at 0:00.
        let mut state2 =
            sample_player_state("t2", "Track 2", Phase::Playing, 2, 180_000, Some(200_000));
        state2.position = last_state.as_ref().and_then(|(state, _)| state.position);
        last_state = Some((Box::new(state2), now));
        project_at(
            &sink,
            &opts,
            None,
            &last_state.as_ref().unwrap().0,
            now,
            1360,
            &mut discord,
            None,
            &tx,
        );
        assert_eq!(
            sink.take(),
            vec![RecordedPresence::Set {
                details: "Track 2".into(),
                state: "Pink Floyd".into(),
                timestamps: Some((1360, Some(1560))),
                large_image: None,
            }]
        );

        // Track 2's own PlayerPosition at 0:00 confirms the anchor without a redundant resend,
        // and a seek to 60s updates the card immediately.
        assert!(apply_position_update(
            &mut last_state,
            0,
            360_500,
            true,
            now
        ));
        project_at(
            &sink,
            &opts,
            None,
            &last_state.as_ref().unwrap().0,
            now,
            1361,
            &mut discord,
            None,
            &tx,
        );
        assert!(sink.take().is_empty());

        assert!(apply_position_update(
            &mut last_state,
            60_000,
            362_000,
            true,
            now
        ));
        project_at(
            &sink,
            &opts,
            None,
            &last_state.as_ref().unwrap().0,
            now,
            1362,
            &mut discord,
            None,
            &tx,
        );
        assert_eq!(
            sink.take(),
            vec![RecordedPresence::Set {
                details: "Track 2".into(),
                state: "Pink Floyd".into(),
                timestamps: Some((1302, Some(1502))),
                large_image: None,
            }]
        );

        // Radio / unknown duration does not resend on clock drift.
        let radio = sample_player_state("r1", "Radio", Phase::Playing, 3, 0, None);
        project_at(
            &sink,
            &opts,
            None,
            &radio,
            now,
            2000,
            &mut discord,
            None,
            &tx,
        );
        assert_eq!(sink.take().len(), 1);
        project_at(
            &sink,
            &opts,
            None,
            &radio,
            now,
            2015,
            &mut discord,
            None,
            &tx,
        );
        assert!(sink.take().is_empty());
    }

    /// What the card shows after `state` is projected at `now_secs`, when that sends anything.
    fn sent_timestamps(
        sink: &MockPresence,
        discord: &mut DiscordState,
        state: &PlayerState,
        now_secs: i64,
    ) -> Option<(i64, Option<i64>)> {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        project_at(
            sink,
            &test_options(true),
            None,
            state,
            Instant::now(),
            now_secs,
            discord,
            None,
            &tx,
        );
        sink.take().into_iter().find_map(|event| match event {
            RecordedPresence::Set { timestamps, .. } => timestamps,
            RecordedPresence::Clear => None,
        })
    }

    #[tokio::test]
    async fn preloading_the_next_track_leaves_the_playing_ones_card_alone() {
        let (_dir, mut discord) = test_discord_state().await;
        let sink = MockPresence::default();
        let mut state = sample_player_state("t1", "Track 1", Phase::Playing, 1, 0, Some(600_000));
        assert_eq!(
            sent_timestamps(&sink, &mut discord, &state, 1000),
            Some((1000, Some(1600)))
        );

        // Ten seconds before the end the next track is loaded, then queued behind this one.
        for intent in [
            api::Intent::Loading {
                token: 2,
                from_token: Some(1),
            },
            api::Intent::Committed { token: 2 },
        ] {
            state.intent = intent;
            let mut last_state = Some((Box::new(state.clone()), Instant::now()));
            assert!(apply_position_update(
                &mut last_state,
                591_000,
                591_000,
                true,
                Instant::now()
            ));
            state = *last_state.expect("a state").0;
            assert_eq!(sent_timestamps(&sink, &mut discord, &state, 1591), None);
        }
    }

    #[tokio::test]
    async fn a_republished_state_keeps_the_card_where_its_older_anchor_puts_it() {
        let (_dir, mut discord) = test_discord_state().await;
        let sink = MockPresence::default();
        let mut state = sample_player_state("t1", "Track 1", Phase::Playing, 1, 0, Some(600_000));
        let first = sent_timestamps(&sink, &mut discord, &state, 1000);
        assert_eq!(first, Some((1000, Some(1600))));
        // A volume change nine seconds later republishes the same anchor.
        state.volume = 0.3;
        state.now_ms = 9_000;
        assert_eq!(sent_timestamps(&sink, &mut discord, &state, 1009), None);
    }

    #[tokio::test]
    async fn a_stream_still_loading_is_not_shown_as_paused() {
        let (_dir, mut discord) = test_discord_state().await;
        let sink = MockPresence::default();
        let mut state = sample_player_state("t1", "Track 1", Phase::Idle, 1, 0, Some(600_000));
        state.intent = api::Intent::Loading {
            token: 1,
            from_token: None,
        };
        for phase in [Phase::Idle, Phase::Paused] {
            state.phase = phase;
            assert_eq!(sent_timestamps(&sink, &mut discord, &state, 1000), None);
            assert!(!discord.last_enabled, "nothing was sent for it");
        }

        state.phase = Phase::Playing;
        state.intent = api::Intent::Committed { token: 1 };
        assert_eq!(
            sent_timestamps(&sink, &mut discord, &state, 1002),
            Some((1002, Some(1602)))
        );
    }

    #[tokio::test]
    async fn hiding_remote_playback_keeps_spotify_on_this_computer() {
        let sink = MockPresence::default();
        let mut state = sample_player_state("t1", "Track 1", Phase::Playing, 1, 0, Some(600_000));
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
    async fn the_album_artist_name_falls_back_to_the_tracks_artist() {
        let (_dir, mut discord) = test_discord_state().await;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = MockPresence::default();
        let state = sample_player_state("t1", "Track 1", Phase::Playing, 1, 0, Some(600_000));
        let options = PresenceOptions {
            name_template: config::DiscordNameTemplate::AlbumArtist,
            ..test_options(true)
        };
        for (album_artist, name) in [(None, "Pink Floyd"), (Some("Various"), "Various")] {
            let send = |discord: &mut DiscordState| {
                let now = Instant::now();
                project_at(&sink, &options, None, &state, now, 1000, discord, None, &tx)
            };
            send(&mut discord);
            discord.album_artist = album_artist.map(String::from);
            send(&mut discord);
            let card = sink.card.lock().expect("lock");
            assert!(card.contains(&format!("name: Some({name:?})")), "{card}");
        }
    }

    #[tokio::test]
    async fn hiding_song_details_keeps_the_song_off_the_whole_card() {
        let (_dir, mut discord) = test_discord_state().await;
        let sink = MockPresence::default();
        let mut state = sample_player_state("t1", "Track 1", Phase::Playing, 1, 0, Some(600_000));
        state.track.as_mut().expect("a track").uid = "ytmusic:dQw4w9WgXcQ".into();
        let mut send = |discord: &mut DiscordState, phase, hide_details| {
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            state.phase = phase;
            project_at(
                &sink,
                &PresenceOptions {
                    hide_details,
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
            std::mem::take(&mut *sink.card.lock().expect("lock"))
        };
        // A new song drops what was looked up for the last one, so the lookups land after it.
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
    async fn the_listen_link_follows_the_queue_while_a_song_plays() {
        use crate::session::tests::{StubLibrary, wav_factory};

        let sources = Arc::new(youtube("SAPISID=abc", false));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_factory(
            Arc::new(StubLibrary),
            player,
            crate::PlaybackServices {
                sources: sources.clone(),
                ..Default::default()
            },
            Arc::new(|_| Some(wav_factory(6))),
        );
        let (_dir, mut discord) = test_discord_state().await;
        let (_sources_tx, sources_rx) = watch::channel(sources);
        discord.sources = sources_rx;
        let (tx, mut found) = tokio::sync::mpsc::unbounded_channel();
        // Its own cover only, so nothing is looked up online.
        let options = PresenceOptions {
            upload_cover: true,
            own_cover_only: true,
            ..test_options(true)
        };
        for (mode, added, linked) in [
            (api::QueueMode::Replace, &["ytm-a", "ytm-b"][..], 2),
            (api::QueueMode::Append, &["ytm-c"][..], 3),
        ] {
            session
                .set_queue(api::SetQueueRequest {
                    mode,
                    context: api::QueueContext::Tracks {
                        keys: added.iter().map(ToString::to_string).collect(),
                    },
                    start_index: None,
                    shuffle: None,
                })
                .await
                .expect("queue");
            project_at(
                &MockPresence::default(),
                &options,
                Some(config::MusicService::YtMusic),
                &session.state(),
                Instant::now(),
                1000,
                &mut discord,
                Some(&session),
                &tx,
            );
            let keys = loop {
                if let (_, Found::Listen(listen)) = found.recv().await.expect("a lookup") {
                    break listen.expect("a link").1;
                }
            };
            assert_eq!(keys, ["ytm-a", "ytm-b", "ytm-c"][..linked]);
        }
    }

    #[tokio::test]
    async fn playback_speed_scales_the_cards_clock() {
        let (_dir, mut discord) = test_discord_state().await;
        let sink = MockPresence::default();
        let mut state = sample_player_state("t1", "Track 1", Phase::Playing, 1, 0, Some(600_000));
        sent_timestamps(&sink, &mut discord, &state, 1000);

        // Doubled at the very start, only the end moves.
        state.speed = 2.0;
        let doubled = sent_timestamps(&sink, &mut discord, &state, 1000);
        assert_eq!(doubled, Some((1000, Some(1300))));

        // A minute later two minutes were heard, which is where the card already is.
        state.position = Some(api::PositionAnchor {
            ms: 100_000,
            at_ms: 50_000,
            playing: true,
        });
        state.now_ms = 60_000;
        assert!(interpolated_ms(&state, Instant::now()).abs_diff(120_000) < 500);
        assert_eq!(sent_timestamps(&sink, &mut discord, &state, 1060), None);

        // An integration plays at its own speed.
        state.external = Some(api::ExternalPlayback::default());
        assert!(interpolated_ms(&state, Instant::now()).abs_diff(110_000) < 500);
    }

    #[tokio::test]
    async fn own_cover_only_and_multiple_custom_upload_sites_save_and_show_under_upload() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("own-cover.db"))
            .await
            .expect("db");
        let config = Arc::new(crate::config_service::ConfigService::new(
            database.clone(),
            dir.path().join("settings.toml"),
            config::Settings::default(),
        ));
        let credentials = CredentialStore::load(&database).await.expect("credentials");
        let pause = PresencePause::load(&database).await.expect("pause");
        let service = IntegrationService::new(config.clone(), credentials, pause);

        let info = service
            .set_settings(
                DISCORD,
                vec![
                    answer(UPLOAD_COVER, "true"),
                    answer(OWN_COVER_ONLY, "true"),
                    answer(
                        COVER_SERVER,
                        "https://a.example/upload, https://b.example/upload",
                    ),
                ],
            )
            .await
            .expect("save valid multiple custom sites");

        let own = info
            .fields
            .iter()
            .find(|f| f.key == OWN_COVER_ONLY)
            .expect("own_cover_only field");
        assert_eq!(own.value.as_deref(), Some("true"));
        assert_eq!(own.show_when, Some(FieldValue::new(UPLOAD_COVER, "true")));

        let custom = info
            .fields
            .iter()
            .find(|f| f.key == COVER_SERVER)
            .expect("cover_server field");
        assert_eq!(
            custom.show_when,
            Some(FieldValue::new(UPLOAD_COVER, "true"))
        );
        assert_eq!(
            config
                .snapshot()
                .await
                .integrations
                .discord_presence_cover_server,
            "https://a.example/upload, https://b.example/upload"
        );
        assert!(
            config
                .snapshot()
                .await
                .integrations
                .discord_presence_own_cover_only
        );

        let bad = service
            .set_settings(
                DISCORD,
                vec![answer(COVER_SERVER, "https://a.example/upload, not-a-url")],
            )
            .await;
        assert!(bad.is_err());
    }
}
