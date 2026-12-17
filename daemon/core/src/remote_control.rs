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
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use api::{
    ApiError, ExternalDevice, LoopMode, PlayerCommand, QueueContext, QueueMode, SetQueueRequest,
};
use config::MusicService;
use reader::Track;
use server::jellyfin::{
    JellyfinClient, JellyfinGeneralCommand, JellyfinPlayCommand, JellyfinPlaystateCommand,
    JellyfinRemoteCommand, RemoteSession,
};
use server::subsonic::{SubsonicClient, SubsonicJukeboxPlaylist};
use tokio::sync::watch;

use crate::external::{ExternalDeviceController, ExternalPlayer, ExternalReport};
use crate::library::LibraryService;
use crate::session::SessionHandle;

const REMOTE_POLL: Duration = Duration::from_secs(2);
const SUBSONIC_JUKEBOX_ID: &str = "jukebox";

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

    fn restart_poll(self: &Arc<Self>, run: bool) {
        let previous = self.with_state(|state| state.poll.take());
        if let Some(task) = previous {
            task.abort();
        }
        if !run {
            return;
        }
        let sink = self.clone();
        let handle = tokio::spawn(async move { sink.poll_session().await });
        self.with_state(|state| state.poll = Some(handle));
    }

    async fn forward_playstate(&self, command: &'static str) -> Result<(), ApiError> {
        let session_id = self.require_selected()?;
        let client = self.require_client()?;
        let generation = self.with_state(|state| state.generation);
        client
            .send_playstate(&session_id, command, None)
            .await
            .map_err(crate::sources::source_error)?;
        if let Some(sink) = self.arc() {
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(250)).await;
                if sink.with_state(|state| state.generation) != generation {
                    return;
                }
                match client.session_by_id(&session_id).await {
                    Ok(Some(remote)) => {
                        if sink.with_state(|state| state.generation) != generation {
                            return;
                        }
                        let report = jellyfin_report(&sink.session.sources(), &remote, false);
                        if let Some(track) = report.track.as_ref() {
                            let key = track.id.key().into_owned();
                            sink.with_state(|state| state.playing_key = Some(key));
                        }
                        sink.session.report_external(report);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        tracing::debug!(%error, command, "Jellyfin refresh after transport failed");
                    }
                }
            });
        }
        Ok(())
    }

    async fn poll_session(self: Arc<Self>) {
        let mut was_playing = false;
        let mut last_position_ms = 0u64;
        let mut last_duration_ms = 0u64;
        loop {
            tokio::time::sleep(REMOTE_POLL).await;
            let Some(session_id) = self.with_state(|state| state.selected.clone()) else {
                return;
            };
            let generation = self.with_state(|state| state.generation);
            let Some(client) = self.client() else {
                if self.with_state(|state| state.generation) != generation {
                    return;
                }
                self.with_state(|state| {
                    state.selected = None;
                    state.playing_key = None;
                });
                self.session.detach_external();
                return;
            };
            let remote = match client.session_by_id(&session_id).await {
                Ok(Some(remote)) => remote,
                Ok(None) => {
                    if self.with_state(|state| state.generation) != generation {
                        return;
                    }
                    self.with_state(|state| {
                        state.selected = None;
                        state.playing_key = None;
                    });
                    self.session.detach_external();
                    return;
                }
                Err(error) => {
                    tracing::debug!(%error, "Jellyfin remote session poll failed");
                    continue;
                }
            };
            if self.with_state(|state| state.generation) != generation {
                continue;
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
            if let Some(track) = report.track.as_ref() {
                let key = track.id.key().into_owned();
                self.with_state(|state| state.playing_key = Some(key));
            } else {
                self.with_state(|state| state.playing_key = None);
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
            })
            .collect())
    }

    async fn select_device(&self, device_id: Option<String>) -> Result<(), ApiError> {
        let sink = self
            .arc()
            .ok_or_else(|| ApiError::internal("Jellyfin remote sink is no longer available"))?;
        let Some(session_id) = device_id else {
            let generation = self.with_state(|state| state.generation);
            // Stopped while it is still selected: once let go, nothing can reach it.
            if let Err(error) = ExternalPlayer::stop(self).await {
                tracing::debug!(%error, "could not stop the Jellyfin device being let go");
            }
            let current = self.with_state(|state| {
                let current = state.generation == generation;
                if current {
                    state.selected = None;
                    state.playing_key = None;
                }
                current
            });
            if !current {
                return Ok(());
            }
            sink.restart_poll(false);
            self.session.detach_external();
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

        self.with_state(|state| {
            state.selected = Some(session_id.clone());
            state.generation = state.generation.wrapping_add(1);
            state.playing_key = None;
        });
        self.session.attach_external(sink.clone());

        match client.session_by_id(&session_id).await {
            Ok(Some(remote)) => {
                if remote.now_playing_item.is_some() {
                    let report = jellyfin_report(&self.session.sources(), &remote, false);
                    if let Some(track) = report.track.as_ref() {
                        let key = track.id.key().into_owned();
                        self.with_state(|state| state.playing_key = Some(key));
                    }
                    self.session.report_external(report);
                } else if let Some(item_id) = local_track_id
                    && let Err(error) = client.send_play(&session_id, &[item_id], "PlayNow").await
                {
                    tracing::warn!(%error, %session_id, "could not start playback on the selected Jellyfin device");
                }
            }
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%error, %session_id, "could not read the selected Jellyfin device");
            }
        }

        sink.restart_poll(true);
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
        let session_id = self.require_selected()?;
        let client = self.require_client()?;
        client
            .send_play(&session_id, std::slice::from_ref(&key), "PlayNow")
            .await
            .map_err(crate::sources::source_error)?;
        self.with_state(|state| state.playing_key = Some(key));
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
        let percent = (volume.clamp(0.0, 1.0) * 100.0).round() as u8;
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
        self.forward_playstate("NextTrack").await
    }

    async fn previous(&self) -> Result<(), ApiError> {
        self.forward_playstate("PreviousTrack").await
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

/// Keeps a Jellyfin `/socket` WebSocket alive whenever Jellyfin is the active
/// online source so phone/web Jellyfin clients can cast to and control Kopuz.
pub fn spawn_jellyfin_remote(
    session: &SessionHandle,
    library: Arc<LibraryService>,
    mut sources: watch::Receiver<Arc<server::sources::Sources>>,
) -> tokio::task::JoinHandle<()> {
    let session = session.clone();
    let offline = session.offline().clone();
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
                if sources.changed().await.is_err() {
                    return;
                }
                continue;
            };

            if let Err(error) = client.report_capabilities().await {
                tracing::debug!(%error, "could not report Jellyfin remote capabilities");
            }

            let session_ref = session.clone();
            let library_ref = library.clone();
            let socket_result = tokio::select! {
                res = client.run_remote_socket(|cmd| {
                    let session = session_ref.clone();
                    let library = library_ref.clone();
                    let client = &client;
                    async move {
                        apply_jellyfin_command(&session, &library, client, cmd).await;
                    }
                }) => Some(res),
                changed = sources.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    None
                }
            };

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
                    }
                    backoff = (backoff * 2).min(Duration::from_secs(30));
                }
            }
        }
    })
}

