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

fn interpolated_ms(state: &PlayerState, received: Instant) -> u64 {
    let Some(anchor) = state.position else {
        return 0;
    };
    if !anchor.playing {
        return anchor.ms;
    }
    anchor.ms + received.elapsed().as_millis() as u64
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
    was_playing: bool,
    last_enabled: bool,
    last_source: Option<String>,
    last_signature: String,
    cover: Option<String>,
    artist_photo: Option<String>,
    cover_sent: bool,
    cover_song_key: String,
    cover_lookup_attempted: bool,
    cover_task: Option<tokio::task::JoinHandle<()>>,
    /// The song and what follows it, when the active source can put them in a link.
    listen: Option<Listen>,
    listen_shown: bool,
    db: db::Db,
    sources: watch::Receiver<Arc<server::sources::Sources>>,
    /// Fetches a server track's cover (signed, within the source's hosts) for upload.
    artwork: Arc<crate::ArtworkService>,
}

type Listen = (config::MusicService, Vec<String>);

/// What a lookup for the playing song came back with.
enum Found {
    Cover {
        cover: Option<String>,
        artist_photo: Option<String>,
    },
    Listen(Option<Listen>),
}

impl DiscordState {
    fn cancel_cover_lookup(&mut self) {
        if let Some(task) = self.cover_task.take() {
            task.abort();
        }
    }
}

/// A Subsonic track's own `getCoverArt` image, fetched with the server's
/// credentials and put on a public host, since Discord cannot reach a private
/// server and must not see a signed URL.
async fn uploaded_server_cover(
    artwork: &crate::ArtworkService,
    sources: &server::sources::Sources,
    track: &reader::Track,
    cover_server: Option<&str>,
) -> Option<String> {
    let cover = reader::CoverRef::for_track(track);
    if !needs_server_fetch(&cover) {
        return None;
    }
    let server = sources.server.as_ref();
    let cover_key = format!(
        "{}|{cover:?}",
        server.map_or("", |server| server.url.as_str())
    );
    match artwork.fetch_cover(server, cover, false).await {
        Ok(payload) => {
            discord_presence::cover_upload::uploaded_cover_url_for_bytes_with_server(
                &cover_key,
                payload.bytes,
                cover_server,
            )
            .await
        }
        Err(error) => {
            tracing::debug!(%error, "server cover unavailable for Discord");
            None
        }
    }
}

