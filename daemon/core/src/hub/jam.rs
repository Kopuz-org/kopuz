//! Listen-Together Jam rooms over the Kopuzer hub's `JamService`.
//!
//! Coordinates synchronized playback across multiple listeners (even across
//! different music sources such as Jellyfin, Subsonic, YouTube Music, or local
//! libraries):
//! - Uses NTP-style `JamClockPing` / `JamClockPong` exchanges to estimate the
//!   local-to-server clock offset (`clock_offset_ms`).
//! - Resolves portable [`JamTrack`] descriptors against each listener's active
//!   source (`source_hints` first, then metadata search fallback).
//! - Applies soft pitch-preserving speed nudges (`0.97` / `1.03`) for small
//!   drift (`120 ms` to `2000 ms`) and hard seeks above `2000 ms`.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use api::{
    ApiError, ErrorCode, JamControlPolicy, JamMemberInfo, JamPlaybackInfo, JamRoomState, JamStatus,
    JamTrackInfo, Phase, PlayerCommand, QueueContext, QueueMode, SetQueueRequest, Table,
};
use futures_util::StreamExt;
use hub_proto::tonic::Code;
use hub_proto::v1::jam_service_client::JamServiceClient;
use hub_proto::v1::{
    CreateRoomRequest, JamClientFrame, JamClockPing, JamControlPolicy as HubJamPolicy, JamEnqueue,
    JamHello, JamMember, JamPlaybackState, JamRemoveTrack, JamRoom, JamSetPlayback, JamTrack,
    JoinRoomRequest, LeaveRoomRequest, jam_client_frame, jam_server_frame,
};
use reader::Track;
use server::matching;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::catalog::CatalogService;
use crate::hub::{HubService, authed_request, map_hub_status};
use crate::library::LibraryService;
use crate::session::SessionHandle;

const CLOCK_PING_INTERVAL: Duration = Duration::from_secs(15);
const DRIFT_CHECK_INTERVAL: Duration = Duration::from_secs(2);
const DRIFT_DEADBAND_MS: i64 = 120;
const DRIFT_HARD_SEEK_MS: i64 = 2_000;
const NUDGE_FASTER: f32 = 1.03;
const NUDGE_SLOWER: f32 = 0.97;
const MAX_CLOCK_SAMPLES: usize = 5;
const MAX_SEED_TRACKS: usize = 50;
/// Masters of one recording differ by seconds; a longer gap is another version, which could not play in step.
const SAME_RECORDING_MS: u64 = 30_000;

fn unix_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Extract an uppercase Jam invite code from `kopuz://jam/<code>`,
/// `https://kopuz.moe/jam/<code>`, or `https://kopuz.moe/jam#<code>`.
pub fn parse_jam_link(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = if lower.starts_with("kopuz://jam/") {
        &trimmed["kopuz://jam/".len()..]
    } else if lower.starts_with("https://kopuz.moe/jam/") {
        &trimmed["https://kopuz.moe/jam/".len()..]
    } else if lower.starts_with("https://kopuz.moe/jam#") {
        &trimmed["https://kopuz.moe/jam#".len()..]
    } else {
        return None;
    };
    let code = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .trim();
    validate_invite_code(code)
}

fn validate_invite_code(code: &str) -> Option<String> {
    let trimmed = code.trim();
    if (4..=16).contains(&trimmed.len()) && trimmed.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Some(trimmed.to_ascii_uppercase())
    } else {
        None
    }
}

fn normalize_invite_input(input: &str) -> Result<String, ApiError> {
    if let Some(code) = parse_jam_link(input) {
        return Ok(code);
    }
    validate_invite_code(input)
        .ok_or_else(|| ApiError::invalid_input("invalid Jam invite code or link"))
}

/// NTP-style clock offset estimation: returns `(rtt_ms, server_minus_local_ms)`.
pub(crate) fn compute_clock_offset(
    client_sent_ms: i64,
    server_received_ms: i64,
    server_sent_ms: i64,
    client_received_ms: i64,
) -> (i64, i64) {
    let rtt = (client_received_ms - client_sent_ms)
        .saturating_sub(server_sent_ms - server_received_ms)
        .max(0);
    let offset =
        ((server_received_ms - client_sent_ms) + (server_sent_ms - client_received_ms)) / 2;
    (rtt, offset)
}