async fn apply_jellyfin_command(
    session: &SessionHandle,
    library: &LibraryService,
    client: &JellyfinClient,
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
                let request = SetQueueRequest {
                    mode: QueueMode::Replace,
                    context: QueueContext::TrackRadio {
                        key: item_ids[0].clone(),
                    },
                    start_index: None,
                    shuffle: None,
                };
                if let Err(error) = session.set_queue(request).await {
                    tracing::warn!(%error, "remote Instant Mix command failed");
                }
                return;
            }
            // Fetch metadata for any items that have not been synced locally yet
            // so remote cast works even for freshly added server tracks.
            let mut fetched = Vec::new();
            for id in item_ids.iter() {
                match client.get_item(id).await {
                    Ok(item) => fetched.push(server::jellyfin::item_to_track(item)),
                    Err(error) => {
                        tracing::debug!(%error, %id, "remote metadata fetch failed");
                    }
                }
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
                // PlayInstantMix returned above; this arm only serves PlayNow.
            };
            let request = SetQueueRequest {
                mode,
                context: QueueContext::Tracks { keys: item_ids },
                start_index: index,
                shuffle,
            };
            match session.set_queue(request).await {
                Ok(_) => {
                    if let Some(ticks) = start_position_ticks.filter(|ticks| *ticks > 0)
                        && mode == QueueMode::Replace
                        && let Err(error) = session
                            .player_command(PlayerCommand::Seek {
                                position_ms: ticks / 10_000,
                            })
                            .await
                    {
                        tracing::warn!(%error, "remote seek after play failed");
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "remote play command failed");
                }
            }
        }
        JellyfinRemoteCommand::Playstate {
            command,
            seek_position_ticks,
        } => {
            if let Some(cmd) = map_playstate(command, seek_position_ticks)
                && let Err(error) = session.player_command(cmd).await
            {
                tracing::warn!(%error, "remote playstate command failed");
            }
        }
        JellyfinRemoteCommand::General(cmd) => {
            let state = session.state();
            if let Some(player_cmd) = map_general(cmd, state.volume, state.muted)
                && let Err(error) = session.player_command(player_cmd).await
            {
                tracing::warn!(%error, "remote general command failed");
            }
        }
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

    fn restart_poll(self: &Arc<Self>, run: bool) {
        let previous = self.with_state(|state| state.poll.take());
        if let Some(task) = previous {
            task.abort();
        }
        if !run {
            return;
        }
        let sink = self.clone();
        let handle = tokio::spawn(async move { sink.poll_jukebox().await });
        self.with_state(|state| state.poll = Some(handle));
    }

    async fn poll_jukebox(self: Arc<Self>) {
        let mut was_playing = false;
        let mut last_position_ms = 0u64;
        let mut last_duration_ms = 0u64;
        loop {
            tokio::time::sleep(REMOTE_POLL).await;
            if !self.with_state(|state| state.selected) {
                return;
            }
            let generation = self.with_state(|state| state.generation);
            let Some((service, client)) = self.client() else {
                if self.with_state(|state| state.generation) != generation {
                    return;
                }
                self.with_state(|state| {
                    state.selected = false;
                    state.playing_key = None;
                });
                self.session.detach_external();
                return;
            };
            let playlist = match client.jukebox_get().await {
                Ok(playlist) => playlist,
                Err(error) => {
                    tracing::debug!(%error, "Subsonic jukebox poll failed");
                    continue;
                }
            };
            if self.with_state(|state| state.generation) != generation {
                continue;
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
            if let Some(track) = final_report.track.as_ref() {
                let key = track.id.key().into_owned();
                self.with_state(|state| state.playing_key = Some(key));
            } else {
                self.with_state(|state| state.playing_key = None);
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
        }])
    }

    async fn select_device(&self, device_id: Option<String>) -> Result<(), ApiError> {
        let sink = self
            .arc()
            .ok_or_else(|| ApiError::internal("Subsonic jukebox sink is no longer available"))?;
        if device_id.is_none() {
            let (selected, generation) =
                self.with_state(|state| (state.selected, state.generation));
            // Stopped while it is still selected: once let go, nothing can reach it.
            if selected && let Err(error) = ExternalPlayer::stop(self).await {
                tracing::debug!(%error, "could not stop the jukebox being let go");
            }
            let current = self.with_state(|state| {
                let current = state.generation == generation;
                if current {
                    state.selected = false;
                    state.playing_key = None;
                }
                current
            });
            if !current {
                return Ok(());
            }
            sink.restart_poll(false);
            self.session.detach_external();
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

        self.with_state(|state| {
            state.selected = true;
            state.generation = state.generation.wrapping_add(1);
            state.playing_key = None;
        });
        self.session.attach_external(sink.clone());

        match client.jukebox_get().await {
            Ok(playlist) => {
                if playlist.playing && !playlist.entry.is_empty() {
                    let report = jukebox_report(service, &self.session.sources(), &playlist, false);
                    if let Some(track) = report.track.as_ref() {
                        let key = track.id.key().into_owned();
                        self.with_state(|state| state.playing_key = Some(key));
                    }
                    self.session.report_external(report);
                } else if let Some(item_id) = local_track_id {
                    match client.jukebox_set(&[item_id]).await {
                        Ok(_) => {
                            if let Err(error) = client.jukebox_start().await {
                                tracing::warn!(%error, "could not start the selected Subsonic jukebox");
                            }
                        }
                        Err(error) => {
                            tracing::warn!(%error, "could not queue onto the selected Subsonic jukebox");
                        }
                    }
                }
            }
            Err(error) => {
                tracing::warn!(%error, "could not read the selected Subsonic jukebox");
            }
        }

        sink.restart_poll(true);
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
        if self.with_state(|state| state.playing_key.as_deref() == Some(key.as_str())) {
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
        self.with_state(|state| state.playing_key = Some(key));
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
                position_ms: 12_345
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
}
