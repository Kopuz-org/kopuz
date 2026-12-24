//! Anywhere remote control over the Kopuzer hub's `RemoteControlService`.
//!
//! Each running daemon signed into Kopuzer with `hub_remote_control_enabled`
//! opens a bidirectional `ConnectDevice` gRPC tunnel:
//! - Target side ([`spawn_hub_remote`]): announces device presence via
//!   `DeviceHello`, publishes AES-256-GCM encrypted playback state updates, and
//!   executes decrypted remote commands (`Play`, `Pause`, `Seek`, `Next`,
//!   `Previous`, `SetVolume`, `SetMuted`, `LoadTrack`) on [`SessionHandle`].
//! - Controller side ([`HubRemoteSink`]): lists the user's other online Kopuz
//!   devices in the External Devices picker (implementing
//!   [`ExternalDeviceController`] and [`ExternalPlayer`]) and relays encrypted
//!   commands via `SendCommand` while polling the target device's encrypted
//!   playback state back into `PlayerState.external`.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use api::{
    ApiError, ApiEvent, ErrorCode, ExternalDevice, Phase, PlayerCommand, PlayerState, QueueContext,
    QueueMode, SetQueueRequest, Table,
};
use config::MusicService;
use futures_util::StreamExt;
use hub_proto::tonic::Code;
use hub_proto::v1::remote_control_service_client::RemoteControlServiceClient;
use hub_proto::v1::{
    CommandAck, DeviceHello, DeviceStateUpdate, DeviceTunnelFrame, ListOnlineDevicesRequest,
    OnlineDevice, SendCommandRequest, device_tunnel_frame, server_tunnel_frame,
};
use reader::{Track, TrackId};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_stream::wrappers::ReceiverStream;

use crate::catalog::CatalogService;
use crate::external::{ExternalDeviceController, ExternalPlayer, ExternalReport};
use crate::hub::{HubService, authed_request, crypto, map_hub_status};
use crate::library::LibraryService;
use crate::session::SessionHandle;

pub const HUB_DEVICE_PREFIX: &str = "hub:";