/// Only a Subsonic cover needs fetching with the server's credentials; a public
/// URL (Spotify, SoundCloud...) is left to the MusicBrainz/iTunes path. The ref
/// carries ids, never a signed URL, so it is safe to use as a cache key.
fn needs_server_fetch(cover: &reader::CoverRef) -> bool {
    matches!(cover, reader::CoverRef::SubsonicItem { .. })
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
        let mut discord = DiscordState {
            last_title: String::new(),
            was_playing: false,
            last_enabled: false,
            last_source: None,
            last_signature: String::new(),
            cover: None,
            artist_photo: None,
            cover_sent: false,
            cover_song_key: String::new(),
            cover_lookup_attempted: false,
            cover_task: None,
            listen: None,
            listen_shown: false,
            db,
            sources: sources.clone(),
            artwork,
        };
        let mut last_state: Option<(Box<PlayerState>, Instant)> = None;
        let mut keepalive = tokio::time::interval(Duration::from_secs(DISCORD_TICK_SECS));
        keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut pause_open = true;
        let mut config_open = true;

        loop {
            tokio::select! {
                state = next_state(&mut events) => {
                    let Some(state) = state else { break };
                    let Some(state) = state else { continue };
                    let received = Instant::now();
                    let service = sources.borrow().active_service();
                    let options = PresenceOptions::of(&config.borrow(), &paused);
                    if !present(&mut presence, options, service, &state, received, &mut discord, &session, &cover_tx) {
                        break;
                    }
                    last_state = Some((state, received));
                }
                resolved = cover_rx.recv() => {
                    let Some((song_key, found)) = resolved else { break };
                    if song_key == discord.cover_song_key {
                        match found {
                            Found::Cover { cover, artist_photo } => {
                                discord.cover_task.take();
                                discord.cover = cover;
                                discord.artist_photo = artist_photo;
                                discord.cover_sent = false;
                            }
                            Found::Listen(listen) => discord.listen = listen,
                        }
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
    "https://raw.githubusercontent.com/Kopuz-org/kopuz/master/assets/logo.png";

fn format_activity_name(
    template: config::DiscordNameTemplate,
    show_source: bool,
    provider_name: &str,
    title: &str,
    artist: &str,
    hide_details: bool,
) -> Option<String> {
    use config::DiscordNameTemplate as T;
    if hide_details {
        return Some(match template {
            T::Music => "Music".to_string(),
            T::Provider => provider_name.to_string(),
            _ if show_source => format!("Kopuz - on {provider_name}"),
            _ => "Kopuz".to_string(),
        });
    }
    match template {
        T::Kopuz => show_source.then(|| format!("Kopuz - on {provider_name}")),
        T::Provider => Some(provider_name.to_string()),
        T::Music => Some("Music".to_string()),
        T::TrackTitle => (!title.trim().is_empty()).then(|| title.to_string()),
        T::Artist | T::AlbumArtist => (!artist.trim().is_empty()).then(|| artist.to_string()),
        T::ArtistTitle => match (artist.trim().is_empty(), title.trim().is_empty()) {
            (false, false) => Some(format!("{artist} - {title}")),
            (true, false) => Some(title.to_string()),
            (false, true) => Some(artist.to_string()),
            (true, true) => None,
        },
    }
}

fn provider_link(
    track_uid: &str,
    service: Option<config::MusicService>,
) -> Option<(String, String)> {
    let service = service?;
    let (_, item_id) = track_uid.split_once(':')?;
    let item_id = item_id.trim();
    if item_id.is_empty() {
        return None;
    }
    match service {
        config::MusicService::Spotify => Some((
            "Open on Spotify".to_string(),
            format!("https://open.spotify.com/track/{item_id}"),
        )),
        config::MusicService::YtMusic => Some((
            "Open on YouTube Music".to_string(),
            format!("https://music.youtube.com/watch?v={item_id}"),
        )),
        config::MusicService::AppleMusic => Some((
            "Open on Apple Music".to_string(),
            format!("https://music.apple.com/song/{item_id}"),
        )),
        _ => None,
    }
}

fn small_badge_asset(
    badge: config::DiscordSmallBadge,
    service: Option<config::MusicService>,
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
        B::ProviderIcon => {
            let label = service
                .map_or("Local", |service| service.display_name())
                .to_string();
            (Some(KOPUZ_ICON_URL.to_string()), Some(label))
        }
        B::ArtistPhoto => match artist_photo {
            Some(url) => (
                Some(url.to_string()),
                (!artist.trim().is_empty()).then(|| artist.to_string()),
            ),
            None => (None, None),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn project(
    presence: &discord_presence::Presence,
    options: &PresenceOptions,
    service: Option<config::MusicService>,
    state: &PlayerState,
    received: Instant,
    discord: &mut DiscordState,
    session: &SessionHandle,
    cover_tx: &tokio::sync::mpsc::UnboundedSender<(String, Found)>,
) {
    let suppressed_remote = options.hide_remote && state.external.is_some();
    let enabled = options.enabled && !suppressed_remote;
    let paused_enabled = options.paused;
    let provider_name = service.map_or("Local", |service| service.display_name());
    let source_name = options.source.then(|| provider_name.to_string());
    let playing = state.phase == Phase::Playing;
    let track = state.track.as_ref();
    let title = track.map(|t| t.title.clone()).unwrap_or_default();
    let artist = track.map(|t| t.artist.clone()).unwrap_or_default();
    let album = track.map(|t| t.album.clone()).unwrap_or_default();
    let track_uid = track.map(|t| t.uid.as_str()).unwrap_or_default();
    // The source and the track's own key too, so a same-named song from another server, or a
    // source switch mid-lookup, looks its cover up again.
    let source_key = discord.sources.borrow().active.as_str().to_string();
    let track_key = track.map_or("", |t| t.key.as_str());
    let song_key = format!(
        "{source_key}|{track_key}|{title}|{artist}|{album}|{}",
        options.cover_server
    );
    if song_key != discord.cover_song_key {
        discord.cancel_cover_lookup();
        discord.cover_song_key = song_key.clone();
        discord.cover_lookup_attempted = false;
        discord.cover = None;
        discord.artist_photo = None;
        discord.cover_sent = false;
        discord.listen = None;
    }
    if !enabled {
        discord.cancel_cover_lookup();
        discord.cover_lookup_attempted = false;
    }
    let duration_secs = track
        .and_then(|t| t.duration_ms)
        .map(|ms| ms / 1000)
        .unwrap_or(u64::MAX);
    let progress_secs = if duration_secs == u64::MAX {
        0
    } else {
        interpolated_ms(state, received) / 1000
    };
    let listen_url = discord
        .listen
        .as_ref()
        .filter(|_| options.listen_button && !options.hide_details)
        .and_then(|(service, keys)| {
            crate::listen_link::ListenLink::url(
                *service,
                crate::listen_link::At::now(progress_secs, playing),
                keys.iter().map(String::as_str),
            )
        });
    let provider_button = (options.provider_links && !options.hide_details)
        .then(|| provider_link(track_uid, service))
        .flatten();

    let activity_name = format_activity_name(
        options.name_template,
        options.source,
        provider_name,
        &title,
        &artist,
        options.hide_details,
    );
    let (small_image, small_text) = small_badge_asset(
        options.small_badge,
        service,
        &artist,
        discord.artist_photo.as_deref(),
        options.hide_details,
    );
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

    let mut owned_buttons: Vec<(String, String)> = Vec::new();
    if let Some(url) = listen_url.as_ref() {
        owned_buttons.push(("Listen on Kopuz".to_string(), url.clone()));
    }
    if let Some((label, url)) = provider_button {
        owned_buttons.push((label, url));
    }

    let signature = format!(
        "{enabled}|{playing}|{details}|{base_state}|{activity_name:?}|{large_image:?}|{large_text:?}|{small_image:?}|{small_text:?}|{owned_buttons:?}"
    );
    let payload_changed = signature != discord.last_signature;

    if playing {
        if enabled && !options.hide_details && !title.is_empty() && !discord.cover_lookup_attempted
        {
            discord.cover_lookup_attempted = true;
            let tx = cover_tx.clone();
            let (artist_c, album_c) = (artist.clone(), album.clone());
            let session = session.clone();
            let key = track.map(|t| t.key.clone()).unwrap_or_default();
            let upload_cover = options.upload_cover;
            let cover_server =
                (!options.cover_server.trim().is_empty()).then(|| options.cover_server.clone());
            let (db, sources) = (discord.db.clone(), discord.sources.borrow().clone());
            let artwork = discord.artwork.clone();
            discord.cover_task = Some(tokio::spawn(async move {
                let mirror = session.queue_mirror().await;
                let listen = listen_queue(db.clone(), &sources, &mirror, &key);
                let _ = tx.send((song_key.clone(), Found::Listen(listen)));
                let track = mirror
                    .tracks
                    .into_iter()
                    .find(|track| track.id.key() == key);
                let local_path = track
                    .as_ref()
                    .and_then(|track| track.id.local_path())
                    .map(std::path::Path::to_path_buf);
                let resolved = match track
                    .as_ref()
                    .and_then(discord_presence::cover_art::source_cover_art_url)
                {
                    Some(url) => Some(url),
                    None if session.offline().offline_mode() => None,
                    None => {
                        let mbid = track
                            .as_ref()
                            .and_then(|track| track.musicbrainz_release_id.clone());
                        let found = discord_presence::cover_art::resolve_cover_art_url_cached(
                            mbid.as_deref(),
                            &artist_c,
                            &album_c,
                        )
                        .await;
                        match (found, local_path) {
                            (Some(url), _) => Some(url),
                            (None, Some(path)) if upload_cover => {
                                discord_presence::cover_upload::uploaded_cover_url_with_server(
                                    &path,
                                    cover_server.as_deref(),
                                )
                                .await
                            }
                            (None, None) if upload_cover => match track.as_ref() {
                                Some(track) => {
                                    uploaded_server_cover(
                                        &artwork,
                                        &sources,
                                        track,
                                        cover_server.as_deref(),
                                    )
                                    .await
                                }
                                None => None,
                            },
                            (None, _) => None,
                        }
                    }
                };
                let artist_photo = db
                    .artist_images()
                    .await
                    .ok()
                    .and_then(|(_, source_images)| {
                        let key = artist_c.trim().to_lowercase();
                        source_images
                            .into_iter()
                            .find_map(|((_, name), image_ref)| {
                                if name.trim().to_lowercase() != key {
                                    return None;
                                }
                                match image_ref {
                                    reader::ArtistImageRef::Remote(url)
                                        if url.starts_with("https://") =>
                                    {
                                        Some(url)
                                    }
                                    _ => None,
                                }
                            })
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
        if enabled {
            let song_changed = title != discord.last_title;
            let resumed = !discord.was_playing;
            let toggled_on = !discord.last_enabled;
            let cover_just_resolved = discord.cover.is_some() && !discord.cover_sent;
            if song_changed || resumed || toggled_on || cover_just_resolved || payload_changed {
                discord.last_title = title.clone();
                discord.last_source = source_name.clone();
                discord.listen_shown = listen_url.is_some();
                discord.last_signature = signature;
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let start_time = now - progress_secs as i64;
                let timestamps = if duration_secs == u64::MAX {
                    (start_time, None)
                } else {
                    (start_time, Some(start_time + duration_secs as i64))
                };
                let buttons: Vec<(&str, &str)> = owned_buttons
                    .iter()
                    .map(|(l, u)| (l.as_str(), u.as_str()))
                    .collect();
                let _ = presence.set_activity(discord_presence::ActivityUpdate {
                    details: &details,
                    state: &base_state,
                    name: activity_name.as_deref(),
                    timestamps: Some(timestamps),
                    large_image,
                    large_text,
                    small_image: small_image.as_deref(),
                    small_text: small_text.as_deref(),
                    buttons,
                });
                if discord.cover.is_some() {
                    discord.cover_sent = true;
                }
            }
        } else if discord.last_enabled {
            discord.last_signature.clear();
            let _ = presence.clear_activity();
        }
    } else if discord.was_playing {
        if enabled && paused_enabled {
            discord.last_source = source_name.clone();
            discord.listen_shown = listen_url.is_some();
            discord.last_signature = signature;
            let paused_state = format!("{base_state} • Paused");
            let buttons: Vec<(&str, &str)> = owned_buttons
                .iter()
                .map(|(l, u)| (l.as_str(), u.as_str()))
                .collect();
            let _ = presence.set_activity(discord_presence::ActivityUpdate {
                details: &details,
                state: &paused_state,
                name: activity_name.as_deref(),
                timestamps: None,
                large_image,
                large_text,
                small_image: small_image.as_deref(),
                small_text: small_text.as_deref(),
                buttons,
            });
        } else if discord.last_enabled || !paused_enabled {
            discord.last_signature.clear();
            let _ = presence.clear_activity();
        }
    } else if !enabled && discord.last_enabled {
        discord.last_signature.clear();
        let _ = presence.clear_activity();
    } else if enabled
        && (!discord.last_enabled || (payload_changed && paused_enabled))
        && !title.is_empty()
    {
        discord.last_source = source_name.clone();
        discord.listen_shown = listen_url.is_some();
        discord.last_signature = signature;
        let paused_state = format!("{base_state} • Paused");
        let buttons: Vec<(&str, &str)> = owned_buttons
            .iter()
            .map(|(l, u)| (l.as_str(), u.as_str()))
            .collect();
        let _ = presence.set_activity(discord_presence::ActivityUpdate {
            details: &details,
            state: &paused_state,
            name: activity_name.as_deref(),
            timestamps: None,
            large_image,
            large_text,
            small_image: small_image.as_deref(),
            small_text: small_text.as_deref(),
            buttons,
        });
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
        choice_option(
            config::DiscordNameTemplate::Music.value_str(),
            "discord_name_music",
        ),
        choice_option(
            config::DiscordNameTemplate::TrackTitle.value_str(),
            "discord_name_track_title",
        ),
        choice_option(
            config::DiscordNameTemplate::Artist.value_str(),
            "discord_name_artist",
        ),
        choice_option(
            config::DiscordNameTemplate::AlbumArtist.value_str(),
            "discord_name_album_artist",
        ),
        choice_option(
            config::DiscordNameTemplate::ArtistTitle.value_str(),
            "discord_name_artist_title",
        ),
    ];
    let badge_options = vec![
        choice_option(
            config::DiscordSmallBadge::Off.value_str(),
            "discord_badge_off",
        ),
        choice_option(
            config::DiscordSmallBadge::ProviderIcon.value_str(),
            "discord_badge_provider",
        ),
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
                config_key: Some("discord_presence_cover_server".to_string()),
                help: Some(Text::key("discord_presence_cover_server_help")),
                ..text_field(
                    COVER_SERVER,
                    Text::key("discord_presence_cover_server"),
                    "discord_presence_cover_server_placeholder",
                    FieldKind::Url,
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
                if let Some(url) = value_of(&values, COVER_SERVER).map(str::trim)
                    && !url.is_empty()
                    && reqwest::Url::parse(url)
                        .ok()
                        .filter(|parsed| {
                            matches!(parsed.scheme(), "http" | "https")
                                && parsed.host_str().is_some()
                        })
                        .is_none()
                {
                    return Err(ApiError::invalid_input(
                        "cover server must be an http:// or https:// URL",
                    ));
                }
                self.config
                    .mutate_state(&PRESENCE_KEYS, move |config| {
                        apply_presence(&values, config)
                    })
                    .await?;
            }
        } else {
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
const PRESENCE_KEYS: [config::SettingKey; 11] = [
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresence),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceSource),
    config::SettingKey::Integrations(config::IntegrationsKey::DiscordPresenceUploadCover),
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
    webbrowser::open(&url).map_err(|error| {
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
    fn only_subsonic_covers_are_fetched_for_discord() {
        use reader::CoverRef;
        assert!(needs_server_fetch(&CoverRef::SubsonicItem {
            item_id: "al-1".into()
        }));
        assert!(!needs_server_fetch(&CoverRef::JellyfinItem {
            item_id: "abc".into(),
            tag: None
        }));
        assert!(!needs_server_fetch(&CoverRef::EmbeddedUrl(
            "https://i.scdn.co/image/abc".into()
        )));
        assert!(!needs_server_fetch(&CoverRef::Local("/music/a.jpg".into())));
        assert!(!needs_server_fetch(&CoverRef::None));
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
    fn discord_activity_name_templates_and_provider_links_format_correctly() {
        use config::DiscordNameTemplate as T;
        assert_eq!(
            format_activity_name(T::Kopuz, true, "Spotify", "Time", "Pink Floyd", false).as_deref(),
            Some("Kopuz - on Spotify")
        );
        assert_eq!(
            format_activity_name(T::Provider, true, "Spotify", "Time", "Pink Floyd", false)
                .as_deref(),
            Some("Spotify")
        );
        assert_eq!(
            format_activity_name(T::Music, true, "Spotify", "Time", "Pink Floyd", false).as_deref(),
            Some("Music")
        );
        assert_eq!(
            format_activity_name(T::TrackTitle, true, "Spotify", "Time", "Pink Floyd", false)
                .as_deref(),
            Some("Time")
        );
        assert_eq!(
            format_activity_name(T::Artist, true, "Spotify", "Time", "Pink Floyd", false)
                .as_deref(),
            Some("Pink Floyd")
        );
        assert_eq!(
            format_activity_name(T::ArtistTitle, true, "Spotify", "Time", "Pink Floyd", false)
                .as_deref(),
            Some("Pink Floyd - Time")
        );
        assert_eq!(
            format_activity_name(T::ArtistTitle, false, "Spotify", "Time", "Pink Floyd", true)
                .as_deref(),
            Some("Kopuz")
        );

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
    }
}