/// Target playhead in ms for `playback` at `local_now_ms` given `clock_offset_ms`.
pub(crate) fn target_position_ms(
    playback: &JamPlaybackInfo,
    local_now_ms: i64,
    clock_offset_ms: i64,
) -> u64 {
    if !playback.playing {
        return playback.anchor_position_ms;
    }
    let server_now = local_now_ms.saturating_add(clock_offset_ms);
    let elapsed = server_now.saturating_sub(playback.anchor_server_ms).max(0) as u64;
    let raw = playback.anchor_position_ms.saturating_add(elapsed);
    let cap = playback
        .queue
        .get(playback.current_index as usize)
        .map(|t| t.duration_ms)
        .filter(|&d| d > 0);
    match cap {
        Some(duration) => raw.min(duration),
        None => raw,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DriftAction {
    Normal,
    NudgeSpeed(f32),
    HardSeek(u64),
}

/// Decide how to correct playback drift between `actual_ms` and `target_ms`.
pub(crate) fn drift_correction_action(actual_ms: u64, target_ms: u64) -> DriftAction {
    let drift = actual_ms as i64 - target_ms as i64;
    if drift.abs() < DRIFT_DEADBAND_MS {
        DriftAction::Normal
    } else if drift.abs() > DRIFT_HARD_SEEK_MS {
        DriftAction::HardSeek(target_ms)
    } else if drift > 0 {
        DriftAction::NudgeSpeed(NUDGE_SLOWER)
    } else {
        DriftAction::NudgeSpeed(NUDGE_FASTER)
    }
}

fn policy_to_hub(policy: JamControlPolicy) -> HubJamPolicy {
    match policy {
        JamControlPolicy::HostTransportSharedQueue => HubJamPolicy::HostTransportSharedQueue,
        JamControlPolicy::Everyone => HubJamPolicy::Everyone,
        JamControlPolicy::HostOnly => HubJamPolicy::HostOnly,
    }
}

fn policy_from_hub(value: i32) -> JamControlPolicy {
    match HubJamPolicy::try_from(value).unwrap_or(HubJamPolicy::Unspecified) {
        HubJamPolicy::Everyone => JamControlPolicy::Everyone,
        HubJamPolicy::HostOnly => JamControlPolicy::HostOnly,
        HubJamPolicy::HostTransportSharedQueue | HubJamPolicy::Unspecified => {
            JamControlPolicy::HostTransportSharedQueue
        }
    }
}

async fn track_to_hub(track: &Track) -> JamTrack {
    let mut source_hints = HashMap::new();
    if let Some(service) = track.id.service() {
        source_hints.insert(service.id().to_string(), track.id.key().into_owned());
    }
    let isrc = crate::scrobbler::resolve_track_isrc(track)
        .await
        .unwrap_or_default();
    JamTrack {
        entry_id: String::new(),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_ms: track.duration.saturating_mul(1000),
        musicbrainz_recording_id: track.musicbrainz_recording_id.clone().unwrap_or_default(),
        isrc,
        source_hints,
        added_by_user_id: String::new(),
        added_by_name: String::new(),
    }
}

fn track_from_hub(track: &JamTrack) -> JamTrackInfo {
    let mut source_hints: Vec<(String, String)> = track
        .source_hints
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    source_hints.sort_by(|a, b| a.0.cmp(&b.0));
    JamTrackInfo {
        entry_id: track.entry_id.clone(),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_ms: track.duration_ms,
        musicbrainz_recording_id: track.musicbrainz_recording_id.clone(),
        isrc: track.isrc.clone(),
        source_hints,
        added_by_user_id: track.added_by_user_id.clone(),
        added_by_name: track.added_by_name.clone(),
    }
}

fn member_from_hub(member: &JamMember) -> JamMemberInfo {
    JamMemberInfo {
        user_id: member.user_id.clone(),
        display_name: member.display_name.clone(),
        device_id: member.device_id.clone(),
        is_host: member.is_host,
        joined_at_unix_ms: member.joined_at_unix_ms,
    }
}

fn playback_from_hub(playback: &JamPlaybackState) -> JamPlaybackInfo {
    JamPlaybackInfo {
        rev: playback.rev,
        current_index: playback.current_index,
        playing: playback.playing,
        anchor_server_ms: playback.anchor_server_ms,
        anchor_position_ms: playback.anchor_position_ms,
        queue: playback.queue.iter().map(track_from_hub).collect(),
    }
}

fn room_from_hub(room: &JamRoom, current_user_id: &str, clock_offset_ms: i64) -> JamRoomState {
    let invite_url = format!("kopuz://jam/{}", room.invite_code);
    JamRoomState {
        room_id: room.room_id.clone(),
        invite_code: room.invite_code.clone(),
        name: room.name.clone(),
        host_user_id: room.host_user_id.clone(),
        policy: policy_from_hub(room.policy),
        playback: room
            .playback
            .as_ref()
            .map(playback_from_hub)
            .unwrap_or_default(),
        members: room.members.iter().map(member_from_hub).collect(),
        created_at_unix_ms: room.created_at_unix_ms,
        is_host: !current_user_id.is_empty() && room.host_user_id == current_user_id,
        clock_offset_ms,
        invite_url,
    }
}

#[derive(Default)]
struct JamRuntime {
    room: Option<JamRoomState>,
    connected: bool,
    last_error: Option<String>,
    outbound: Option<mpsc::Sender<JamClientFrame>>,
    stream_task: Option<tokio::task::JoinHandle<()>>,
    drift_task: Option<tokio::task::JoinHandle<()>>,
    /// Lowest-RTT clock samples `(rtt_ms, offset_ms)`.
    clock_samples: Vec<(i64, i64)>,
    clock_offset_ms: i64,
    last_applied_rev: u64,
    loaded_entry_id: Option<String>,
    /// The current entry does not play here, so playback stays paused until one does.
    held: bool,
    current_speed: f32,
}

impl JamRuntime {
    fn record_clock_sample(&mut self, rtt_ms: i64, offset_ms: i64) -> i64 {
        self.clock_samples.push((rtt_ms, offset_ms));
        self.clock_samples.sort_by_key(|(rtt, _)| *rtt);
        self.clock_samples.truncate(MAX_CLOCK_SAMPLES);
        let mut offsets: Vec<i64> = self.clock_samples.iter().map(|(_, o)| *o).collect();
        offsets.sort_unstable();
        let median = offsets[offsets.len() / 2];
        self.clock_offset_ms = median;
        if let Some(room) = self.room.as_mut() {
            room.clock_offset_ms = median;
        }
        median
    }
}

pub struct HubJamService {
    me: OnceLock<Weak<Self>>,
    hub: Arc<HubService>,
    session: SessionHandle,
    library: Arc<LibraryService>,
    catalog: Arc<CatalogService>,
    state: Mutex<JamRuntime>,
}

impl HubJamService {
    pub fn new(
        hub: Arc<HubService>,
        session: SessionHandle,
        library: Arc<LibraryService>,
        catalog: Arc<CatalogService>,
    ) -> Arc<Self> {
        let svc = Arc::new(Self {
            me: OnceLock::new(),
            hub,
            session,
            library,
            catalog,
            state: Mutex::new(JamRuntime {
                current_speed: 1.0,
                ..Default::default()
            }),
        });
        let _ = svc.me.set(Arc::downgrade(&svc));
        svc
    }

    fn arc(&self) -> Result<Arc<Self>, ApiError> {
        self.me
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| ApiError::internal("Jam service is no longer available"))
    }

    fn with_state<T>(&self, edit: impl FnOnce(&mut JamRuntime) -> T) -> T {
        match self.state.lock() {
            Ok(mut state) => edit(&mut state),
            Err(poisoned) => edit(&mut poisoned.into_inner()),
        }
    }

    pub fn status(&self) -> JamStatus {
        self.with_state(|state| JamStatus {
            active: state.room.clone(),
            connected: state.connected,
            last_error: state.last_error.clone(),
        })
    }

    pub async fn create(
        &self,
        name: String,
        policy: JamControlPolicy,
        seed_current_queue: bool,
    ) -> Result<JamRoomState, ApiError> {
        self.hub.require_self_hosted().await?;
        if self.with_state(|s| s.room.is_some()) {
            let _ = self.leave().await;
        }
        let initial_queue = if seed_current_queue {
            let mirror = self.session.queue_mirror().await;
            let start = mirror.position.min(mirror.tracks.len());
            let mut seeded = Vec::new();
            for track in mirror.tracks.iter().skip(start).take(MAX_SEED_TRACKS) {
                seeded.push(track_to_hub(track).await);
            }
            seeded
        } else {
            Vec::new()
        };

        let proto_room = self
            .hub
            .authed_channel_rpc(|channel, token| {
                let name = name.clone();
                let initial_queue = initial_queue.clone();
                async move {
                    let mut client = JamServiceClient::new(channel);
                    let req = authed_request(
                        CreateRoomRequest {
                            name,
                            policy: policy_to_hub(policy) as i32,
                            initial_queue,
                        },
                        &token,
                    )?;
                    client.create_room(req).await.map(|r| r.into_inner())
                }
            })
            .await?;

        self.enter_room(proto_room).await
    }

    pub async fn join(&self, invite_code: String) -> Result<JamRoomState, ApiError> {
        self.hub.require_self_hosted().await?;
        let normalized = normalize_invite_input(&invite_code)?;
        if self.with_state(|s| s.room.is_some()) {
            let _ = self.leave().await;
        }
        let (device_id, _, _, _) = self.hub.ensure_device_identity().await?;
        let proto_room = self
            .hub
            .authed_channel_rpc(|channel, token| {
                let invite_code = normalized.clone();
                let device_id = device_id.clone();
                async move {
                    let mut client = JamServiceClient::new(channel);
                    let req = authed_request(
                        JoinRoomRequest {
                            invite_code,
                            device_id,
                        },
                        &token,
                    )?;
                    client.join_room(req).await.map(|r| r.into_inner())
                }
            })
            .await?;

        self.enter_room(proto_room).await
    }

    pub async fn leave(&self) -> Result<(), ApiError> {
        let (room_id, stream_task, drift_task, was_nudged) = self.with_state(|state| {
            let room_id = state.room.take().map(|r| r.room_id);
            state.connected = false;
            state.last_error = None;
            state.outbound = None;
            state.clock_samples.clear();
            state.clock_offset_ms = 0;
            state.last_applied_rev = 0;
            state.loaded_entry_id = None;
            state.held = false;
            let was_nudged = (state.current_speed - 1.0).abs() > 0.001;
            state.current_speed = 1.0;
            (
                room_id,
                state.stream_task.take(),
                state.drift_task.take(),
                was_nudged,
            )
        });
        if let Some(task) = stream_task
            && Some(task.id()) != tokio::task::try_id()
        {
            task.abort();
        }
        if let Some(task) = drift_task {
            task.abort();
        }
        if was_nudged {
            let _ = self
                .session
                .player_command(PlayerCommand::SetSpeed { speed: 1.0 })
                .await;
        }
        if let Some(room_id) = room_id
            && self.hub.require_self_hosted().await.is_ok()
        {
            let _ = self
                .hub
                .authed_channel_rpc(|channel, token| {
                    let room_id = room_id.clone();
                    async move {
                        let mut client = JamServiceClient::new(channel);
                        let req = authed_request(LeaveRoomRequest { room_id }, &token)?;
                        client.leave_room(req).await.map(|r| r.into_inner())
                    }
                })
                .await;
        }
        self.session.invalidate(Table::Hub);
        Ok(())
    }

    pub async fn set_playback(
        &self,
        current_index: u32,
        playing: bool,
        position_ms: u64,
    ) -> Result<(), ApiError> {
        self.send_frame(JamClientFrame {
            payload: Some(jam_client_frame::Payload::SetPlayback(JamSetPlayback {
                current_index,
                playing,
                position_ms,
            })),
        })
        .await
    }

    pub async fn enqueue(&self, track_keys: Vec<String>, play_next: bool) -> Result<(), ApiError> {
        if track_keys.is_empty() {
            return Ok(());
        }
        let mirror = self.session.queue_mirror().await;
        let mut tracks = Vec::with_capacity(track_keys.len());
        for key in track_keys {
            if let Ok(Some(track)) = self.catalog.track(&key).await {
                tracks.push(track_to_hub(&track).await);
            } else if let Some(track) = mirror.tracks.iter().find(|t| t.id.key() == key) {
                tracks.push(track_to_hub(track).await);
            }
        }
        if tracks.is_empty() {
            return Err(ApiError::not_found(
                "could not resolve any of the requested tracks for the Jam queue",
            ));
        }
        self.send_frame(JamClientFrame {
            payload: Some(jam_client_frame::Payload::Enqueue(JamEnqueue {
                tracks,
                play_next,
            })),
        })
        .await
    }

    pub async fn remove_track(&self, entry_id: String) -> Result<(), ApiError> {
        if entry_id.trim().is_empty() {
            return Err(ApiError::invalid_input("entry_id is required"));
        }
        self.send_frame(JamClientFrame {
            payload: Some(jam_client_frame::Payload::RemoveTrack(JamRemoveTrack {
                entry_id,
            })),
        })
        .await
    }

    async fn send_frame(&self, frame: JamClientFrame) -> Result<(), ApiError> {
        self.hub.require_self_hosted().await?;
        let tx = self
            .with_state(|state| state.outbound.clone())
            .ok_or_else(|| ApiError::invalid_input("not currently connected to a Jam room"))?;
        tx.send(frame)
            .await
            .map_err(|_| ApiError::new(ErrorCode::SourceUnreachable, "Jam stream disconnected"))
    }

    async fn enter_room(&self, proto_room: JamRoom) -> Result<JamRoomState, ApiError> {
        let this = self.arc()?;
        let user_id = self.hub.current_user_id().unwrap_or_default();
        let room = room_from_hub(&proto_room, &user_id, 0);
        let room_id = room.room_id.clone();

        let (prev_stream, prev_drift) = self.with_state(|state| {
            state.room = Some(room.clone());
            state.connected = false;
            state.last_error = None;
            state.clock_samples.clear();
            state.clock_offset_ms = 0;
            state.last_applied_rev = 0;
            state.loaded_entry_id = None;
            state.held = false;
            (state.stream_task.take(), state.drift_task.take())
        });
        if let Some(task) = prev_stream {
            task.abort();
        }
        if let Some(task) = prev_drift {
            task.abort();
        }

        let stream_service = this.clone();
        let stream_room_id = room_id;
        let stream_task = tokio::spawn(async move {
            let mut settings = stream_service.session.settings_watch();
            tokio::select! {
                _ = stream_service.clone().run_jam_stream(stream_room_id) => return,
                _ = settings.wait_for(|settings| config::is_public_hub(&settings.hub.hub_url)) => {}
            }
            let _ = stream_service.leave().await;
        });

        let drift_service = this;
        let drift_task = tokio::spawn(async move {
            drift_service.run_drift_loop().await;
        });

        self.with_state(|state| {
            state.stream_task = Some(stream_task);
            state.drift_task = Some(drift_task);
        });
        self.session.invalidate(Table::Hub);
        Ok(room)
    }

    async fn run_jam_stream(self: Arc<Self>, room_id: String) {
        let mut backoff = Duration::from_secs(2);
        loop {
            let still_in_room =
                self.with_state(|s| s.room.as_ref().is_some_and(|room| room.room_id == room_id));
            if !still_in_room {
                return;
            }

            let started = std::time::Instant::now();
            match self.connect_once(&room_id).await {
                Ok(()) => {
                    self.with_state(|s| {
                        s.connected = false;
                        s.outbound = None;
                    });
                    self.session.invalidate(Table::Hub);
                    if started.elapsed() >= Duration::from_secs(30) {
                        backoff = Duration::from_secs(2);
                    }
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(Duration::from_secs(20));
                }
                Err(error) => {
                    tracing::debug!(%error, "JamStream disconnected");
                    self.with_state(|s| {
                        s.connected = false;
                        s.outbound = None;
                        s.last_error = Some(error.message);
                    });
                    self.session.invalidate(Table::Hub);
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(Duration::from_secs(20));
                }
            }
        }
    }

    async fn connect_once(&self, room_id: &str) -> Result<(), ApiError> {
        self.hub.require_self_hosted().await?;
        let (device_id, _, _, _) = self.hub.ensure_device_identity().await?;
        let token = self.hub.access_token().await?;
        let (_, channel) = self.hub.stream_channel().await?;
        let mut client = JamServiceClient::new(channel);

        let (tx, rx) = mpsc::channel::<JamClientFrame>(64);
        let _ = tx
            .send(JamClientFrame {
                payload: Some(jam_client_frame::Payload::Hello(JamHello {
                    room_id: room_id.to_string(),
                    device_id,
                })),
            })
            .await;

        let request = authed_request(ReceiverStream::new(rx), &token).map_err(map_hub_status)?;
        let mut inbound = match client.jam_stream(request).await {
            Ok(resp) => resp.into_inner(),
            Err(status) if status.code() == Code::Unauthenticated => {
                let _ = self.hub.refresh_access_token(&token).await?;
                return Err(ApiError::new(
                    ErrorCode::SourceAuthExpired,
                    "hub access token refreshed; reconnecting Jam stream",
                ));
            }
            Err(status) => return Err(map_hub_status(status)),
        };

        self.with_state(|state| {
            state.connected = true;
            state.last_error = None;
            state.outbound = Some(tx.clone());
        });
        self.session.invalidate(Table::Hub);

        // Send initial clock ping right away so clock offset stabilizes quickly.
        let _ = tx
            .send(JamClientFrame {
                payload: Some(jam_client_frame::Payload::ClockPing(JamClockPing {
                    client_sent_ms: unix_now_ms(),
                })),
            })
            .await;

        let mut ping_interval = tokio::time::interval(CLOCK_PING_INTERVAL);
        ping_interval.tick().await;

        let user_id = self.hub.current_user_id().unwrap_or_default();
        loop {
            tokio::select! {
                frame = inbound.next() => match frame {
                    Some(Ok(msg)) => match msg.payload {
                        Some(jam_server_frame::Payload::RoomSnapshot(snapshot)) => {
                            let updated = self.with_state(|state| {
                                let room = room_from_hub(&snapshot, &user_id, state.clock_offset_ms);
                                let playback = room.playback.clone();
                                state.room = Some(room);
                                playback
                            });
                            self.session.invalidate(Table::Hub);
                            self.apply_jam_playback(&updated).await;
                        }
                        Some(jam_server_frame::Payload::PlaybackUpdated(playback)) => {
                            let updated = playback_from_hub(&playback);
                            self.with_state(|state| {
                                if let Some(room) = state.room.as_mut() {
                                    room.playback = updated.clone();
                                }
                            });
                            self.session.invalidate(Table::Hub);
                            self.apply_jam_playback(&updated).await;
                        }
                        Some(jam_server_frame::Payload::ClockPong(pong)) => {
                            let now = unix_now_ms();
                            let (rtt, offset) = compute_clock_offset(
                                pong.client_sent_ms,
                                pong.server_received_ms,
                                pong.server_sent_ms,
                                now,
                            );
                            self.with_state(|state| {
                                state.record_clock_sample(rtt, offset);
                            });
                        }
                        Some(jam_server_frame::Payload::MemberJoined(member)) => {
                            let info = member_from_hub(&member);
                            self.with_state(|state| {
                                if let Some(room) = state.room.as_mut() {
                                    room.members.retain(|m| m.user_id != info.user_id);
                                    room.members.push(info);
                                }
                            });
                            self.session.invalidate(Table::Hub);
                        }
                        Some(jam_server_frame::Payload::MemberLeftUserId(left_user_id)) => {
                            self.with_state(|state| {
                                if let Some(room) = state.room.as_mut() {
                                    room.members.retain(|m| m.user_id != left_user_id);
                                }
                            });
                            self.session.invalidate(Table::Hub);
                        }
                        Some(jam_server_frame::Payload::ErrorMessage(msg)) => {
                            self.with_state(|state| state.last_error = Some(msg));
                            self.session.invalidate(Table::Hub);
                        }
                        None => {}
                    },
                    Some(Err(status)) => return Err(map_hub_status(status)),
                    None => return Ok(()),
                },
                _ = ping_interval.tick() => {
                    let ping = JamClientFrame {
                        payload: Some(jam_client_frame::Payload::ClockPing(JamClockPing {
                            client_sent_ms: unix_now_ms(),
                        })),
                    };
                    if tx.send(ping).await.is_err() {
                        return Ok(());
                    }
                }
            }
        }
    }

    async fn apply_jam_playback(&self, playback: &JamPlaybackInfo) {
        let Some(track) = playback.queue.get(playback.current_index as usize) else {
            return;
        };
        let (should_load, clock_offset) = self.with_state(|state| {
            if playback.rev < state.last_applied_rev {
                return (None, state.clock_offset_ms);
            }
            state.last_applied_rev = playback.rev;
            let needs_load = state.loaded_entry_id.as_deref() != Some(track.entry_id.as_str());
            (Some(needs_load), state.clock_offset_ms)
        });
        let Some(needs_load) = should_load else {
            return;
        };

        let target_ms = target_position_ms(playback, unix_now_ms(), clock_offset);
        if needs_load && let Err(reason) = self.load_jam_track(track).await {
            tracing::info!(
                title = %track.title,
                artist = %track.artist,
                isrc = %track.isrc,
                %reason,
                "jam: holding playback until the next track that plays here"
            );
            let _ = self.session.player_command(PlayerCommand::Pause).await;
            self.with_state(|state| {
                state.loaded_entry_id = None;
                state.held = true;
                state.last_error = Some(reason);
            });
            self.session.invalidate(Table::Hub);
            return;
        }

        if playback.playing {
            let _ = self.session.player_command(PlayerCommand::Play).await;
            if target_ms > 0 {
                let _ = self
                    .session
                    .player_command(PlayerCommand::Seek {
                        position_ms: target_ms,
                        expected_token: None,
                    })
                    .await;
            }
        } else {
            let _ = self.session.player_command(PlayerCommand::Pause).await;
            let _ = self
                .session
                .player_command(PlayerCommand::Seek {
                    position_ms: playback.anchor_position_ms,
                    expected_token: None,
                })
                .await;
        }
    }

    /// Replaces the queue with `track`, or says why it does not play here.
    async fn load_jam_track(&self, track: &JamTrackInfo) -> Result<(), String> {
        let key = self.resolve_jam_track(track).await.ok_or_else(|| {
            format!(
                "Could not match \"{} - {}\" on your active music source",
                track.artist, track.title
            )
        })?;
        self.session
            .set_queue(SetQueueRequest {
                mode: QueueMode::Replace,
                context: QueueContext::Tracks { keys: vec![key] },
                start_index: Some(0),
                shuffle: None,
            })
            .await
            .map_err(|error| error.message)?;
        self.with_state(|state| {
            state.loaded_entry_id = Some(track.entry_id.clone());
            state.held = false;
            state.last_error = None;
        });
        Ok(())
    }

    async fn resolve_jam_track(&self, track: &JamTrackInfo) -> Option<String> {
        let active_service = self
            .session
            .sources()
            .server
            .as_ref()
            .map(|srv| srv.service.id());
        if let Some(active) = active_service
            && let Some((_, hint_key)) = track
                .source_hints
                .iter()
                .find(|(service, _)| service == active)
            && let Ok(Some(found)) = self.catalog.track(hint_key).await
            && (self.catalog.keys_are_universal()
                || matching::rank(&found.title, &found.artist, &track.title, &track.artist)
                    .is_some())
        {
            return Some(found.id.key().into_owned());
        }

        let isrc = Some(track.isrc.trim().to_string()).filter(|isrc| !isrc.is_empty());
        for query in isrc
            .into_iter()
            .chain(matching::queries(&track.artist, &track.title))
        {
            if let Ok(results) = self.library.search(&query).await
                && let Some(best) = pick_best_track(&results.tracks, track)
            {
                return Some(best);
            }
        }
        None
    }

    async fn run_drift_loop(self: Arc<Self>) {
        loop {
            tokio::time::sleep(DRIFT_CHECK_INTERVAL).await;
            let snapshot = self.with_state(|state| {
                let room = state.room.as_ref()?;
                Some((
                    room.playback.clone(),
                    state.clock_offset_ms,
                    state.current_speed,
                    state.held,
                ))
            });
            let Some((playback, clock_offset, current_speed, held)) = snapshot else {
                return;
            };
            if held || !playback.playing {
                if (current_speed - 1.0).abs() > 0.001 {
                    let _ = self
                        .session
                        .player_command(PlayerCommand::SetSpeed { speed: 1.0 })
                        .await;
                    self.with_state(|state| state.current_speed = 1.0);
                }
                continue;
            }

            let player = self.session.state();
            if player.phase != Phase::Playing {
                continue;
            }
            let Some(pos) = player.position else {
                continue;
            };
            let actual_ms = if pos.playing {
                pos.ms
                    .saturating_add(player.now_ms.saturating_sub(pos.at_ms))
            } else {
                pos.ms
            };
            let target_ms = target_position_ms(&playback, unix_now_ms(), clock_offset);
            match drift_correction_action(actual_ms, target_ms) {
                DriftAction::Normal => {
                    if (current_speed - 1.0).abs() > 0.001 {
                        let _ = self
                            .session
                            .player_command(PlayerCommand::SetSpeed { speed: 1.0 })
                            .await;
                        self.with_state(|state| state.current_speed = 1.0);
                    }
                }
                DriftAction::NudgeSpeed(speed) => {
                    if (current_speed - speed).abs() > 0.001 {
                        let _ = self
                            .session
                            .player_command(PlayerCommand::SetSpeed { speed })
                            .await;
                        self.with_state(|state| state.current_speed = speed);
                    }
                }
                DriftAction::HardSeek(pos_ms) => {
                    if (current_speed - 1.0).abs() > 0.001 {
                        let _ = self
                            .session
                            .player_command(PlayerCommand::SetSpeed { speed: 1.0 })
                            .await;
                        self.with_state(|state| state.current_speed = 1.0);
                    }
                    let _ = self
                        .session
                        .player_command(PlayerCommand::Seek {
                            position_ms: pos_ms,
                            expected_token: None,
                        })
                        .await;
                }
            }
        }
    }
}

fn pick_best_track(candidates: &[api::TrackInfo], target: &JamTrackInfo) -> Option<String> {
    if !target.musicbrainz_recording_id.is_empty()
        && let Some(exact) = candidates.iter().find(|t| {
            t.musicbrainz_recording_id.as_deref() == Some(target.musicbrainz_recording_id.as_str())
        })
    {
        return Some(exact.key.clone());
    }
    candidates
        .iter()
        .filter_map(|track| {
            let rank = matching::rank(&track.title, &track.artist, &target.title, &target.artist)?;
            let off_by = match track.duration_ms {
                Some(duration) if target.duration_ms > 0 => duration.abs_diff(target.duration_ms),
                _ => 0,
            };
            let same_album = track.album.eq_ignore_ascii_case(target.album.trim());
            (off_by <= SAME_RECORDING_MS)
                .then_some(((Reverse(rank), !same_album, off_by), &track.key))
        })
        .min_by_key(|(order, _)| *order)
        .map(|(_, key)| key.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::Pin;

    use hub_proto::tonic::transport::Server;
    use hub_proto::tonic::{Request, Response, Status, Streaming};
    use hub_proto::v1::jam_service_server::{JamService, JamServiceServer};
    use hub_proto::v1::{JamClockPong, JamServerFrame, LeaveRoomResponse};
    use tokio::net::TcpListener;
    use tokio::sync::Mutex as AsyncMutex;
    use tokio_stream::Stream;
    use tokio_stream::wrappers::TcpListenerStream;

    #[test]
    fn parses_jam_invite_links_and_computes_drift_actions() {
        assert_eq!(parse_jam_link("kopuz://jam/abc234"), Some("ABC234".into()));
        assert_eq!(
            parse_jam_link("https://kopuz.moe/jam/XYZ987?foo=1"),
            Some("XYZ987".into())
        );
        assert_eq!(
            parse_jam_link("https://kopuz.moe/jam#ROOM42"),
            Some("ROOM42".into())
        );
        assert_eq!(parse_jam_link("kopuz://j/1/ytmusic/p0/abc"), None);
        assert_eq!(parse_jam_link("kopuz://jam/.."), None);

        let (rtt, offset) = compute_clock_offset(1_000, 1_520, 1_530, 1_050);
        assert_eq!(rtt, 40);
        assert_eq!(offset, 500);

        let playback = JamPlaybackInfo {
            rev: 1,
            current_index: 0,
            playing: true,
            anchor_server_ms: 10_000,
            anchor_position_ms: 5_000,
            queue: vec![JamTrackInfo {
                duration_ms: 60_000,
                ..Default::default()
            }],
        };
        assert_eq!(target_position_ms(&playback, 11_000, 500), 6_500);

        assert_eq!(drift_correction_action(5_050, 5_000), DriftAction::Normal);
        assert_eq!(
            drift_correction_action(5_500, 5_000),
            DriftAction::NudgeSpeed(NUDGE_SLOWER)
        );
        assert_eq!(
            drift_correction_action(4_500, 5_000),
            DriftAction::NudgeSpeed(NUDGE_FASTER)
        );
        assert_eq!(
            drift_correction_action(9_000, 5_000),
            DriftAction::HardSeek(5_000)
        );
    }

    #[derive(Default)]
    struct MockJamState {
        left_room: Option<String>,
        last_playback: Option<JamSetPlayback>,
        removed_entry: Option<String>,
    }

    #[derive(Clone, Default)]
    struct MockJamServer {
        state: Arc<AsyncMutex<MockJamState>>,
    }

    impl MockJamServer {
        fn sample_room() -> JamRoom {
            JamRoom {
                room_id: "room-1".into(),
                invite_code: "JAM123".into(),
                name: "Test Jam".into(),
                host_user_id: "user-42".into(),
                policy: HubJamPolicy::Everyone as i32,
                playback: Some(JamPlaybackState {
                    rev: 1,
                    current_index: 0,
                    playing: false,
                    anchor_server_ms: unix_now_ms(),
                    anchor_position_ms: 0,
                    queue: Vec::new(),
                }),
                members: vec![JamMember {
                    user_id: "user-42".into(),
                    display_name: "Alice".into(),
                    device_id: "device-local".into(),
                    is_host: true,
                    joined_at_unix_ms: unix_now_ms(),
                }],
                created_at_unix_ms: unix_now_ms(),
            }
        }
    }

    #[hub_proto::tonic::async_trait]
    impl JamService for MockJamServer {
        type JamStreamStream = Pin<Box<dyn Stream<Item = Result<JamServerFrame, Status>> + Send>>;

        async fn create_room(
            &self,
            _request: Request<CreateRoomRequest>,
        ) -> Result<Response<JamRoom>, Status> {
            Ok(Response::new(Self::sample_room()))
        }

        async fn join_room(
            &self,
            _request: Request<JoinRoomRequest>,
        ) -> Result<Response<JamRoom>, Status> {
            Ok(Response::new(Self::sample_room()))
        }

        async fn leave_room(
            &self,
            request: Request<LeaveRoomRequest>,
        ) -> Result<Response<LeaveRoomResponse>, Status> {
            self.state.lock().await.left_room = Some(request.into_inner().room_id);
            Ok(Response::new(LeaveRoomResponse {}))
        }

        async fn jam_stream(
            &self,
            request: Request<Streaming<JamClientFrame>>,
        ) -> Result<Response<Self::JamStreamStream>, Status> {
            let mut inbound = request.into_inner();
            let (tx, rx) = mpsc::channel::<Result<JamServerFrame, Status>>(32);
            let state = self.state.clone();
            tokio::spawn(async move {
                while let Some(Ok(frame)) = inbound.next().await {
                    match frame.payload {
                        Some(jam_client_frame::Payload::Hello(_)) => {
                            let _ = tx
                                .send(Ok(JamServerFrame {
                                    payload: Some(jam_server_frame::Payload::RoomSnapshot(
                                        Self::sample_room(),
                                    )),
                                }))
                                .await;
                        }
                        Some(jam_client_frame::Payload::ClockPing(ping)) => {
                            let server_time = ping.client_sent_ms + 250;
                            let _ = tx
                                .send(Ok(JamServerFrame {
                                    payload: Some(jam_server_frame::Payload::ClockPong(
                                        JamClockPong {
                                            client_sent_ms: ping.client_sent_ms,
                                            server_received_ms: server_time,
                                            server_sent_ms: server_time,
                                        },
                                    )),
                                }))
                                .await;
                        }
                        Some(jam_client_frame::Payload::SetPlayback(cmd)) => {
                            state.lock().await.last_playback = Some(cmd);
                            let _ = tx
                                .send(Ok(JamServerFrame {
                                    payload: Some(jam_server_frame::Payload::PlaybackUpdated(
                                        JamPlaybackState {
                                            rev: 2,
                                            current_index: cmd.current_index,
                                            playing: cmd.playing,
                                            anchor_server_ms: unix_now_ms(),
                                            anchor_position_ms: cmd.position_ms,
                                            queue: Vec::new(),
                                        },
                                    )),
                                }))
                                .await;
                        }
                        Some(jam_client_frame::Payload::RemoveTrack(rem)) => {
                            state.lock().await.removed_entry = Some(rem.entry_id);
                        }
                        _ => {}
                    }
                }
            });
            Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
        }
    }

    /// A Jam service signed in to the hub at `url`, over the library in `database`.
    async fn jam_service(
        dir: &std::path::Path,
        database: &db::Db,
        url: String,
        configure: impl FnOnce(&mut config::Settings),
    ) -> (Arc<HubJamService>, Arc<crate::ConfigService>, SessionHandle) {
        let creds = crate::credentials::CredentialStore::load(database)
            .await
            .expect("creds");
        creds
            .update(|c| {
                c.hub.access_token = "test-token".into();
                c.hub.access_expires_at_unix = utils::unix_now() + 3600;
                c.hub.user_id = "user-42".into();
                c.hub.device_id = "device-local".into();
                c.hub.device_public_key = "cHVibGlj".into();
                c.hub.url = url.clone();
            })
            .await
            .expect("save creds");

        let mut settings = config::Settings::default();
        settings.hub.hub_url = url;
        configure(&mut settings);
        let config_service = Arc::new(crate::ConfigService::new(
            database.clone(),
            dir.join("settings.toml"),
            settings.clone(),
        ));
        let library = Arc::new(crate::LibraryService::new(
            database.clone(),
            config::Source::default(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.join("covers"),
        ));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_factory(
            library.clone(),
            player,
            crate::PlaybackServices {
                settings,
                ..Default::default()
            },
            Arc::new(|_| Some(crate::session::tests::wav_factory(60))),
        );
        let catalog =
            crate::CatalogService::new(database.clone(), session.clone(), library.clone());
        config_service.attach_session(session.clone());
        let hub = HubService::new(config_service.clone(), creds, session.clone());
        let jam = HubJamService::new(hub, session.clone(), library, catalog);
        (jam, config_service, session)
    }

    #[test]
    fn a_jam_track_matches_the_song_or_holds() {
        let wanted = JamTrackInfo {
            title: "Long Player Two".into(),
            artist: "Aurora Fixture".into(),
            album: "Marathon".into(),
            duration_ms: 200_000,
            isrc: "USRC17607839".into(),
            ..Default::default()
        };
        let row = |key: &str, title: &str, artist: &str, album: &str, duration_ms| api::TrackInfo {
            key: key.into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            duration_ms: Some(duration_ms),
            ..Default::default()
        };
        let strangers = [
            row("lights", "Wizards In Winter", "christmas53142", "", 200_000),
            row(
                "sibling",
                "Long Player One",
                "Aurora Fixture",
                "Marathon",
                200_000,
            ),
            row(
                "extended",
                "Long Player Two",
                "Aurora Fixture",
                "Marathon",
                400_000,
            ),
        ];
        assert_eq!(pick_best_track(&strangers, &wanted), None);

        let mut rows = strangers.to_vec();
        rows.push(row(
            "best-of",
            "Long Player Two",
            "Aurora Fixture",
            "Best Of",
            200_000,
        ));
        rows.push(row(
            "same",
            "Long Player Two",
            "Aurora Fixture",
            "Marathon",
            201_000,
        ));
        assert_eq!(pick_best_track(&rows, &wanted), Some("same".into()));
    }

    #[tokio::test]
    async fn creates_room_syncs_clock_and_sends_jam_commands() {
        let server = MockJamServer::default();
        let mock_state = server.state.clone();
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let incoming = TcpListenerStream::new(listener);
        tokio::spawn(async move {
            let _ = Server::builder()
                .add_service(JamServiceServer::new(server))
                .serve_with_incoming(incoming)
                .await;
        });

        let url = format!("http://{addr}");
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("jam.db")).await.expect("db");
        let (jam, config_service, _) = jam_service(dir.path(), &database, url, |_| {}).await;

        let room = jam
            .create("Test Jam".into(), JamControlPolicy::Everyone, false)
            .await
            .expect("create jam");
        assert_eq!(room.invite_code, "JAM123");
        assert!(room.is_host);

        // Wait briefly for the JamStream to connect and complete the initial clock ping.
        let mut connected = false;
        for _ in 0..40 {
            let status = jam.status();
            if status.connected
                && status
                    .active
                    .as_ref()
                    .is_some_and(|r| r.clock_offset_ms != 0)
            {
                connected = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(
            connected,
            "JamStream should connect and estimate clock offset"
        );

        jam.set_playback(0, true, 12_000)
            .await
            .expect("set playback");
        jam.remove_track("entry-9".into())
            .await
            .expect("remove track");
        tokio::time::sleep(Duration::from_millis(100)).await;

        {
            let guard = mock_state.lock().await;
            let pb = guard.last_playback.as_ref().expect("playback received");
            assert!(pb.playing);
            assert_eq!(pb.position_ms, 12_000);
            assert_eq!(guard.removed_entry.as_deref(), Some("entry-9"));
        }

        jam.leave().await.expect("leave");
        assert!(jam.status().active.is_none());
        assert_eq!(mock_state.lock().await.left_room.as_deref(), Some("room-1"));

        jam.create("Second".into(), JamControlPolicy::Everyone, false)
            .await
            .unwrap();
        config_service
            .edit(vec![config::SettingsEdit::Hub(config::HubEdit::HubUrl(
                config::DEFAULT_HUB_URL.into(),
            ))])
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while jam.status().active.is_some() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("switching to public sync leaves the self-hosted room");
        assert_eq!(
            jam.join("JAM123".into()).await.unwrap_err().code,
            ErrorCode::Unsupported
        );
        assert_eq!(
            jam.create("Blocked".into(), JamControlPolicy::Everyone, false)
                .await
                .unwrap_err()
                .code,
            ErrorCode::Unsupported
        );
    }

    #[test]
    fn pick_best_track_rejects_unrelated_candidates() {
        let unrelated = api::TrackInfo {
            key: "wrong".into(),
            title: "Completely Different".into(),
            artist: "Nobody".into(),
            duration_ms: Some(180_000),
            ..Default::default()
        };
        let target = JamTrackInfo {
            entry_id: "e1".into(),
            title: "Target Song".into(),
            artist: "Target Artist".into(),
            album: String::new(),
            duration_ms: 180_000,
            musicbrainz_recording_id: String::new(),
            isrc: String::new(),
            source_hints: Vec::new(),
            added_by_user_id: String::new(),
            added_by_name: String::new(),
        };
        assert_eq!(pick_best_track(&[unrelated], &target), None);
    }

    #[tokio::test]
    async fn a_jam_track_that_does_not_play_here_pauses_and_says_why() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("jam.db")).await.expect("db");
        let file = |name: &str, title: &str| Track {
            title: title.into(),
            artist: "Synth".into(),
            ..crate::session::tests::test_track(&name.to_string())
        };
        database
            .upsert_tracks(
                &config::Source::default(),
                &[file("a.flac", "Earlier"), file("b.flac", "Neon Rain [AI]")],
            )
            .await
            .expect("tracks");
        let (jam, _config, session) = jam_service(
            dir.path(),
            &database,
            "http://127.0.0.1:1".into(),
            |settings| {
                settings.playback.block_ai_music = true;
            },
        )
        .await;
        session
            .set_queue(SetQueueRequest {
                mode: QueueMode::Replace,
                context: QueueContext::Tracks {
                    keys: vec!["a.flac".into()],
                },
                start_index: Some(0),
                shuffle: None,
            })
            .await
            .expect("earlier song");
        crate::session::tests::wait_committed(&crate::LocalApi::new(session.clone())).await;

        for (rev, title, reason) in [
            (1, "No Such Song", "Could not match"),
            (2, "Neon Rain [AI]", "AI-generated"),
        ] {
            session
                .player_command(PlayerCommand::Play)
                .await
                .expect("play");
            jam.apply_jam_playback(&JamPlaybackInfo {
                rev,
                playing: true,
                anchor_server_ms: unix_now_ms(),
                anchor_position_ms: 30_000,
                queue: vec![JamTrackInfo {
                    entry_id: title.into(),
                    title: title.into(),
                    artist: "Synth".into(),
                    ..Default::default()
                }],
                ..Default::default()
            })
            .await;
            let error = jam.status().last_error.expect("a reason");
            assert!(error.contains(reason), "{error}");
            let state = session.state();
            assert_eq!(state.phase, Phase::Paused, "{title}");
            assert!(state.position.is_none_or(|position| position.ms < 30_000));
        }
    }
}