const STATE_DOMAIN: &str = "remote-state";
const CMD_DOMAIN: &str = "remote-cmd";
const REMOTE_POLL: Duration = Duration::from_secs(2);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(25);
const PLAYING_PUSH_INTERVAL: Duration = Duration::from_secs(15);
const POSITION_PUSH_MIN_INTERVAL: Duration = Duration::from_secs(1);
const COMMAND_REFRESH_DELAY: Duration = Duration::from_millis(350);
const HANDOFF_ACK_TIMEOUT: Duration = Duration::from_secs(4);
const RECENT_ACKS_CAP: usize = 64;
const MAX_EXTRAPOLATION_WITHOUT_DURATION_MS: i64 = 300_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct HubTrackSummary {
    key: String,
    #[serde(default)]
    service: Option<String>,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
    #[serde(default)]
    cover_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct HubPlaybackSnapshot {
    playing: bool,
    position_ms: u64,
    duration_ms: u64,
    volume: f32,
    muted: bool,
    updated_at_unix_ms: i64,
    track: Option<HubTrackSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum HubRemoteCommand {
    Play,
    Pause,
    Toggle,
    Stop,
    Next,
    Previous,
    Seek {
        position_ms: u64,
    },
    SetVolume {
        volume: f32,
    },
    SetMuted {
        muted: bool,
    },
    LoadTrack {
        key: String,
        #[serde(default)]
        service: Option<String>,
        title: String,
        artist: String,
        album: String,
        duration_ms: u64,
    },
}

fn unix_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn state_aad(user_id: &str, device_id: &str) -> Vec<u8> {
    format!("state:{user_id}:{device_id}").into_bytes()
}

fn cmd_aad(user_id: &str, target_device_id: &str) -> Vec<u8> {
    format!("cmd:{user_id}:{target_device_id}").into_bytes()
}

fn platform_icon(platform: &str) -> api::schema::Icon {
    let lower = platform.to_ascii_lowercase();
    let class = if lower.contains("android") || lower.contains("ios") || lower.contains("mobile") {
        "fa-solid fa-mobile-screen"
    } else if lower.contains("tv") {
        "fa-solid fa-tv"
    } else {
        "fa-solid fa-computer"
    };
    api::schema::Icon::Class(class.to_string())
}

fn format_platform_kind(platform: &str) -> String {
    let trimmed = platform.trim();
    if trimmed.is_empty() {
        return "Kopuz".to_string();
    }
    let pretty = match trimmed.to_ascii_lowercase().as_str() {
        "linux" => "Linux",
        "macos" => "macOS",
        "windows" => "Windows",
        "android" => "Android",
        "ios" => "iOS",
        _ => trimmed,
    };
    format!("Kopuz ({pretty})")
}

fn device_display_name(device: &OnlineDevice) -> String {
    let trimmed = device.name.trim();
    if trimmed.is_empty() {
        "Kopuz".to_string()
    } else {
        trimmed.to_string()
    }
}

/// The track's cover, when anyone may fetch it; a server's own covers carry its credentials in their URL.
fn public_cover(server: Option<&config::MusicServer>, track: &Track) -> Option<String> {
    let cover = server::cover::track(server, track, 512)?;
    discord_presence::cover_art::is_public_image(cover.as_ref()).then(|| cover.as_ref().to_string())
}

async fn snapshot_from_player_state(
    state: &PlayerState,
    sources: &server::sources::Sources,
    library: &LibraryService,
    extra_elapsed_ms: u64,
) -> HubPlaybackSnapshot {
    let track = match state.track.as_ref() {
        Some(t) => {
            let id = TrackId::from_legacy_path(&t.uid);
            let service = id.service().map(|svc| svc.id().to_string());
            let duration_ms = t.duration_ms.unwrap_or(0);
            let stored = library.track_by_key(&t.key).await;
            let synth = stored.unwrap_or_else(|| Track {
                id,
                cover: None,
                album_id: t.album_id.clone(),
                title: t.title.clone(),
                artist: t.artist.clone(),
                album: t.album.clone(),
                duration: duration_ms / 1000,
                khz: t.khz,
                bitrate: t.bitrate,
                bit_depth: t.bit_depth,
                bpm: None,
                track_number: t.track_number,
                disc_number: t.disc_number,
                musicbrainz_release_id: t.musicbrainz_release_id.clone(),
                musicbrainz_recording_id: t.musicbrainz_recording_id.clone(),
                musicbrainz_track_id: t.musicbrainz_track_id.clone(),
                playlist_item_id: None,
                artists: if t.artist.is_empty() {
                    Vec::new()
                } else {
                    vec![t.artist.clone()]
                },
                credits: Vec::new(),
                replay_gain: config::ReplayGainInfo::default(),
                explicit: t.explicit,
                plays: t.plays.clone(),
                counterpart: None,
            });
            let cover_url = public_cover(sources.server.as_ref(), &synth);
            Some(HubTrackSummary {
                key: t.key.clone(),
                service,
                title: t.title.clone(),
                artist: t.artist.clone(),
                album: t.album.clone(),
                duration_ms,
                cover_url,
            })
        }
        None => None,
    };
    let duration_ms = track.as_ref().map(|t| t.duration_ms).unwrap_or(0);
    let position_ms = state
        .position
        .map(|pos| {
            if pos.playing {
                let elapsed_ms = state
                    .now_ms
                    .saturating_sub(pos.at_ms)
                    .saturating_add(extra_elapsed_ms);
                let played_ms = ((elapsed_ms as f64) * f64::from(state.rate())).round() as u64;
                let total = pos.ms.saturating_add(played_ms);
                if duration_ms > 0 {
                    total.min(duration_ms)
                } else {
                    total
                }
            } else {
                pos.ms
            }
        })
        .unwrap_or(0);
    HubPlaybackSnapshot {
        playing: state.phase == Phase::Playing,
        position_ms,
        duration_ms,
        volume: state.volume,
        muted: state.muted,
        updated_at_unix_ms: unix_now_ms(),
        track,
    }
}

fn track_from_summary(summary: &HubTrackSummary) -> Track {
    let id = summary
        .service
        .as_deref()
        .and_then(MusicService::from_id)
        .map(|service| TrackId::Server {
            service,
            item_id: summary.key.clone(),
        })
        .unwrap_or_else(|| TrackId::Local(PathBuf::from(&summary.key)));
    Track {
        id,
        cover: summary.cover_url.clone(),
        album_id: String::new(),
        title: summary.title.clone(),
        artist: summary.artist.clone(),
        album: summary.album.clone(),
        duration: summary.duration_ms / 1000,
        khz: 0,
        bitrate: 0,
        bit_depth: 0,
        bpm: None,
        track_number: None,
        disc_number: None,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        artists: if summary.artist.is_empty() {
            Vec::new()
        } else {
            vec![summary.artist.clone()]
        },
        credits: Vec::new(),
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    }
}

fn extrapolated_position_ms(snap: &HubPlaybackSnapshot) -> u64 {
    if !snap.playing {
        return snap.position_ms;
    }
    let delta = unix_now_ms().saturating_sub(snap.updated_at_unix_ms).max(0);
    if snap.duration_ms > 0 {
        snap.position_ms
            .saturating_add(delta as u64)
            .min(snap.duration_ms)
    } else {
        snap.position_ms
            .saturating_add(delta.min(MAX_EXTRAPOLATION_WITHOUT_DURATION_MS) as u64)
    }
}

fn idle_report(device_name: String) -> ExternalReport {
    ExternalReport {
        track: None,
        position_ms: 0,
        playing: false,
        completed: false,
        device: Some(device_name),
        cover_url: None,
        route: None,
    }
}

enum PeerSnapshot {
    Missing,
    Undecryptable,
    Ready(HubPlaybackSnapshot),
}

fn snapshot_to_report(
    device_name: String,
    snap: &HubPlaybackSnapshot,
    completed: bool,
) -> ExternalReport {
    let track = snap.track.as_ref().map(track_from_summary);
    let cover_url = snap.track.as_ref().and_then(|t| t.cover_url.clone());
    ExternalReport {
        track,
        position_ms: extrapolated_position_ms(snap),
        playing: snap.playing,
        completed,
        device: Some(device_name),
        cover_url,
        route: None,
    }
}

#[derive(Default)]
struct HubRemoteState {
    /// Counts select and deselect requests as they start; a slower one a newer one overtook gives way.
    picks: u64,
    selected: Option<String>,
    selected_name: Option<String>,
    playing_key: Option<String>,
    generation: u64,
    attached_seen: bool,
    poll: Option<tokio::task::JoinHandle<()>>,
    refresh: Option<tokio::task::JoinHandle<()>>,
}

#[derive(Default)]
struct AckTracker {
    waiters: HashMap<String, oneshot::Sender<Result<(), String>>>,
    recent: VecDeque<(String, Result<(), String>)>,
}

/// Controls another online Kopuz instance signed into the same Kopuzer account
/// via `RemoteControlService`.
pub struct HubRemoteSink {
    me: OnceLock<Weak<Self>>,
    hub: Arc<HubService>,
    session: SessionHandle,
    state: Mutex<HubRemoteState>,
    acks: Mutex<AckTracker>,
    tunnel_connected: AtomicBool,
}

impl HubRemoteSink {
    pub fn new(hub: Arc<HubService>, session: SessionHandle) -> Arc<Self> {
        let sink = Arc::new(Self {
            me: OnceLock::new(),
            hub,
            session,
            state: Mutex::new(HubRemoteState::default()),
            acks: Mutex::new(AckTracker::default()),
            tunnel_connected: AtomicBool::new(false),
        });
        let _ = sink.me.set(Arc::downgrade(&sink));
        sink
    }

    fn set_tunnel_connected(&self, connected: bool) {
        self.tunnel_connected.store(connected, Ordering::Release);
    }

    fn record_command_ack(&self, ack: CommandAck) {
        let outcome = if ack.ok {
            Ok(())
        } else {
            Err(if ack.error.is_empty() {
                "remote Kopuz device rejected command".to_string()
            } else {
                ack.error
            })
        };
        let mut tracker = match self.acks.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some(tx) = tracker.waiters.remove(&ack.command_id) {
            let _ = tx.send(outcome);
        } else {
            if tracker.recent.len() >= RECENT_ACKS_CAP {
                tracker.recent.pop_front();
            }
            tracker.recent.push_back((ack.command_id, outcome));
        }
    }

    async fn await_command_ack(&self, command_id: &str) -> Result<(), ApiError> {
        if !self.tunnel_connected.load(Ordering::Acquire) {
            return Ok(());
        }
        let rx = {
            let mut tracker = match self.acks.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if let Some(pos) = tracker.recent.iter().position(|(id, _)| id == command_id)
                && let Some((_, outcome)) = tracker.recent.remove(pos)
            {
                return outcome.map_err(|msg| ApiError::new(ErrorCode::SourceRefused, msg));
            }
            let (tx, rx) = oneshot::channel();
            tracker.waiters.insert(command_id.to_string(), tx);
            rx
        };
        match tokio::time::timeout(HANDOFF_ACK_TIMEOUT, rx).await {
            Ok(Ok(Ok(()))) => Ok(()),
            Ok(Ok(Err(msg))) => Err(ApiError::new(ErrorCode::SourceRefused, msg)),
            // Older kopuzer servers or closed tunnels may not relay CommandAck; keep going.
            Ok(Err(_)) | Err(_) => {
                let mut tracker = match self.acks.lock() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                tracker.waiters.remove(command_id);
                Ok(())
            }
        }
    }

    pub fn is_available(&self) -> bool {
        self.hub.is_remote_control_enabled()
    }

    pub fn is_selected(&self) -> bool {
        self.with_state(|state| state.selected.is_some())
    }

    /// Something else was chosen to play on: a pick still looking its peer up gives way.
    pub fn overtake_picks(&self) {
        self.with_state(|state| state.picks = state.picks.wrapping_add(1));
    }

    /// Let go of the selected device, and of any pick still on its way to one.
    pub async fn leave(&self) -> Result<(), ApiError> {
        self.overtake_picks();
        if !self.is_selected() {
            return Ok(());
        }
        ExternalDeviceController::select_device(self, None).await
    }

    fn arc(&self) -> Option<Arc<Self>> {
        self.me.get()?.upgrade()
    }

    fn with_state<T>(&self, edit: impl FnOnce(&mut HubRemoteState) -> T) -> T {
        match self.state.lock() {
            Ok(mut state) => edit(&mut state),
            Err(poisoned) => edit(&mut poisoned.into_inner()),
        }
    }

    fn require_selected(&self) -> Result<String, ApiError> {
        self.with_state(|state| state.selected.clone())
            .ok_or_else(|| ApiError::invalid_input("no Kopuz remote device is selected"))
    }

    async fn list_online_peers(&self) -> Result<(String, Vec<OnlineDevice>), ApiError> {
        let (own_id, _, _, _) = self.hub.ensure_device_identity().await?;
        let response = self
            .hub
            .authed_channel_rpc(|channel, token| async move {
                let mut client = RemoteControlServiceClient::new(channel);
                let req = authed_request(ListOnlineDevicesRequest {}, &token)?;
                client
                    .list_online_devices(req)
                    .await
                    .map(|r| r.into_inner())
            })
            .await?;
        Ok((own_id, response.devices))
    }

    fn decrypt_peer_snapshot(&self, device: &OnlineDevice) -> PeerSnapshot {
        if device.state_ciphertext.is_empty() || device.state_nonce.is_empty() {
            return PeerSnapshot::Missing;
        }
        let Ok((user_id, key)) = self.hub.e2ee_key(STATE_DOMAIN) else {
            return PeerSnapshot::Undecryptable;
        };
        let aad = state_aad(&user_id, &device.device_id);
        match crypto::decrypt_json(&key, &aad, &device.state_ciphertext, &device.state_nonce) {
            Ok(snap) => PeerSnapshot::Ready(snap),
            Err(error) => {
                tracing::debug!(
                    %error,
                    device_id = %device.device_id,
                    "failed to decrypt Kopuzer peer playback state"
                );
                PeerSnapshot::Undecryptable
            }
        }
    }

    fn cancel_refresh(&self) {
        if let Some(task) = self.with_state(|state| state.refresh.take()) {
            task.abort();
        }
    }

    fn schedule_refresh(&self) {
        if let Some(sink) = self.arc() {
            let generation = self.with_state(|state| state.generation);
            let handle = tokio::spawn(async move {
                tokio::time::sleep(COMMAND_REFRESH_DELAY).await;
                sink.refresh_selected_once(generation).await;
            });
            if let Some(prev) = self.with_state(|state| state.refresh.replace(handle)) {
                prev.abort();
            }
        }
    }

    async fn send_command(&self, command: HubRemoteCommand) -> Result<String, ApiError> {
        let target_device_id = self.require_selected()?;
        let (from_device_id, _, _, _) = self.hub.ensure_device_identity().await?;
        let (user_id, key) = self.hub.e2ee_key(CMD_DOMAIN)?;
        let aad = cmd_aad(&user_id, &target_device_id);
        let (ciphertext, nonce) = crypto::encrypt_json(&key, &aad, &command)?;

        let resp = self
            .hub
            .authed_channel_rpc(|channel, token| {
                let from_device_id = from_device_id.clone();
                let target_device_id = target_device_id.clone();
                let ciphertext = ciphertext.clone();
                let nonce = nonce.clone();
                async move {
                    let mut client = RemoteControlServiceClient::new(channel);
                    let req = authed_request(
                        SendCommandRequest {
                            from_device_id,
                            target_device_id,
                            ciphertext,
                            nonce,
                        },
                        &token,
                    )?;
                    client.send_command(req).await.map(|r| r.into_inner())
                }
            })
            .await?;

        if !resp.delivered {
            return Err(ApiError::new(
                ErrorCode::SourceUnreachable,
                "remote Kopuz device is offline",
            ));
        }
        Ok(resp.command_id)
    }

    fn restart_poll(self: &Arc<Self>, run: bool) {
        let previous = self.with_state(|state| state.poll.take());
        if let Some(task) = previous {
            task.abort();
        }
        if !run {
            return;
        }
        let generation = self.with_state(|state| state.generation);
        let sink = self.clone();
        let handle = tokio::spawn(async move { sink.poll_peer(generation).await });
        self.with_state(|state| state.poll = Some(handle));
    }

    fn clear_selection_if_gen(&self, generation: u64) {
        self.with_state(|state| {
            if state.generation == generation {
                state.selected = None;
                state.selected_name = None;
                state.playing_key = None;
                state.attached_seen = false;
                state.generation = state.generation.wrapping_add(1);
                if let Some(task) = state.refresh.take() {
                    task.abort();
                }
            }
        });
    }

    fn is_attached_owner(&self) -> bool {
        self.session
            .state()
            .external
            .as_ref()
            .is_some_and(|ext| ext.kind == "hub")
    }

    /// Distinguishes a queued attachment (not yet applied by the session actor)
    /// from an established attachment that another owner later replaced.
    fn check_ownership(&self, generation: u64) -> Ownership {
        if self.is_attached_owner() {
            self.with_state(|state| {
                if state.generation == generation {
                    state.attached_seen = true;
                }
            });
            return Ownership::Owned;
        }
        let was_attached =
            self.with_state(|state| state.generation == generation && state.attached_seen);
        if was_attached {
            self.clear_selection_if_gen(generation);
            Ownership::Lost
        } else {
            Ownership::Pending
        }
    }

    async fn refresh_selected_once(&self, generation: u64) {
        let Some(target_id) = self.with_state(|state| {
            (state.generation == generation)
                .then(|| state.selected.clone())
                .flatten()
        }) else {
            return;
        };
        if self.check_ownership(generation) != Ownership::Owned {
            return;
        }
        let Ok((_, peers)) = self.list_online_peers().await else {
            return;
        };
        let still_selected = self.with_state(|state| {
            state.generation == generation && state.selected.as_deref() == Some(target_id.as_str())
        });
        if !still_selected {
            return;
        }
        if self.check_ownership(generation) != Ownership::Owned {
            return;
        }
        let Some(peer) = peers.into_iter().find(|d| d.device_id == target_id) else {
            return;
        };
        let name = device_display_name(&peer);
        self.with_state(|state| {
            if state.generation == generation {
                state.selected_name = Some(name.clone());
            }
        });
        if let PeerSnapshot::Ready(snap) = self.decrypt_peer_snapshot(&peer) {
            let report = snapshot_to_report(name, &snap, false);
            let still_current = self.with_state(|state| {
                if state.generation == generation {
                    state.playing_key = report.track.as_ref().map(|t| t.id.key().into_owned());
                    true
                } else {
                    false
                }
            });
            if still_current {
                self.session.report_external(report);
            }
        }
    }

    async fn poll_peer(self: Arc<Self>, generation: u64) {
        let mut was_playing = false;
        let mut last_position_ms = 0u64;
        let mut last_duration_ms = 0u64;
        let mut warned_undecryptable = false;
        loop {
            tokio::time::sleep(REMOTE_POLL).await;
            let Some(target_id) = self.with_state(|state| {
                (state.generation == generation)
                    .then(|| state.selected.clone())
                    .flatten()
            }) else {
                return;
            };
            match self.check_ownership(generation) {
                Ownership::Owned => {}
                Ownership::Pending => continue,
                Ownership::Lost => return,
            }
            if !self.hub.is_remote_control_enabled() {
                self.clear_selection_and_detach();
                return;
            }
            let peers = match self.list_online_peers().await {
                Ok((_, peers)) => peers,
                Err(error) => {
                    tracing::debug!(%error, "Kopuzer hub remote peer poll failed");
                    continue;
                }
            };
            let still_selected = self.with_state(|state| {
                state.generation == generation
                    && state.selected.as_deref() == Some(target_id.as_str())
            });
            if !still_selected {
                return;
            }
            match self.check_ownership(generation) {
                Ownership::Owned => {}
                Ownership::Pending => continue,
                Ownership::Lost => return,
            }
            let Some(peer) = peers.into_iter().find(|d| d.device_id == target_id) else {
                self.clear_selection_and_detach();
                return;
            };
            let name = device_display_name(&peer);
            self.with_state(|state| state.selected_name = Some(name.clone()));
            let snap = match self.decrypt_peer_snapshot(&peer) {
                PeerSnapshot::Ready(snap) => {
                    warned_undecryptable = false;
                    snap
                }
                PeerSnapshot::Missing => continue,
                PeerSnapshot::Undecryptable => {
                    if !warned_undecryptable {
                        warned_undecryptable = true;
                        tracing::warn!(
                            device = %name,
                            "cannot decrypt Kopuzer peer state; check that both devices share the same encryption key"
                        );
                    }
                    continue;
                }
            };

            let ended_before =
                was_playing && last_duration_ms > 0 && last_position_ms + 5_000 >= last_duration_ms;
            let now_ms = extrapolated_position_ms(&snap);
            let duration_ms = snap.duration_ms;
            let at_end = snap.track.is_none() || (duration_ms > 0 && now_ms + 1_500 >= duration_ms);
            let completed = !snap.playing && ended_before && at_end;

            let report = snapshot_to_report(name, &snap, completed);
            self.with_state(|state| {
                state.playing_key = report.track.as_ref().map(|t| t.id.key().into_owned());
            });
            self.session.report_external(report);

            if completed {
                was_playing = false;
                last_position_ms = 0;
                continue;
            }
            was_playing = snap.playing;
            last_position_ms = now_ms;
            last_duration_ms = duration_ms;
        }
    }

    fn clear_selection_and_detach(&self) {
        self.cancel_refresh();
        self.with_state(|state| {
            state.selected = None;
            state.selected_name = None;
            state.playing_key = None;
            state.attached_seen = false;
            state.generation = state.generation.wrapping_add(1);
        });
        self.session.detach_external();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ownership {
    Owned,
    Pending,
    Lost,
}

#[async_trait::async_trait]
impl ExternalDeviceController for HubRemoteSink {
    async fn devices(&self) -> Result<Vec<ExternalDevice>, ApiError> {
        if !self.hub.is_remote_control_enabled() {
            return Ok(Vec::new());
        }
        let selected = self.with_state(|state| state.selected.clone());
        let (own_id, peers) = self.list_online_peers().await?;
        Ok(peers
            .into_iter()
            .filter(|device| device.device_id != own_id && !device.device_id.is_empty())
            .map(|device| ExternalDevice {
                active: selected.as_deref() == Some(device.device_id.as_str()),
                name: device_display_name(&device),
                icon: platform_icon(&device.platform),
                kind: format_platform_kind(&device.platform),
                id: format!("{HUB_DEVICE_PREFIX}{}", device.device_id),
                output: None,
            })
            .collect())
    }

    async fn select_device(&self, device_id: Option<String>) -> Result<(), ApiError> {
        let sink = self
            .arc()
            .ok_or_else(|| ApiError::internal("Kopuzer remote sink is no longer available"))?;
        let pick = self.with_state(|state| {
            state.picks = state.picks.wrapping_add(1);
            state.picks
        });
        let Some(raw_id) = device_id else {
            // Stopped while it is still selected: once let go, nothing can reach it.
            if let Err(error) = ExternalPlayer::stop(self).await {
                tracing::debug!(%error, "could not stop the Kopuzer device being let go");
            }
            // A device picked while the stop ran owns the selection now.
            let current = self.with_state(|state| {
                if state.picks != pick {
                    return false;
                }
                state.selected = None;
                state.selected_name = None;
                state.playing_key = None;
                state.attached_seen = false;
                state.generation = state.generation.wrapping_add(1);
                true
            });
            if !current {
                return Ok(());
            }
            self.cancel_refresh();
            sink.restart_poll(false);
            self.session.detach_external();
            return Ok(());
        };
        let target_id = raw_id
            .strip_prefix(HUB_DEVICE_PREFIX)
            .unwrap_or(&raw_id)
            .to_string();
        if !self.hub.is_remote_control_enabled() {
            return Err(ApiError::new(
                ErrorCode::SourceAuthExpired,
                "Kopuzer remote control is not active",
            ));
        }

        let (_, peers) = self.list_online_peers().await?;
        let peer = peers
            .into_iter()
            .find(|d| d.device_id == target_id)
            .ok_or_else(|| ApiError::not_found("selected Kopuz device is no longer online"))?;
        let name = device_display_name(&peer);
        let initial_snap = match self.decrypt_peer_snapshot(&peer) {
            PeerSnapshot::Ready(snap) => Some(snap),
            PeerSnapshot::Missing => None,
            PeerSnapshot::Undecryptable => {
                tracing::warn!(
                    device = %name,
                    "cannot decrypt playback state from selected Kopuzer peer"
                );
                return Err(ApiError::new(
                    ErrorCode::SourceRefused,
                    "cannot decrypt playback state from this device — make sure both devices use the same Kopuzer encryption key",
                ));
            }
        };

        let local_state = self.session.state();
        let handoff = (local_state.external.is_none())
            .then_some(local_state.track)
            .flatten();

        let Some((generation, previous)) = self.with_state(|state| {
            // The peer lookup awaited; a newer pick or a deselect owns the selection now.
            if state.picks != pick {
                return None;
            }
            let prev = (
                state.selected.clone(),
                state.selected_name.clone(),
                state.playing_key.clone(),
                state.attached_seen,
            );
            state.generation = state.generation.wrapping_add(1);
            let generation = state.generation;
            state.selected = Some(target_id.clone());
            state.selected_name = Some(name.clone());
            state.playing_key = None;
            state.attached_seen = false;
            Some((generation, prev))
        }) else {
            return Ok(());
        };
        self.cancel_refresh();

        let peer_has_track = initial_snap
            .as_ref()
            .is_some_and(|snap| snap.track.is_some());

        let mut handed_off_key = None;
        if !peer_has_track && let Some(track) = handoff {
            let service = TrackId::from_legacy_path(&track.uid)
                .service()
                .map(|svc| svc.id().to_string());
            let key = track.key.clone();
            let handoff_result = async {
                let command_id = self
                    .send_command(HubRemoteCommand::LoadTrack {
                        key: track.key,
                        service,
                        title: track.title,
                        artist: track.artist,
                        album: track.album,
                        duration_ms: track.duration_ms.unwrap_or(0),
                    })
                    .await?;
                self.await_command_ack(&command_id).await
            }
            .await;
            if let Err(error) = handoff_result {
                self.with_state(|state| {
                    if state.generation == generation {
                        state.selected = previous.0;
                        state.selected_name = previous.1;
                        state.playing_key = previous.2;
                        state.attached_seen = previous.3;
                        state.generation = state.generation.wrapping_add(1);
                    }
                });
                return Err(error);
            }
            handed_off_key = Some(key);
        }

        if self.with_state(|state| state.generation != generation) {
            return Ok(());
        }

        self.session.attach_external(sink.clone());

        match initial_snap {
            Some(snap) => {
                let report = snapshot_to_report(name, &snap, false);
                self.with_state(|state| {
                    if state.generation == generation {
                        state.playing_key = handed_off_key
                            .clone()
                            .or_else(|| report.track.as_ref().map(|t| t.id.key().into_owned()));
                    }
                });
                self.session.report_external(report);
            }
            None => {
                self.with_state(|state| {
                    if state.generation == generation {
                        state.playing_key = handed_off_key.clone();
                    }
                });
                self.session.report_external(idle_report(name));
            }
        }

        if handed_off_key.is_some() {
            self.schedule_refresh();
        }

        sink.restart_poll(true);
        Ok(())
    }
}

#[async_trait::async_trait]
impl ExternalPlayer for HubRemoteSink {
    fn kind(&self) -> &'static str {
        "hub"
    }

    fn service(&self) -> MusicService {
        MusicService::Custom
    }

    fn handles_service(&self, _service: MusicService) -> bool {
        true
    }

    fn handles_local(&self) -> bool {
        true
    }

    fn has_remote_queue(&self) -> bool {
        true
    }

    async fn load(&self, track: &Track, _artwork: Option<String>) -> Result<(), ApiError> {
        let key = track.id.key().into_owned();
        if self.with_state(|state| state.playing_key.as_deref() == Some(key.as_str())) {
            return Ok(());
        }
        let service = track.id.service().map(|svc| svc.id().to_string());
        let _ = self
            .send_command(HubRemoteCommand::LoadTrack {
                key: key.clone(),
                service,
                title: track.title.clone(),
                artist: track.artist.clone(),
                album: track.album.clone(),
                duration_ms: track.duration.saturating_mul(1000),
            })
            .await?;
        self.with_state(|state| state.playing_key = Some(key));
        self.schedule_refresh();
        Ok(())
    }

    async fn resume(&self) -> Result<(), ApiError> {
        let _ = self.send_command(HubRemoteCommand::Play).await?;
        self.schedule_refresh();
        Ok(())
    }

    async fn pause(&self) -> Result<(), ApiError> {
        let _ = self.send_command(HubRemoteCommand::Pause).await?;
        self.schedule_refresh();
        Ok(())
    }

    async fn seek(&self, position_ms: u64) -> Result<(), ApiError> {
        let _ = self
            .send_command(HubRemoteCommand::Seek { position_ms })
            .await?;
        self.schedule_refresh();
        Ok(())
    }

    async fn set_volume(&self, volume: f32) -> Result<(), ApiError> {
        let _ = self
            .send_command(HubRemoteCommand::SetVolume {
                volume: volume.clamp(0.0, 1.0),
            })
            .await?;
        Ok(())
    }

    async fn next(&self) -> Result<(), ApiError> {
        let _ = self.send_command(HubRemoteCommand::Next).await?;
        self.schedule_refresh();
        Ok(())
    }

    async fn previous(&self) -> Result<(), ApiError> {
        let _ = self.send_command(HubRemoteCommand::Previous).await?;
        self.schedule_refresh();
        Ok(())
    }

    async fn stop(&self) -> Result<(), ApiError> {
        self.with_state(|state| state.playing_key = None);
        if !self.is_selected() {
            return Ok(());
        }
        let _ = self.send_command(HubRemoteCommand::Stop).await?;
        Ok(())
    }
}

/// Keeps a bidirectional `ConnectDevice` gRPC tunnel open to the Kopuzer hub
/// whenever the user is signed in and `hub_remote_control_enabled` is true.
pub fn spawn_hub_remote(
    hub: Arc<HubService>,
    session: SessionHandle,
    library: Arc<LibraryService>,
    catalog: Arc<CatalogService>,
    sink: Arc<HubRemoteSink>,
) -> tokio::task::JoinHandle<()> {
    let mut settings = session.settings_watch();
    let mut events = session.subscribe();
    let offline = session.offline().clone();
    tokio::spawn(async move {
        let mut backoff = Duration::from_secs(2);
        loop {
            let active = hub.is_remote_control_enabled() && !offline.offline_mode();
            if !active {
                sink.set_tunnel_connected(false);
                backoff = Duration::from_secs(2);
                if wait_for_hub_wake(&mut settings, &mut events).await.is_err() {
                    return;
                }
                continue;
            }

            let outcome = run_device_tunnel(
                &hub,
                &session,
                &library,
                &catalog,
                &sink,
                &mut settings,
                &mut events,
            )
            .await;
            sink.set_tunnel_connected(false);

            match outcome {
                TunnelExit::Shutdown => return,
                TunnelExit::ConfigChanged => {
                    backoff = Duration::from_secs(2);
                }
                TunnelExit::CleanClose => {
                    backoff = Duration::from_secs(2);
                    if sleep_or_wake(backoff, &mut settings, &mut events)
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                TunnelExit::Failed(error) => {
                    tracing::debug!(%error, "Kopuzer hub remote tunnel disconnected");
                    match sleep_or_wake(backoff, &mut settings, &mut events).await {
                        Ok(true) => backoff = Duration::from_secs(2),
                        Ok(false) => backoff = (backoff * 2).min(Duration::from_secs(30)),
                        Err(()) => return,
                    }
                }
            }
        }
    })
}

enum TunnelExit {
    Shutdown,
    ConfigChanged,
    CleanClose,
    Failed(ApiError),
}

async fn wait_for_hub_wake(
    settings: &mut tokio::sync::watch::Receiver<config::Settings>,
    events: &mut broadcast::Receiver<ApiEvent>,
) -> Result<(), ()> {
    loop {
        tokio::select! {
            changed = settings.changed() => {
                return changed.map_err(|_| ());
            }
            event = events.recv() => match event {
                Ok(ApiEvent::LibraryInvalidated { table: Table::Hub }) | Ok(ApiEvent::Resync) => return Ok(()),
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return Err(()),
            }
        }
    }
}

async fn sleep_or_wake(
    delay: Duration,
    settings: &mut tokio::sync::watch::Receiver<config::Settings>,
    events: &mut broadcast::Receiver<ApiEvent>,
) -> Result<bool, ()> {
    tokio::select! {
        _ = tokio::time::sleep(delay) => Ok(false),
        res = wait_for_hub_wake(settings, events) => res.map(|()| true),
    }
}

async fn open_connect_stream(
    hub: &HubService,
    outbound: mpsc::Receiver<DeviceTunnelFrame>,
) -> Result<hub_proto::tonic::Streaming<hub_proto::v1::ServerTunnelFrame>, ApiError> {
    let token = hub.access_token().await?;
    let (_, channel) = hub.stream_channel().await?;
    let mut client = RemoteControlServiceClient::new(channel);
    let request = authed_request(ReceiverStream::new(outbound), &token).map_err(map_hub_status)?;
    match client.connect_device(request).await {
        Ok(resp) => Ok(resp.into_inner()),
        Err(status) if status.code() == Code::Unauthenticated => {
            let _ = hub.refresh_access_token(&token).await?;
            Err(ApiError::new(
                ErrorCode::SourceAuthExpired,
                "hub access token refreshed; reconnecting remote tunnel",
            ))
        }
        Err(status) => Err(map_hub_status(status)),
    }
}

async fn run_device_tunnel(
    hub: &HubService,
    session: &SessionHandle,
    library: &LibraryService,
    catalog: &CatalogService,
    sink: &HubRemoteSink,
    settings: &mut tokio::sync::watch::Receiver<config::Settings>,
    events: &mut broadcast::Receiver<ApiEvent>,
) -> TunnelExit {
    let (device_id, name, platform, public_key) = match hub.ensure_device_identity().await {
        Ok(id) => id,
        Err(error) => return TunnelExit::Failed(error),
    };
    let (user_id, state_key) = match hub.e2ee_key(STATE_DOMAIN) {
        Ok(pair) => pair,
        Err(error) => return TunnelExit::Failed(error),
    };
    let (_, cmd_key) = match hub.e2ee_key(CMD_DOMAIN) {
        Ok(pair) => pair,
        Err(error) => return TunnelExit::Failed(error),
    };

    let (tx, rx) = mpsc::channel::<DeviceTunnelFrame>(64);
    for payload in [
        device_tunnel_frame::Payload::Hello(DeviceHello {
            device_id: device_id.clone(),
            name,
            platform,
            public_key,
        }),
        device_tunnel_frame::Payload::PingUnixMs(unix_now_ms()),
    ] {
        if tx
            .send(DeviceTunnelFrame {
                payload: Some(payload),
            })
            .await
            .is_err()
        {
            return TunnelExit::CleanClose;
        }
    }

    let mut inbound = match open_connect_stream(hub, rx).await {
        Ok(stream) => stream,
        Err(error) => return TunnelExit::Failed(error),
    };
    sink.set_tunnel_connected(true);

    let connected_url = hub.hub_url().await;
    let state_aad = state_aad(&user_id, &device_id);
    let cmd_aad = cmd_aad(&user_id, &device_id);

    // Publish initial local state once connected (skip if controlling another device).
    let mut last_pushed_at = Instant::now() - POSITION_PUSH_MIN_INTERVAL;
    let initial = session.state();
    let mut last_watch_now_ms = initial.now_ms;
    let mut last_watch_at = Instant::now();
    let mut last_key_state: Option<(Option<String>, Phase, u32, bool)> = None;
    if initial.external.is_none() {
        let _ = push_state_update(
            &tx,
            &initial,
            0,
            &session.sources(),
            library,
            &state_key,
            &state_aad,
            &mut last_pushed_at,
            &mut last_key_state,
            true,
        )
        .await;
    }

    let mut heartbeat = tokio::time::interval(HEARTBEAT_INTERVAL);
    heartbeat.tick().await;
    let mut playing_sync = tokio::time::interval(PLAYING_PUSH_INTERVAL);
    playing_sync.tick().await;

    loop {
        tokio::select! {
            incoming = inbound.next() => {
                match incoming {
                    Some(Ok(frame)) => match frame.payload {
                        Some(server_tunnel_frame::Payload::Command(relayed)) => {
                            let result = match crypto::decrypt_json::<HubRemoteCommand>(
                                &cmd_key,
                                &cmd_aad,
                                &relayed.ciphertext,
                                &relayed.nonce,
                            ) {
                                Ok(cmd) => apply_remote_command(session, library, catalog, cmd).await,
                                Err(error) => {
                                    tracing::warn!(
                                        %error,
                                        from_device_id = %relayed.from_device_id,
                                        "could not decrypt incoming Kopuzer remote command"
                                    );
                                    Err(error)
                                }
                            };
                            let (ok, error) = match result {
                                Ok(()) => (true, String::new()),
                                Err(err) => {
                                    tracing::warn!(
                                        error = %err.message,
                                        command_id = %relayed.command_id,
                                        "applying incoming Kopuzer remote command failed"
                                    );
                                    (false, err.message)
                                }
                            };
                            let ack = DeviceTunnelFrame {
                                payload: Some(device_tunnel_frame::Payload::CommandAck(CommandAck {
                                    command_id: relayed.command_id,
                                    ok,
                                    error,
                                })),
                            };
                            if tx.send(ack).await.is_err() {
                                return TunnelExit::CleanClose;
                            }
                            if ok {
                                let after = session.state();
                                last_watch_now_ms = after.now_ms;
                                last_watch_at = Instant::now();
                                if after.external.is_none()
                                    && push_state_update(
                                        &tx,
                                        &after,
                                        0,
                                        &session.sources(),
                                        library,
                                        &state_key,
                                        &state_aad,
                                        &mut last_pushed_at,
                                        &mut last_key_state,
                                        true,
                                    )
                                    .await
                                    .is_err()
                                {
                                    return TunnelExit::CleanClose;
                                }
                            }
                        }
                        Some(server_tunnel_frame::Payload::Ack(ack)) => {
                            if !ack.ok {
                                tracing::warn!(
                                    command_id = %ack.command_id,
                                    error = %ack.error,
                                    "remote Kopuz device rejected command"
                                );
                            }
                            sink.record_command_ack(ack);
                        }
                        Some(server_tunnel_frame::Payload::PongUnixMs(_)) | None => {}
                    },
                    Some(Err(status)) => return TunnelExit::Failed(map_hub_status(status)),
                    None => return TunnelExit::CleanClose,
                }
            }
            event = events.recv() => match event {
                Ok(ApiEvent::PlayerState(state)) => {
                    last_watch_now_ms = state.now_ms;
                    last_watch_at = Instant::now();
                    if state.external.is_some() {
                        continue;
                    }
                    if push_state_update(
                        &tx,
                        &state,
                        0,
                        &session.sources(),
                        library,
                        &state_key,
                        &state_aad,
                        &mut last_pushed_at,
                        &mut last_key_state,
                        false,
                    )
                    .await
                    .is_err()
                    {
                        return TunnelExit::CleanClose;
                    }
                }
                Ok(ApiEvent::PlayerPosition { at_ms, .. }) => {
                    last_watch_now_ms = at_ms;
                    last_watch_at = Instant::now();
                }
                Ok(ApiEvent::LibraryInvalidated { table: Table::Hub }) => {
                    if !hub.is_remote_control_enabled()
                        || hub.e2ee_key(STATE_DOMAIN).ok().map(|(_, key)| key) != Some(state_key)
                    {
                        return TunnelExit::ConfigChanged;
                    }
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return TunnelExit::Shutdown,
            },
            changed = settings.changed() => {
                if changed.is_err() {
                    return TunnelExit::Shutdown;
                }
                if !hub.is_remote_control_enabled() || hub.hub_url().await != connected_url {
                    return TunnelExit::ConfigChanged;
                }
            }
            _ = playing_sync.tick() => {
                let current = session.state();
                let extra_elapsed_ms = if current.now_ms != last_watch_now_ms {
                    // A buffer-progress update refreshed `current.now_ms` without emitting
                    // `PlayerState` / `PlayerPosition`; don't count that interval twice.
                    last_watch_now_ms = current.now_ms;
                    last_watch_at = Instant::now();
                    0
                } else {
                    last_watch_at.elapsed().as_millis() as u64
                };
                if current.external.is_none()
                    && current.phase == Phase::Playing
                    && push_state_update(
                        &tx,
                        &current,
                        extra_elapsed_ms,
                        &session.sources(),
                        library,
                        &state_key,
                        &state_aad,
                        &mut last_pushed_at,
                        &mut last_key_state,
                        true,
                    )
                    .await
                    .is_err()
                {
                    return TunnelExit::CleanClose;
                }
            }
            _ = heartbeat.tick() => {
                let ping = DeviceTunnelFrame {
                    payload: Some(device_tunnel_frame::Payload::PingUnixMs(unix_now_ms())),
                };
                if tx.send(ping).await.is_err() {
                    return TunnelExit::CleanClose;
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn push_state_update(
    tx: &mpsc::Sender<DeviceTunnelFrame>,
    state: &PlayerState,
    extra_elapsed_ms: u64,
    sources: &server::sources::Sources,
    library: &LibraryService,
    state_key: &[u8; 32],
    aad: &[u8],
    last_pushed_at: &mut Instant,
    last_key_state: &mut Option<(Option<String>, Phase, u32, bool)>,
    force: bool,
) -> Result<(), ()> {
    let key_state = (
        state.track.as_ref().map(|t| t.uid.clone()),
        state.phase,
        (state.volume * 100.0).round() as u32,
        state.muted,
    );
    let important_change = last_key_state.as_ref() != Some(&key_state);
    if !force && !important_change && last_pushed_at.elapsed() < POSITION_PUSH_MIN_INTERVAL {
        return Ok(());
    }

    let snapshot = snapshot_from_player_state(state, sources, library, extra_elapsed_ms).await;
    let Ok((state_ciphertext, state_nonce)) = crypto::encrypt_json(state_key, aad, &snapshot)
    else {
        return Ok(());
    };
    tx.send(DeviceTunnelFrame {
        payload: Some(device_tunnel_frame::Payload::StateUpdate(
            DeviceStateUpdate {
                state_ciphertext,
                state_nonce,
            },
        )),
    })
    .await
    .map_err(|_| ())?;
    *last_pushed_at = Instant::now();
    *last_key_state = Some(key_state);
    Ok(())
}

async fn apply_remote_command(
    session: &SessionHandle,
    library: &LibraryService,
    catalog: &CatalogService,
    command: HubRemoteCommand,
) -> Result<(), ApiError> {
    match command {
        HubRemoteCommand::Play => {
            session.player_command(PlayerCommand::Play).await?;
        }
        HubRemoteCommand::Pause => {
            session.player_command(PlayerCommand::Pause).await?;
        }
        HubRemoteCommand::Toggle => {
            session.player_command(PlayerCommand::Toggle).await?;
        }
        HubRemoteCommand::Stop => {
            session.player_command(PlayerCommand::Stop).await?;
        }
        HubRemoteCommand::Next => {
            session.player_command(PlayerCommand::Next).await?;
        }
        HubRemoteCommand::Previous => {
            session.player_command(PlayerCommand::Previous).await?;
        }
        HubRemoteCommand::Seek { position_ms } => {
            session
                .player_command(PlayerCommand::Seek {
                    position_ms,
                    expected_token: None,
                })
                .await?;
        }
        HubRemoteCommand::SetVolume { volume } => {
            session
                .player_command(PlayerCommand::SetVolume {
                    volume: volume.clamp(0.0, 1.0),
                })
                .await?;
        }
        HubRemoteCommand::SetMuted { muted } => {
            session
                .player_command(PlayerCommand::SetMuted { muted })
                .await?;
        }
        HubRemoteCommand::LoadTrack {
            key,
            service,
            title,
            artist,
            album: _,
            duration_ms: _,
        } => {
            let resolved_key = resolve_remote_track_key(
                session,
                library,
                catalog,
                &key,
                service.as_deref(),
                &title,
                &artist,
            )
            .await?;
            if session.state().external.is_some() {
                session.detach_external();
            }
            session
                .set_queue(SetQueueRequest {
                    mode: QueueMode::Replace,
                    context: QueueContext::Tracks {
                        keys: vec![resolved_key],
                    },
                    start_index: Some(0),
                    shuffle: None,
                })
                .await?;
        }
    }
    Ok(())
}

fn best_remote_match<'a>(
    tracks: &'a [api::TrackInfo],
    title: &str,
    artist: &str,
) -> Option<&'a str> {
    let want_title = title.trim().to_ascii_lowercase();
    let want_artist = artist.trim().to_ascii_lowercase();
    tracks
        .iter()
        .max_by_key(|track| {
            let mut score = 0i32;
            let got_title = track.title.trim().to_ascii_lowercase();
            let got_artist = track.artist.trim().to_ascii_lowercase();
            if !want_title.is_empty() {
                if got_title == want_title {
                    score += 4;
                } else if got_title.contains(&want_title) || want_title.contains(&got_title) {
                    score += 2;
                }
            }
            if !want_artist.is_empty() {
                if got_artist == want_artist {
                    score += 3;
                } else if got_artist.contains(&want_artist) || want_artist.contains(&got_artist) {
                    score += 1;
                }
            }
            score
        })
        .map(|track| track.key.as_str())
}

/// Resolve a track sent from another Kopuz device against this device's active
/// source: exact key first (library DB, then catalog) when services match, then
/// scored search by artist and title as a cross-source fallback.
async fn resolve_remote_track_key(
    session: &SessionHandle,
    library: &LibraryService,
    catalog: &CatalogService,
    key: &str,
    service: Option<&str>,
    title: &str,
    artist: &str,
) -> Result<String, ApiError> {
    let active_service = session
        .sources()
        .server
        .as_ref()
        .map(|srv| srv.service.id());
    if !key.is_empty() && active_service == service {
        if let Some(track) = library.track_by_key(key).await {
            return Ok(track.id.key().into_owned());
        }
        if let Ok(Some(track)) = catalog.track(key).await {
            return Ok(track.id.key().into_owned());
        }
    }

    let query = format!("{artist} {title}").trim().to_string();
    if !query.is_empty() {
        if let Ok(results) = library.search(&query).await
            && let Some(found) = best_remote_match(&results.tracks, title, artist)
        {
            return Ok(found.to_string());
        }
        if let Ok(results) = catalog
            .search(api::SearchRequest {
                query: query.clone(),
                filter: None,
                continuation: None,
            })
            .await
            && let Some(found) = best_remote_match(&results.tracks, title, artist)
        {
            return Ok(found.to_string());
        }
    }

    if !key.is_empty()
        && service.is_none()
        && let Some(track) = library.probe_local_file(key).await
    {
        return Ok(track.id.key().into_owned());
    }

    Err(ApiError::not_found(
        "could not resolve remote track on this device",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::Pin;
    use std::sync::Arc;

    use hub_proto::tonic::transport::Server;
    use hub_proto::tonic::{Request, Response, Status, Streaming};
    use hub_proto::v1::remote_control_service_server::{
        RemoteControlService, RemoteControlServiceServer,
    };
    use hub_proto::v1::{
        ListOnlineDevicesResponse, RelayedCommand, SendCommandResponse, ServerTunnelFrame,
    };
    use tokio::net::TcpListener;
    use tokio::sync::Mutex as AsyncMutex;
    use tokio_stream::Stream;
    use tokio_stream::wrappers::TcpListenerStream;

    #[derive(Default)]
    struct MockRemoteState {
        online: Vec<OnlineDevice>,
        relayed_tx: Option<mpsc::Sender<Result<ServerTunnelFrame, Status>>>,
        acks: Vec<CommandAck>,
        sent_commands: Vec<SendCommandRequest>,
    }

    #[derive(Clone, Default)]
    struct MockRemoteService {
        state: Arc<AsyncMutex<MockRemoteState>>,
    }

    #[hub_proto::tonic::async_trait]
    impl RemoteControlService for MockRemoteService {
        type ConnectDeviceStream =
            Pin<Box<dyn Stream<Item = Result<ServerTunnelFrame, Status>> + Send>>;

        async fn connect_device(
            &self,
            request: Request<Streaming<DeviceTunnelFrame>>,
        ) -> Result<Response<Self::ConnectDeviceStream>, Status> {
            let auth = request
                .metadata()
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            if auth != "Bearer test-token" {
                return Err(Status::unauthenticated("bad token"));
            }
            let mut inbound = request.into_inner();
            let (tx, rx) = mpsc::channel::<Result<ServerTunnelFrame, Status>>(16);
            let state = self.state.clone();
            {
                let mut guard = state.lock().await;
                guard.relayed_tx = Some(tx.clone());
            }
            tokio::spawn(async move {
                let mut device_id = String::new();
                while let Some(Ok(frame)) = inbound.next().await {
                    let mut guard = state.lock().await;
                    match frame.payload {
                        Some(device_tunnel_frame::Payload::Hello(hello)) => {
                            device_id = hello.device_id.clone();
                            guard.online.retain(|d| d.device_id != device_id);
                            guard.online.push(OnlineDevice {
                                device_id: hello.device_id,
                                name: hello.name,
                                platform: hello.platform,
                                public_key: hello.public_key,
                                state_ciphertext: Vec::new(),
                                state_nonce: Vec::new(),
                                last_heartbeat_unix_ms: unix_now_ms(),
                            });
                        }
                        Some(device_tunnel_frame::Payload::StateUpdate(update)) => {
                            if let Some(dev) =
                                guard.online.iter_mut().find(|d| d.device_id == device_id)
                            {
                                dev.state_ciphertext = update.state_ciphertext;
                                dev.state_nonce = update.state_nonce;
                                dev.last_heartbeat_unix_ms = unix_now_ms();
                            }
                        }
                        Some(device_tunnel_frame::Payload::CommandAck(ack)) => {
                            guard.acks.push(ack);
                        }
                        Some(device_tunnel_frame::Payload::PingUnixMs(_)) => {
                            let _ = tx
                                .send(Ok(ServerTunnelFrame {
                                    payload: Some(server_tunnel_frame::Payload::PongUnixMs(
                                        unix_now_ms(),
                                    )),
                                }))
                                .await;
                        }
                        None => {}
                    }
                }
            });
            Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
        }

        async fn list_online_devices(
            &self,
            request: Request<ListOnlineDevicesRequest>,
        ) -> Result<Response<ListOnlineDevicesResponse>, Status> {
            let auth = request
                .metadata()
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            if auth != "Bearer test-token" {
                return Err(Status::unauthenticated("bad token"));
            }
            let guard = self.state.lock().await;
            Ok(Response::new(ListOnlineDevicesResponse {
                devices: guard.online.clone(),
            }))
        }

        async fn send_command(
            &self,
            request: Request<SendCommandRequest>,
        ) -> Result<Response<SendCommandResponse>, Status> {
            let auth = request
                .metadata()
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            if auth != "Bearer test-token" {
                return Err(Status::unauthenticated("bad token"));
            }
            let req = request.into_inner();
            let mut guard = self.state.lock().await;
            guard.sent_commands.push(req.clone());
            let delivered = if let Some(tx) = guard.relayed_tx.as_ref() {
                tx.send(Ok(ServerTunnelFrame {
                    payload: Some(server_tunnel_frame::Payload::Command(RelayedCommand {
                        command_id: "cmd-1".into(),
                        from_device_id: req.from_device_id,
                        ciphertext: req.ciphertext,
                        nonce: req.nonce,
                        sent_at_unix_ms: unix_now_ms(),
                    })),
                }))
                .await
                .is_ok()
            } else {
                false
            };
            Ok(Response::new(SendCommandResponse {
                command_id: "cmd-1".into(),
                delivered,
            }))
        }
    }

    async fn spawn_mock_remote() -> (String, Arc<AsyncMutex<MockRemoteState>>) {
        let service = MockRemoteService::default();
        let state = service.state.clone();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let incoming = TcpListenerStream::new(listener);
        tokio::spawn(async move {
            let _ = Server::builder()
                .add_service(RemoteControlServiceServer::new(service))
                .serve_with_incoming(incoming)
                .await;
        });
        (format!("http://{addr}"), state)
    }

    #[tokio::test]
    async fn lists_peer_devices_selects_peer_and_relays_encrypted_commands() {
        let (url, mock_state) = spawn_mock_remote().await;
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("test.db")).await.expect("db");
        let creds = crate::credentials::CredentialStore::load(&database)
            .await
            .expect("creds");
        creds
            .update(|c| {
                c.hub.access_token = "test-token".into();
                c.hub.access_expires_at_unix = utils::unix_now() + 3600;
                c.hub.user_id = "user-42".into();
                c.hub.account_key = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE".into();
                c.hub.account_key_user_id = "user-42".into();
                c.hub.device_id = "device-local".into();
                c.hub.device_public_key = "cHVibGlj".into();
                c.hub.device_secret_key = "c2VjcmV0".into();
                c.hub.url = url.clone();
            })
            .await
            .expect("save creds");

        let mut settings = config::Settings::default();
        settings.hub.hub_url = url.clone();
        settings.hub.hub_remote_control_enabled = true;
        let config_service = Arc::new(crate::ConfigService::new(
            database.clone(),
            dir.path().join("settings.toml"),
            settings.clone(),
        ));
        let library = Arc::new(crate::LibraryService::new(
            database.clone(),
            config::Source::default(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.path().join("covers"),
        ));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let services = crate::PlaybackServices {
            settings,
            ..Default::default()
        };
        let session = SessionHandle::spawn_with_player(library, player, services);
        let hub = HubService::new(config_service, creds, session.clone());
        let sink = HubRemoteSink::new(hub.clone(), session.clone());

        // Seed two online devices in the mock hub: self + a peer with encrypted state.
        let (_, state_key) = hub.e2ee_key(STATE_DOMAIN).expect("state key");
        let peer_snap = HubPlaybackSnapshot {
            playing: true,
            position_ms: 12_000,
            duration_ms: 180_000,
            volume: 0.7,
            muted: false,
            updated_at_unix_ms: unix_now_ms(),
            track: Some(HubTrackSummary {
                key: "song-1".into(),
                service: Some("jellyfin".into()),
                title: "Midnight City".into(),
                artist: "M83".into(),
                album: "Hurry Up, We're Dreaming".into(),
                duration_ms: 180_000,
                cover_url: Some("https://example.com/cover.jpg".into()),
            }),
        };
        let (ct, nonce) =
            crypto::encrypt_json(&state_key, &state_aad("user-42", "device-peer"), &peer_snap)
                .expect("encrypt peer snap");
        let (peer_tx, mut peer_rx) = mpsc::channel::<Result<ServerTunnelFrame, Status>>(8);
        {
            let mut guard = mock_state.lock().await;
            guard.relayed_tx = Some(peer_tx);
            guard.online = vec![
                OnlineDevice {
                    device_id: "device-local".into(),
                    name: "This Machine".into(),
                    platform: "linux".into(),
                    public_key: vec![1, 2, 3],
                    state_ciphertext: Vec::new(),
                    state_nonce: Vec::new(),
                    last_heartbeat_unix_ms: unix_now_ms(),
                },
                OnlineDevice {
                    device_id: "device-peer".into(),
                    name: "Living Room PC".into(),
                    platform: "windows".into(),
                    public_key: vec![4, 5, 6],
                    state_ciphertext: ct,
                    state_nonce: nonce,
                    last_heartbeat_unix_ms: unix_now_ms(),
                },
            ];
        }

        // `devices()` filters out self and exposes the peer with the `hub:` prefix.
        let devices = sink.devices().await.expect("list devices");
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id, "hub:device-peer");
        assert_eq!(devices[0].name, "Living Room PC");
        assert_eq!(devices[0].kind, "Kopuz (Windows)");
        assert!(!devices[0].active);

        // Selecting the peer attaches the sink and reports its decrypted track state.
        sink.select_device(Some("hub:device-peer".into()))
            .await
            .expect("select peer");
        assert!(sink.is_selected());

        // Sending a seek command encrypts and relays it to the peer's tunnel.
        sink.seek(45_000).await.expect("send seek");
        let frame = tokio::time::timeout(Duration::from_secs(2), peer_rx.recv())
            .await
            .expect("timeout")
            .expect("frame")
            .expect("ok frame");
        let Some(server_tunnel_frame::Payload::Command(relayed)) = frame.payload else {
            panic!("expected relayed command frame");
        };
        let (_, cmd_key) = hub.e2ee_key(CMD_DOMAIN).expect("cmd key");
        let decoded: HubRemoteCommand = crypto::decrypt_json(
            &cmd_key,
            &cmd_aad("user-42", "device-peer"),
            &relayed.ciphertext,
            &relayed.nonce,
        )
        .expect("decrypt command");
        assert_eq!(
            decoded,
            HubRemoteCommand::Seek {
                position_ms: 45_000
            }
        );

        // A device picked while the Stop is in flight keeps the selection.
        let held = mock_state.lock().await;
        let mut letting_go = Box::pin(sink.select_device(None));
        assert!(
            tokio::time::timeout(Duration::ZERO, &mut letting_go)
                .await
                .is_err(),
            "the Stop waits on the hub"
        );
        sink.with_state(|state| {
            state.picks = state.picks.wrapping_add(1);
            state.selected = Some("device-other".into());
            state.generation = state.generation.wrapping_add(1);
        });
        drop(held);
        letting_go.await.expect("deselect");
        assert!(sink.is_selected(), "the newer pick survives the old Stop");

        sink.select_device(None).await.expect("deselect");
        assert!(!sink.is_selected());

        // A deselect that starts while a pick is still looking its peer up wins.
        let held = mock_state.lock().await;
        let mut picking = Box::pin(sink.select_device(Some("hub:device-peer".into())));
        assert!(
            tokio::time::timeout(Duration::ZERO, &mut picking)
                .await
                .is_err(),
            "the lookup waits on the hub"
        );
        sink.select_device(None).await.expect("deselect");
        drop(held);
        picking.await.expect("the overtaken pick gives way");
        assert!(!sink.is_selected());

        // So does one overtaken by a playback target chosen through the API, while it is
        // still looking its peer up and nothing is selected yet.
        use api::PlayerApi as _;
        let api = crate::session::LocalApi::new(session.clone())
            .with_hub_remote(sink.clone())
            .with_targets(crate::targets::Targets::new(vec![Arc::new(Speaker)]));
        let held = mock_state.lock().await;
        let before = sink.with_state(|state| state.picks);
        let mut picking =
            Box::pin(api.select_external_device("local".into(), Some("hub:device-peer".into())));
        while sink.with_state(|state| state.picks) == before {
            assert!(
                tokio::time::timeout(Duration::from_millis(10), &mut picking)
                    .await
                    .is_err(),
                "the lookup waits on the hub"
            );
        }
        api.select_external_device("local".into(), Some("test:speaker".into()))
            .await
            .expect("play on the target");
        drop(held);
        picking.await.expect("the overtaken pick gives way");
        assert!(
            !sink.is_selected(),
            "the hub pick does not attach over the target"
        );
    }

    struct Speaker;

    #[async_trait::async_trait]
    impl crate::targets::TargetBackend for Speaker {
        fn prefix(&self) -> &'static str {
            "test:"
        }

        fn label(&self) -> &'static str {
            "Test"
        }

        fn targets(&self) -> Vec<crate::targets::Target> {
            Vec::new()
        }

        async fn connect(
            &self,
            _id: &str,
            _link: player::engine::TargetLink,
        ) -> Result<Box<dyn player::engine::AudioSink>, ApiError> {
            Ok(Box::new(player::engine::NullSink::new()))
        }
    }

    #[tokio::test]
    async fn mismatched_account_key_is_refused_and_idle_peer_receives_handoff() {
        let (url, mock_state) = spawn_mock_remote().await;
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("test.db")).await.expect("db");
        let creds = crate::credentials::CredentialStore::load(&database)
            .await
            .expect("creds");
        creds
            .update(|c| {
                c.hub.access_token = "test-token".into();
                c.hub.access_expires_at_unix = utils::unix_now() + 3600;
                c.hub.user_id = "user-42".into();
                c.hub.account_key = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE".into();
                c.hub.account_key_user_id = "user-42".into();
                c.hub.device_id = "device-local".into();
                c.hub.device_public_key = "cHVibGlj".into();
                c.hub.device_secret_key = "c2VjcmV0".into();
                c.hub.url = url.clone();
            })
            .await
            .expect("save creds");

        let mut settings = config::Settings::default();
        settings.hub.hub_url = url.clone();
        settings.hub.hub_remote_control_enabled = true;
        let config_service = Arc::new(crate::ConfigService::new(
            database.clone(),
            dir.path().join("settings.toml"),
            settings.clone(),
        ));
        let library = Arc::new(crate::LibraryService::new(
            database.clone(),
            config::Source::default(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.path().join("covers"),
        ));
        let local_track = Track {
            id: TrackId::Server {
                service: MusicService::YtMusic,
                item_id: "vid-123".into(),
            },
            cover: Some("https://i.ytimg.com/vi/vid-123/hqdefault.jpg".into()),
            album_id: String::new(),
            title: "Hacking to the Gate".into(),
            artist: "Kanako Ito".into(),
            album: "Steins;Gate".into(),
            duration: 257,
            khz: 48,
            bitrate: 128,
            bit_depth: 0,
            bpm: None,
            track_number: None,
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            artists: vec!["Kanako Ito".into()],
            credits: Vec::new(),
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        };
        library.register_transient(std::slice::from_ref(&local_track));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_player(
            library.clone(),
            player,
            crate::PlaybackServices {
                settings,
                ..Default::default()
            },
        );
        let hub = HubService::new(config_service, creds, session.clone());
        let sink = HubRemoteSink::new(hub.clone(), session.clone());

        // Peer encrypted with a different account key must be refused instead of blanking playback.
        let other_key = crypto::derive_domain_key(&[9u8; 32], STATE_DOMAIN);
        let (bad_ct, bad_nonce) = crypto::encrypt_json(
            &other_key,
            &state_aad("user-42", "device-bad"),
            &HubPlaybackSnapshot {
                playing: true,
                position_ms: 5_000,
                duration_ms: 180_000,
                volume: 0.8,
                muted: false,
                updated_at_unix_ms: unix_now_ms(),
                track: None,
            },
        )
        .expect("encrypt with other key");
        let (peer_tx, mut peer_rx) = mpsc::channel::<Result<ServerTunnelFrame, Status>>(8);
        {
            let mut guard = mock_state.lock().await;
            guard.relayed_tx = Some(peer_tx);
            guard.online = vec![
                OnlineDevice {
                    device_id: "device-bad".into(),
                    name: "Other Key Mac".into(),
                    platform: "macos".into(),
                    public_key: vec![1],
                    state_ciphertext: bad_ct,
                    state_nonce: bad_nonce,
                    last_heartbeat_unix_ms: unix_now_ms(),
                },
                OnlineDevice {
                    device_id: "device-idle".into(),
                    name: "Idle Mac".into(),
                    platform: "macos".into(),
                    public_key: vec![2],
                    state_ciphertext: Vec::new(),
                    state_nonce: Vec::new(),
                    last_heartbeat_unix_ms: unix_now_ms(),
                },
            ];
        }

        let err = sink
            .select_device(Some("hub:device-bad".into()))
            .await
            .expect_err("wrong key must error");
        assert_eq!(err.code, ErrorCode::SourceRefused);
        assert!(!sink.is_selected());

        // Load a local track, then select the idle peer: device name is reported and track hands off.
        session
            .restore_queue(db::QueueSnapshot {
                version: 1,
                queue: vec![local_track.clone()],
                current_queue_index: 0,
                ..Default::default()
            })
            .await
            .expect("seed queue");
        // Snapshot cover URL should be preserved from the library/transient track.
        let snap =
            snapshot_from_player_state(&session.state(), &session.sources(), &library, 0).await;
        assert_eq!(
            snap.track.as_ref().and_then(|t| t.cover_url.as_deref()),
            Some("https://i.ytimg.com/vi/vid-123/hqdefault.jpg")
        );

        sink.select_device(Some("hub:device-idle".into()))
            .await
            .expect("select idle peer");
        let (_, cmd_key) = hub.e2ee_key(CMD_DOMAIN).expect("cmd key");
        let mut saw_load = false;
        for _ in 0..3 {
            let frame = tokio::time::timeout(Duration::from_secs(2), peer_rx.recv())
                .await
                .expect("timeout")
                .expect("frame")
                .expect("ok frame");
            if let Some(server_tunnel_frame::Payload::Command(relayed)) = frame.payload {
                let decoded: HubRemoteCommand = crypto::decrypt_json(
                    &cmd_key,
                    &cmd_aad("user-42", "device-idle"),
                    &relayed.ciphertext,
                    &relayed.nonce,
                )
                .expect("decrypt cmd");
                if let HubRemoteCommand::LoadTrack { key, title, .. } = decoded {
                    assert_eq!(key, "vid-123");
                    assert_eq!(title, "Hacking to the Gate");
                    saw_load = true;
                    break;
                }
            }
        }
        assert!(saw_load, "expected LoadTrack handoff to idle peer");

        sink.select_device(None).await.expect("deselect");
    }

    #[test]
    fn a_cover_signed_with_the_servers_credentials_is_not_shared() {
        for (service, cover) in [
            (MusicService::Subsonic, "subsonic:song-1"),
            (MusicService::Jellyfin, "jellyfin:song-1:tag"),
            (MusicService::Plex, "plex:/library/metadata/1/thumb/2"),
        ] {
            let server = config::MusicServer {
                url: "https://music.example.com".into(),
                service,
                access_token: Some("SECRET".into()),
                user_id: Some("alice".into()),
                ..Default::default()
            };
            let track = Track {
                id: TrackId::Server {
                    service,
                    item_id: "song-1".into(),
                },
                cover: Some(cover.into()),
                ..crate::session::tests::test_track(&"song-1".to_string())
            };
            assert!(server::cover::track(Some(&server), &track, 512).is_some());
            assert_eq!(public_cover(Some(&server), &track), None, "{service:?}");
        }
    }

    #[test]
    fn extrapolated_position_advances_past_sixty_seconds_up_to_duration() {
        let snap = HubPlaybackSnapshot {
            playing: true,
            position_ms: 10_000,
            duration_ms: 240_000,
            volume: 1.0,
            muted: false,
            updated_at_unix_ms: unix_now_ms() - 120_000,
            track: None,
        };
        let pos = extrapolated_position_ms(&snap);
        assert!((129_000..=135_000).contains(&pos), "got {pos}");

        let past_end = HubPlaybackSnapshot {
            updated_at_unix_ms: unix_now_ms() - 500_000,
            ..snap
        };
        assert_eq!(extrapolated_position_ms(&past_end), 240_000);
    }
}
