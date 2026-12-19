//! End-to-end encrypted cross-device library sync over Kopuzer's `SyncService`.
//!
//! - Captures local mutations (favorites, play counts) into SQLite's durable
//!   `hub_sync_outbox` with monotonic `client_seq` and Hybrid Logical Clock
//!   timestamps (`hlc_ms`).
//! - Encrypts every op payload with AES-256-GCM before `PushOps` so the hub
//!   server stores and relays only opaque ciphertexts.
//! - Pulls backlogged ops via `PullOps` and streams live updates from peer
//!   devices via `WatchOps`, converging deterministically through
//!   `hub_sync_lww` (`(hlc_ms, device_id)` last-write-wins).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use api::{ApiError, ApiEvent, ErrorCode, HubSyncStatus, Table};
use config::Source;
use futures_util::{StreamExt, TryFutureExt};
use hub_proto::tonic::Code;
use hub_proto::v1::sync_service_client::SyncServiceClient;
use hub_proto::v1::{EncryptedOp, IncomingOp, PullOpsRequest, PushOpsRequest, WatchOpsRequest};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex as AsyncMutex, broadcast};

use crate::hub::{HubService, authed_request, crypto, map_hub_status};
use crate::session::SessionHandle;

pub(crate) const SYNC_DOMAIN: &str = "sync-ops-v1";
pub(crate) const KEY_VERSION: u32 = 1;
const PUSH_BATCH_LIMIT: u32 = 200;
const PULL_BATCH_LIMIT: u32 = 250;
const PERIODIC_SYNC_INTERVAL: Duration = Duration::from_secs(60);
const HANDOFF_THROTTLE: Duration = Duration::from_secs(5);

const NS_FAVORITES: &str = "favorites";
const NS_PLAY_COUNTS: &str = "play_counts";

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) fn unix_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn op_aad(user_id: &str, namespace: &str, device_id: &str, client_seq: u64) -> Vec<u8> {
    format!("sync:{user_id}:{namespace}:{device_id}:{client_seq}").into_bytes()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case")]
enum SyncOpPayload {
    FavoriteSet {
        source: String,
        track_key: String,
        favorited: bool,
    },
    PlayCountSync {
        source: String,
        track_key: String,
        count: u64,
        last_played_at: Option<i64>,
    },
}

#[derive(Default)]
struct SyncRuntime {
    connected: bool,
    syncing: bool,
    last_error: Option<String>,
    /// Last observed local favorites per source key so we only enqueue real diffs.
    known_favorites: HashMap<String, HashSet<String>>,
    /// Last observed local play counts per source key.
    known_plays: HashMap<String, HashMap<String, u64>>,
}

pub struct HubSyncService {
    hub: Arc<HubService>,
    db: db::Db,
    session: SessionHandle,
    sync_lock: AsyncMutex<()>,
    profile: std::sync::OnceLock<super::profile::ProfileSync>,
    profile_wake: tokio::sync::Notify,
    playlists: super::playlist_sync::PlaylistSync,
    handoff: super::handoff::Publisher,
    state: Mutex<SyncRuntime>,
}

impl HubSyncService {
    pub fn new(hub: Arc<HubService>, db: db::Db, session: SessionHandle) -> Arc<Self> {
        let playlists = super::playlist_sync::PlaylistSync::new(db.clone(), session.clone());
        Arc::new(Self {
            hub,
            db,
            session,
            sync_lock: AsyncMutex::new(()),
            profile: std::sync::OnceLock::new(),
            profile_wake: tokio::sync::Notify::new(),
            playlists,
            handoff: super::handoff::Publisher::default(),
            state: Mutex::new(SyncRuntime::default()),
        })
    }

    pub(crate) fn attach_profile(&self, profile: super::profile::ProfileSync) {
        if self.profile.set(profile).is_ok() {
            self.profile_wake.notify_one();
        }
    }

    fn with_state<T>(&self, edit: impl FnOnce(&mut SyncRuntime) -> T) -> T {
        match self.state.lock() {
            Ok(mut state) => edit(&mut state),
            Err(poisoned) => edit(&mut poisoned.into_inner()),
        }
    }

    pub async fn status(&self) -> Result<HubSyncStatus, ApiError> {
        let enabled = self.hub.is_sync_enabled();
        let pending_ops = self.db.hub_sync_pending_count().await.unwrap_or(0);
        let (last_server_seq, last_synced_at_unix) =
            if let Some(user_id) = self.hub.current_user_id() {
                let url = self.hub.hub_url().await;
                self.db
                    .hub_sync_cursor(&user_id, &url)
                    .await
                    .map(|c| (c.last_server_seq, c.last_synced_at))
                    .unwrap_or((0, 0))
            } else {
                (0, 0)
            };
        let (connected, syncing, last_error) =
            self.with_state(|s| (s.connected, s.syncing, s.last_error.clone()));
        Ok(HubSyncStatus {
            enabled,
            connected,
            syncing,
            pending_ops,
            last_server_seq,
            last_synced_at_unix,
            last_error,
        })
    }

    /// Capture local favorite & play-count diffs for the active source into
    /// `hub_sync_outbox`. The baseline takes each change only once it is
    /// queued, key by key, so what an inbound op wrote meanwhile stays and a
    /// change that failed to queue is found again next time.
    pub async fn capture_local_changes(&self) -> Result<usize, ApiError> {
        let Some(user_id) = self.hub.current_user_id() else {
            return Ok(0);
        };
        let hub_url = self.hub.hub_url().await;
        let (own_device_id, _, _, _) = self.hub.ensure_device_identity().await?;
        let active_source = self.session.sources().active.clone();
        let source_key = active_source.as_str().to_string();

        let current_favs: HashSet<String> = self
            .db
            .favorites(&source_key)
            .await
            .map_err(|e| ApiError::internal(format!("reading favorites: {e}")))?
            .into_iter()
            .collect();
        let current_plays: HashMap<String, u64> = self
            .db
            .local_play_counts(&active_source)
            .await
            .map_err(|e| ApiError::internal(format!("reading play counts: {e}")))?
            .into_iter()
            .map(|(k, count)| (k, count.max(0) as u64))
            .collect();

        let (fav_added, fav_removed, play_bumped) = self.with_state(|state| {
            let prev_favs = state
                .known_favorites
                .entry(source_key.clone())
                .or_insert_with(|| current_favs.clone());
            let added: Vec<String> = current_favs.difference(prev_favs).cloned().collect();
            let removed: Vec<String> = prev_favs.difference(&current_favs).cloned().collect();

            let prev_plays = state
                .known_plays
                .entry(source_key.clone())
                .or_insert_with(|| current_plays.clone());
            let mut bumped: Vec<(String, u64)> = Vec::new();
            for (k, &count) in &current_plays {
                let before = prev_plays.get(k).copied().unwrap_or(0);
                if count > before {
                    bumped.push((k.clone(), count));
                } else if count < before {
                    prev_plays.insert(k.clone(), count);
                }
            }

            (added, removed, bumped)
        });

        let now_ms = unix_now_ms();
        let now_secs = unix_now_secs();
        let mut enqueued = 0usize;

        for track_key in fav_added {
            let queued = track_key.clone();
            let entity = format!("{source_key}:{track_key}");
            let _ = self
                .db
                .hub_sync_try_apply_lww(NS_FAVORITES, &entity, now_ms, &own_device_id, false)
                .await;
            let payload = serde_json::to_string(&SyncOpPayload::FavoriteSet {
                source: source_key.clone(),
                track_key,
                favorited: true,
            })
            .map_err(|e| ApiError::internal(format!("encoding favorite op: {e}")))?;
            self.db
                .hub_sync_enqueue_op(&user_id, &hub_url, NS_FAVORITES, now_ms, &payload, now_secs)
                .await
                .map_err(|e| ApiError::internal(format!("queuing favorite op: {e}")))?;
            self.with_state(|state| {
                state
                    .known_favorites
                    .entry(source_key.clone())
                    .or_default()
                    .insert(queued);
            });
            enqueued += 1;
        }

        for track_key in fav_removed {
            let queued = track_key.clone();
            let entity = format!("{source_key}:{track_key}");
            let _ = self
                .db
                .hub_sync_try_apply_lww(NS_FAVORITES, &entity, now_ms, &own_device_id, true)
                .await;
            let payload = serde_json::to_string(&SyncOpPayload::FavoriteSet {
                source: source_key.clone(),
                track_key,
                favorited: false,
            })
            .map_err(|e| ApiError::internal(format!("encoding unfavorite op: {e}")))?;
            self.db
                .hub_sync_enqueue_op(&user_id, &hub_url, NS_FAVORITES, now_ms, &payload, now_secs)
                .await
                .map_err(|e| ApiError::internal(format!("queuing unfavorite op: {e}")))?;
            self.with_state(|state| {
                if let Some(known) = state.known_favorites.get_mut(&source_key) {
                    known.remove(&queued);
                }
            });
            enqueued += 1;
        }

        for (track_key, count) in play_bumped {
            let queued = track_key.clone();
            let entity = format!("{source_key}:{track_key}");
            let _ = self
                .db
                .hub_sync_try_apply_lww(NS_PLAY_COUNTS, &entity, now_ms, &own_device_id, false)
                .await;
            let payload = serde_json::to_string(&SyncOpPayload::PlayCountSync {
                source: source_key.clone(),
                track_key,
                count,
                last_played_at: Some(now_secs),
            })
            .map_err(|e| ApiError::internal(format!("encoding play op: {e}")))?;
            self.db
                .hub_sync_enqueue_op(
                    &user_id,
                    &hub_url,
                    NS_PLAY_COUNTS,
                    now_ms,
                    &payload,
                    now_secs,
                )
                .await
                .map_err(|e| ApiError::internal(format!("queuing play op: {e}")))?;
            self.with_state(|state| {
                let known = state.known_plays.entry(source_key.clone()).or_default();
                let held = known.entry(queued).or_default();
                *held = (*held).max(count);
            });
            enqueued += 1;
        }

        Ok(enqueued)
    }

    /// Run a full push + pull E2EE sync cycle immediately.
    pub async fn sync_now(&self) -> Result<HubSyncStatus, ApiError> {
        if !self.hub.is_signed_in() {
            return Err(ApiError::new(
                ErrorCode::SourceAuthExpired,
                "not signed in to Kopuzer hub",
            ));
        }
        let _guard = self.sync_lock.lock().await;
        self.with_state(|s| {
            s.syncing = true;
            s.last_error = None;
        });
        self.session.invalidate(Table::Hub);

        let result = self.run_sync_cycle().await;
        self.with_state(|s| {
            s.syncing = false;
            if let Err(err) = &result {
                s.last_error = Some(err.message.clone());
            }
        });
        self.session.invalidate(Table::Hub);
        result?;
        self.status().await
    }

    pub async fn queue_handoffs(&self) -> Result<Vec<api::HubQueueHandoff>, ApiError> {
        super::handoff::list(&self.hub).await
    }

    pub async fn resume_handoff(&self, device_id: &str, play: bool) -> Result<(), ApiError> {
        super::handoff::resume(&self.hub, &self.session, &self.db, device_id, play).await
    }

    async fn publish_queue(&self) {
        let hlc_ms = self.playlists.next_hlc();
        if let Err(error) = self.handoff.publish(&self.hub, &self.session, hlc_ms).await {
            tracing::debug!(%error, "could not publish the queue handoff");
        }
    }

    /// Queues local playlist and folder edits; returns how many ops.
    async fn capture_playlists(&self) -> Result<usize, ApiError> {
        let Some(user_id) = self.hub.current_user_id() else {
            return Ok(0);
        };
        let hub_url = self.hub.hub_url().await;
        let (device_id, _, _, _) = self.hub.ensure_device_identity().await?;
        self.playlists
            .capture(&super::playlist_sync::Ctx {
                user_id: &user_id,
                hub_url: &hub_url,
                device_id: &device_id,
            })
            .await
    }

    async fn run_sync_cycle(&self) -> Result<(), ApiError> {
        self.capture_local_changes().await?;
        self.capture_playlists().await?;
        self.push_pending().await?;
        self.pull_all().await?;
        if let Some(profile) = self.profile.get()
            && self.hub.is_sync_enabled()
            && config::is_public_hub(&self.hub.hub_url().await)
        {
            profile.sync(&self.hub).await?;
        }
        Ok(())
    }

    async fn push_pending(&self) -> Result<(), ApiError> {
        let (user_id, key) = self.hub.e2ee_key(SYNC_DOMAIN)?;
        let (device_id, _, _, _) = self.hub.ensure_device_identity().await?;

        loop {
            let pending = self
                .db
                .hub_sync_pending_ops(PUSH_BATCH_LIMIT)
                .await
                .map_err(|e| ApiError::internal(format!("reading sync outbox: {e}")))?;
            if pending.is_empty() {
                return Ok(());
            }

            let max_client_seq = pending.last().map(|op| op.client_seq).unwrap_or_default();
            let mut incoming = Vec::with_capacity(pending.len());
            for op in pending {
                let aad = if super::playlist_sync::is_contract_namespace(&op.namespace) {
                    super::playlist_crdt::aad(&op.namespace)
                } else {
                    op_aad(&user_id, &op.namespace, &device_id, op.client_seq)
                };
                let (ciphertext, nonce) =
                    crypto::encrypt_bytes(&key, &aad, op.payload_json.as_bytes())?;
                incoming.push(IncomingOp {
                    client_seq: op.client_seq,
                    hlc_ms: op.hlc_ms,
                    namespace: op.namespace,
                    ciphertext,
                    nonce,
                    key_version: KEY_VERSION,
                });
            }

            self.hub
                .authed_channel_rpc(|channel, token| {
                    let device_id = device_id.clone();
                    let ops = incoming.clone();
                    async move {
                        let mut client = SyncServiceClient::new(channel);
                        let req = authed_request(PushOpsRequest { device_id, ops }, &token)?;
                        client.push_ops(req).await.map(|r| r.into_inner())
                    }
                })
                .await?;

            self.db
                .hub_sync_ack_outbox(max_client_seq)
                .await
                .map_err(|e| ApiError::internal(format!("acking sync outbox: {e}")))?;
        }
    }

    async fn pull_all(&self) -> Result<(), ApiError> {
        let (user_id, key) = self.hub.e2ee_key(SYNC_DOMAIN)?;
        let hub_url = self.hub.hub_url().await;
        let (own_device_id, _, _, _) = self.hub.ensure_device_identity().await?;
        let mut since = self
            .db
            .hub_sync_cursor(&user_id, &hub_url)
            .await
            .map(|c| c.last_server_seq)
            .unwrap_or(0);

        loop {
            let resp = self
                .hub
                .authed_channel_rpc(|channel, token| async move {
                    let mut client = SyncServiceClient::new(channel);
                    let req = authed_request(
                        PullOpsRequest {
                            since_server_seq: since,
                            limit: PULL_BATCH_LIMIT,
                            namespace: String::new(),
                        },
                        &token,
                    )?;
                    client.pull_ops(req).await.map(|r| r.into_inner())
                })
                .await?;

            let mut max_seq = since;
            let mut playlist_ops = Vec::new();
            for op in &resp.ops {
                max_seq = max_seq.max(op.server_seq);
                if op.device_id == own_device_id {
                    continue;
                }
                if super::playlist_sync::is_contract_namespace(&op.namespace) {
                    playlist_ops.push(op);
                } else {
                    self.apply_encrypted_op(&user_id, &key, op).await?;
                }
            }
            self.playlists
                .apply_remote(&user_id, &key, &playlist_ops)
                .await?;
            if !resp.has_more {
                max_seq = max_seq.max(resp.latest_server_seq);
            }

            self.db
                .hub_sync_advance_cursor(&user_id, &hub_url, max_seq, unix_now_secs())
                .await
                .map_err(|e| ApiError::internal(format!("updating sync cursor: {e}")))?;
            if !resp.has_more || max_seq == since {
                return Ok(());
            }
            since = max_seq;
        }
    }

    /// Whether `op` beats what is recorded for `entity`. Its stamp is
    /// recorded only once its change is applied, so an op whose change fails
    /// is applied again by the next pull instead of being taken for a duplicate.
    async fn lww_wins(
        &self,
        namespace: &str,
        entity: &str,
        op: &EncryptedOp,
    ) -> Result<bool, ApiError> {
        self.db
            .hub_sync_lww_wins(namespace, entity, op.hlc_ms, &op.device_id)
            .await
            .map_err(|e| ApiError::internal(format!("lww check: {e}")))
    }

    async fn record_lww(
        &self,
        namespace: &str,
        entity: &str,
        op: &EncryptedOp,
        tombstone: bool,
    ) -> Result<(), ApiError> {
        self.db
            .hub_sync_try_apply_lww(namespace, entity, op.hlc_ms, &op.device_id, tombstone)
            .await
            .map(|_| ())
            .map_err(|e| ApiError::internal(format!("recording lww stamp: {e}")))
    }

    async fn apply_encrypted_op(
        &self,
        user_id: &str,
        key: &[u8; 32],
        op: &EncryptedOp,
    ) -> Result<(), ApiError> {
        let aad = op_aad(user_id, &op.namespace, &op.device_id, op.client_seq);
        let payload: SyncOpPayload =
            match crypto::decrypt_json(key, &aad, &op.ciphertext, &op.nonce) {
                Ok(payload) => payload,
                Err(error) => {
                    tracing::debug!(%error, seq = op.server_seq, "skipping undecryptable sync op");
                    return Ok(());
                }
            };
        match payload {
            SyncOpPayload::FavoriteSet {
                source,
                track_key,
                favorited,
            } => {
                let entity = format!("{source}:{track_key}");
                if !self.lww_wins(NS_FAVORITES, &entity, op).await? {
                    return Ok(());
                }
                // Update our local diff baseline first so the applied favorite is not re-enqueued.
                self.with_state(|state| {
                    let entry = state.known_favorites.entry(source.clone()).or_default();
                    if favorited {
                        entry.insert(track_key.clone());
                    } else {
                        entry.remove(&track_key);
                    }
                });
                self.db
                    .set_favorite(&source, &track_key, favorited)
                    .await
                    .map_err(|e| ApiError::internal(format!("applying synced favorite: {e}")))?;
                self.record_lww(NS_FAVORITES, &entity, op, !favorited)
                    .await?;
                self.session.invalidate(Table::Favorites);
            }
            SyncOpPayload::PlayCountSync {
                source,
                track_key,
                count,
                last_played_at,
            } => {
                let entity = format!("{source}:{track_key}");
                if !self.lww_wins(NS_PLAY_COUNTS, &entity, op).await? {
                    return Ok(());
                }
                self.with_state(|state| {
                    let entry = state.known_plays.entry(source.clone()).or_default();
                    let cur = entry.entry(track_key.clone()).or_insert(0);
                    *cur = (*cur).max(count);
                });
                let parsed = Source::from_column(&source);
                self.db
                    .merge_remote_play_history(
                        &parsed,
                        &[db::PlayRecord {
                            track_key,
                            count,
                            last_played_at,
                        }],
                    )
                    .await
                    .map_err(|e| ApiError::internal(format!("applying synced plays: {e}")))?;
                self.record_lww(NS_PLAY_COUNTS, &entity, op, false).await?;
                self.session.invalidate(Table::Recents);
            }
        }
        Ok(())
    }

    /// Spawn the background E2EE sync daemon task: watches live ops via
    /// `WatchOps`, captures local favorite/play mutations, and periodically
    /// flushes the outbox whenever signed in with `hub_sync_enabled`.
    pub fn spawn(self: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        let service = self.clone();
        let mut settings = self.session.settings_watch();
        let mut events = self.session.subscribe();
        let offline = self.session.offline().clone();
        tokio::spawn(async move {
            let mut backoff = Duration::from_secs(2);
            loop {
                let active = service.hub.is_sync_enabled() && !offline.offline_mode();
                if !active {
                    service.with_state(|s| s.connected = false);
                    backoff = Duration::from_secs(2);
                    if wait_for_sync_wake(&mut settings, &mut events)
                        .await
                        .is_err()
                    {
                        return;
                    }
                    continue;
                }

                let _ = service.sync_now().await;

                match service.watch_loop(&mut settings, &mut events).await {
                    WatchExit::Shutdown => return,
                    WatchExit::ConfigChanged => {
                        service.with_state(|s| s.connected = false);
                        backoff = Duration::from_secs(2);
                    }
                    WatchExit::Failed(error) => {
                        tracing::debug!(%error, "Kopuzer WatchOps stream disconnected");
                        service.with_state(|s| {
                            s.connected = false;
                            s.last_error = Some(error.message);
                        });
                        service.session.invalidate(Table::Hub);
                        tokio::select! {
                            _ = tokio::time::sleep(backoff) => {
                                backoff = (backoff * 2).min(Duration::from_secs(30));
                            }
                            wake = wait_for_sync_wake(&mut settings, &mut events) => {
                                if wake.is_err() {
                                    return;
                                }
                                backoff = Duration::from_secs(2);
                            }
                        }
                    }
                }
            }
        })
    }

    async fn watch_loop(
        &self,
        settings: &mut tokio::sync::watch::Receiver<config::Settings>,
        events: &mut broadcast::Receiver<ApiEvent>,
    ) -> WatchExit {
        let (user_id, key) = match self.hub.e2ee_key(SYNC_DOMAIN) {
            Ok(pair) => pair,
            Err(error) => return WatchExit::Failed(error),
        };
        let (own_device_id, _, _, _) = match self.hub.ensure_device_identity().await {
            Ok(id) => id,
            Err(error) => return WatchExit::Failed(error),
        };
        let hub_url = self.hub.hub_url().await;
        let since = self
            .db
            .hub_sync_cursor(&user_id, &hub_url)
            .await
            .map(|c| c.last_server_seq)
            .unwrap_or(0);
        let token = match self.hub.access_token().await {
            Ok(token) => token,
            Err(error) => return WatchExit::Failed(error),
        };
        let (_, channel) = match self.hub.stream_channel().await {
            Ok(ch) => ch,
            Err(error) => return WatchExit::Failed(error),
        };
        let mut client = SyncServiceClient::new(channel);
        let request = match authed_request(
            WatchOpsRequest {
                device_id: own_device_id.clone(),
                since_server_seq: since,
            },
            &token,
        ) {
            Ok(req) => req,
            Err(status) => return WatchExit::Failed(map_hub_status(status)),
        };

        let stream = client
            .watch_ops(request)
            .map_ok(|response| {
                self.with_state(|s| {
                    s.connected = true;
                    s.last_error = None;
                });
                self.session.invalidate(Table::Hub);
                response.into_inner()
            })
            .try_flatten_stream();
        tokio::pin!(stream);

        let mut periodic = tokio::time::interval(PERIODIC_SYNC_INTERVAL);
        periodic.tick().await;
        let mut profile_dirty = false;
        let delay = tokio::time::sleep(Duration::ZERO);
        tokio::pin!(delay);
        // Queue handoff writes are throttled, not pushed back, so a queue that
        // keeps changing still reaches the hub every few seconds.
        let mut handoff_dirty = false;
        let handoff_delay = tokio::time::sleep(Duration::ZERO);
        tokio::pin!(handoff_delay);

        loop {
            tokio::select! {
                incoming = stream.next() => match incoming {
                    Some(Ok(op)) => {
                        let applied = if op.device_id == own_device_id {
                            Ok(())
                        } else if super::playlist_sync::is_contract_namespace(&op.namespace) {
                            self.playlists.apply_remote(&user_id, &key, &[&op]).await
                        } else {
                            self.apply_encrypted_op(&user_id, &key, &op).await
                        };
                        if let Err(error) = applied {
                            return WatchExit::Failed(error);
                        }
                        let _ = self
                            .db
                            .hub_sync_advance_cursor(&user_id, &hub_url, op.server_seq, unix_now_secs())
                            .await;
                        self.session.invalidate(Table::Hub);
                    }
                    Some(Err(status)) if status.code() == Code::Unauthenticated => {
                        let _ = self.hub.refresh_access_token(&token).await;
                        return WatchExit::Failed(ApiError::new(
                            ErrorCode::SourceAuthExpired,
                            "hub access token refreshed; reconnecting WatchOps",
                        ));
                    }
                    Some(Err(status)) => return WatchExit::Failed(map_hub_status(status)),
                    None => return WatchExit::ConfigChanged,
                },
                event = events.recv() => match event {
                    Ok(ApiEvent::LibraryInvalidated {
                        table: Table::Favorites | Table::Recents,
                    }) => {
                        if let Ok(enqueued) = self.capture_local_changes().await
                            && enqueued > 0
                        {
                            let _ = self.push_pending().await;
                            self.session.invalidate(Table::Hub);
                        }
                    }
                    Ok(ApiEvent::LibraryInvalidated {
                        table: Table::Playlists | Table::Folders,
                    }) => {
                        if let Ok(enqueued) = self.capture_playlists().await
                            && enqueued > 0
                        {
                            let _ = self.push_pending().await;
                            self.session.invalidate(Table::Hub);
                        }
                    }
                    Ok(ApiEvent::FrontendPrefsChanged { .. } | ApiEvent::ConfigChanged { .. }
                        | ApiEvent::LibraryInvalidated { table: Table::Servers | Table::Plugins })
                        if self.profile.get().is_some() && config::is_public_hub(&hub_url) => {
                        profile_dirty = true;
                        delay.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(2));
                    }
                    Ok(ApiEvent::QueueChanged { .. } | ApiEvent::PlayerState(_)) => {
                        if !handoff_dirty {
                            handoff_dirty = true;
                            handoff_delay
                                .as_mut()
                                .reset(tokio::time::Instant::now() + HANDOFF_THROTTLE);
                        }
                    }
                    Ok(ApiEvent::LibraryInvalidated { table: Table::Hub }) => {
                        if !self.hub.is_sync_enabled()
                            || self.hub.e2ee_key(SYNC_DOMAIN).ok().map(|(_, k)| k) != Some(key)
                        {
                            return WatchExit::ConfigChanged;
                        }
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => return WatchExit::Shutdown,
                },
                changed = settings.changed() => {
                    if changed.is_err() {
                        return WatchExit::Shutdown;
                    }
                    if !self.hub.is_sync_enabled() || self.hub.hub_url().await != hub_url {
                        return WatchExit::ConfigChanged;
                    }
                }
                _ = self.profile_wake.notified() => {
                    let _ = self.sync_now().await;
                }
                _ = &mut delay, if profile_dirty => {
                    profile_dirty = false;
                    let _ = self.sync_now().await;
                }
                _ = &mut handoff_delay, if handoff_dirty => {
                    handoff_dirty = false;
                    self.publish_queue().await;
                }
                _ = periodic.tick() => {
                    let _ = self.sync_now().await;
                }
            }
        }
    }
}

enum WatchExit {
    Shutdown,
    ConfigChanged,
    Failed(ApiError),
}

async fn wait_for_sync_wake(
    settings: &mut tokio::sync::watch::Receiver<config::Settings>,
    events: &mut broadcast::Receiver<ApiEvent>,
) -> Result<(), ()> {
    loop {
        tokio::select! {
            changed = settings.changed() => return changed.map_err(|_| ()),
            event = events.recv() => match event {
                Ok(ApiEvent::LibraryInvalidated { table: Table::Hub }) | Ok(ApiEvent::Resync) => return Ok(()),
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return Err(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::pin::Pin;

    use hub_proto::tonic::transport::Server;
    use hub_proto::tonic::{Request, Response, Status};
    use hub_proto::v1::sync_service_server::{SyncService, SyncServiceServer};
    use hub_proto::v1::{
        GetSnapshotRequest, PullOpsResponse, PushOpsResponse, PutSnapshotRequest, SnapshotMeta,
        SnapshotResponse,
    };
    use tokio::net::TcpListener;
    use tokio_stream::Stream;
    use tokio_stream::wrappers::TcpListenerStream;

    #[derive(Default)]
    struct MockSyncStore {
        snapshot: SnapshotResponse,
        ops: Vec<EncryptedOp>,
    }

    #[derive(Clone, Default)]
    struct MockSyncServer {
        store: Arc<AsyncMutex<MockSyncStore>>,
        watch_started: Arc<tokio::sync::Notify>,
    }

    #[hub_proto::tonic::async_trait]
    impl SyncService for MockSyncServer {
        type WatchOpsStream = Pin<Box<dyn Stream<Item = Result<EncryptedOp, Status>> + Send>>;

        async fn push_ops(
            &self,
            request: Request<PushOpsRequest>,
        ) -> Result<Response<PushOpsResponse>, Status> {
            let req = request.into_inner();
            let mut guard = self.store.lock().await;
            let mut accepted = 0u32;
            let mut dedup = 0u32;
            for op in req.ops {
                if guard
                    .ops
                    .iter()
                    .any(|e| e.device_id == req.device_id && e.client_seq == op.client_seq)
                {
                    dedup += 1;
                    continue;
                }
                let seq = (guard.ops.len() as u64) + 1;
                guard.ops.push(EncryptedOp {
                    server_seq: seq,
                    device_id: req.device_id.clone(),
                    client_seq: op.client_seq,
                    hlc_ms: op.hlc_ms,
                    namespace: op.namespace,
                    ciphertext: op.ciphertext,
                    nonce: op.nonce,
                    key_version: op.key_version,
                    received_at_unix_ms: unix_now_ms(),
                });
                accepted += 1;
            }
            let highest = guard.ops.last().map(|o| o.server_seq).unwrap_or(0);
            Ok(Response::new(PushOpsResponse {
                highest_server_seq: highest,
                accepted_count: accepted,
                deduplicated_count: dedup,
            }))
        }

        async fn pull_ops(
            &self,
            request: Request<PullOpsRequest>,
        ) -> Result<Response<PullOpsResponse>, Status> {
            let req = request.into_inner();
            let guard = self.store.lock().await;
            let ops: Vec<EncryptedOp> = guard
                .ops
                .iter()
                .filter(|o| o.server_seq > req.since_server_seq)
                .cloned()
                .collect();
            let latest = guard.ops.last().map(|o| o.server_seq).unwrap_or(0);
            Ok(Response::new(PullOpsResponse {
                ops,
                latest_server_seq: latest,
                has_more: false,
            }))
        }

        async fn watch_ops(
            &self,
            _request: Request<WatchOpsRequest>,
        ) -> Result<Response<Self::WatchOpsStream>, Status> {
            self.watch_started.notify_one();
            std::future::pending().await
        }

        async fn put_snapshot(
            &self,
            request: Request<PutSnapshotRequest>,
        ) -> Result<Response<SnapshotMeta>, Status> {
            let req = request.into_inner();
            let meta = SnapshotMeta {
                kind: req.kind,
                device_id: req.device_id,
                key_version: req.key_version,
                ..Default::default()
            };
            self.store.lock().await.snapshot = SnapshotResponse {
                found: true,
                meta: Some(meta.clone()),
                ciphertext: req.ciphertext,
                nonce: req.nonce,
            };
            Ok(Response::new(meta))
        }

        async fn get_snapshot(
            &self,
            _request: Request<GetSnapshotRequest>,
        ) -> Result<Response<SnapshotResponse>, Status> {
            Ok(Response::new(self.store.lock().await.snapshot.clone()))
        }
    }

    async fn build_device(
        url: &str,
        device_id: &str,
    ) -> (tempfile::TempDir, db::Db, Arc<HubSyncService>) {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("sync.db")).await.expect("db");
        let creds = crate::credentials::CredentialStore::load(&database)
            .await
            .expect("creds");
        creds
            .update(|c| {
                c.hub.access_token = "test-token".into();
                c.hub.access_expires_at_unix = utils::unix_now() + 3600;
                c.hub.user_id = "user-99".into();
                c.hub.account_key = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE".into();
                c.hub.account_key_user_id = "user-99".into();
                c.hub.device_id = device_id.into();
                c.hub.device_public_key = "cHVibGlj".into();
                c.hub.device_secret_key = "c2VjcmV0".into();
                c.hub.url = url.into();
            })
            .await
            .expect("save creds");

        let mut settings = config::Settings::default();
        settings.hub.hub_url = url.into();
        settings.hub.hub_sync_enabled = true;
        std::fs::write(
            dir.path().join("settings.toml"),
            format!("hub_url = {url:?}\n"),
        )
        .unwrap();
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
        let session = SessionHandle::spawn_with_player(
            library,
            player,
            crate::PlaybackServices {
                settings,
                ..Default::default()
            },
        );
        config_service.attach_session(session.clone());
        let hub = HubService::new(config_service, creds, session.clone());
        let sync = HubSyncService::new(hub, database.clone(), session);
        (dir, database, sync)
    }

    async fn attach_test_profile(sync: &HubSyncService, seed: bool) -> Arc<crate::SourceService> {
        let sources = crate::SourceService::new(
            sync.db.clone(),
            sync.session.clone(),
            sync.hub.config.clone(),
            sync.session.sources(),
        );
        let prefs = crate::PrefsService::new(sync.db.clone(), sync.session.clone());
        if seed {
            sync.hub
                .config
                .edit(vec![
                    config::SettingsEdit::Ui(config::UiEdit::Theme("ocean".into())),
                    config::SettingsEdit::Ui(config::UiEdit::CustomThemes(
                        config::CustomThemeOp::Put {
                            name: "ocean".into(),
                            theme: config::CustomTheme {
                                name: "Ocean".into(),
                                ..Default::default()
                            },
                        },
                    )),
                    config::SettingsEdit::Ui(config::UiEdit::CustomFontPath("/local/font".into())),
                    config::SettingsEdit::Hub(config::HubEdit::HubPublicRemoteControlEnabled(true)),
                ])
                .await
                .unwrap();
            sources
                .mutate(|s| {
                    let mut yt = config::SavedServer::new(
                        "Music".into(),
                        String::new(),
                        config::MusicService::YtMusic,
                    );
                    yt.yt_profile = Some("local-profile".into());
                    yt.account = Some("private-account".into());
                    s.servers.push(yt);
                    s.servers.push(config::SavedServer::new(
                        "Spotify".into(),
                        "client123".into(),
                        config::MusicService::Spotify,
                    ));
                })
                .await
                .unwrap();
            prefs
                .set(
                    "gpui",
                    vec![
                        api::PrefEntry {
                            key: "accent".into(),
                            value: Some("\"blue\"".into()),
                        },
                        api::PrefEntry {
                            key: "window".into(),
                            value: Some("{}".into()),
                        },
                    ],
                )
                .await
                .unwrap();
        }
        sync.attach_profile(crate::hub::profile::ProfileSync::new(
            prefs,
            sources.clone(),
            Arc::new(crate::PluginService::default()),
        ));
        sources
    }

    async fn check_profile(sync: &HubSyncService, sources: &crate::SourceService) {
        let restored = sync.hub.config.snapshot().await;
        assert_eq!(restored.ui.theme, "ocean");
        assert_eq!(restored.ui.custom_themes["ocean"].name, "Ocean");
        assert!(restored.ui.custom_font_path.is_empty());
        assert!(!restored.hub.hub_public_remote_control_enabled);
        let providers = sources.snapshot().await;
        assert_eq!(providers.servers.len(), 2);
        assert_eq!(providers.servers[0].service, config::MusicService::YtMusic);
        assert!(
            providers.servers[0].yt_profile.is_none() && providers.servers[0].account.is_none()
        );
        assert_eq!(providers.servers[1].url, "client123");
        assert_eq!(
            sync.db.frontend_prefs("gpui").await.unwrap(),
            vec![("accent".into(), "\"blue\"".into())]
        );
        assert!(sync.db.frontend_prefs("legacy").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn another_gpui_device_restores_only_portable_settings() {
        let server = MockSyncServer::default();
        let url = serve_sync(server.clone()).await;
        let (_dir_a, _a, first) = build_device(&url, "device-a").await;
        let (_dir_b, _b, second) = build_device(&url, "device-b").await;
        attach_test_profile(&first, true).await;
        let sources = attach_test_profile(&second, false).await;
        first.profile.get().unwrap().sync(&first.hub).await.unwrap();
        let encrypted = server.store.lock().await.snapshot.clone();
        assert!(encrypted.found);
        assert!(
            !encrypted
                .ciphertext
                .windows(5)
                .any(|chunk| chunk == b"ocean")
        );
        let target = second.profile.get().unwrap();
        target.sync(&second.hub).await.unwrap();
        target.sync(&second.hub).await.unwrap();
        check_profile(&second, &sources).await;
        assert_eq!(server.store.lock().await.snapshot.nonce, encrypted.nonce);
    }

    #[tokio::test]
    async fn a_plugin_that_fails_to_restore_stays_in_the_shared_profile() {
        let server = MockSyncServer::default();
        let url = serve_sync(server.clone()).await;
        let (_dir, _db, phone) = build_device(&url, "phone").await;
        let (user, key) = phone.hub.e2ee_key("gpui-profile-v1").unwrap();
        let aad = format!("gpui-profile-v1:{user}");
        let shared = serde_json::json!({
            "settings": {}, "themes": {}, "layout": {}, "providers": [],
            "plugins": { "missing.plugin": ["example.org"] },
        });
        let (ciphertext, nonce) = crypto::encrypt_json(&key, aad.as_bytes(), &shared).unwrap();
        server.store.lock().await.snapshot = SnapshotResponse {
            found: true,
            meta: Some(SnapshotMeta {
                kind: "gpui-profile-v1".into(),
                device_id: "desktop".into(),
                key_version: 1,
                ..Default::default()
            }),
            ciphertext,
            nonce,
        };
        let sources = crate::SourceService::new(
            phone.db.clone(),
            phone.session.clone(),
            phone.hub.config.clone(),
            phone.session.sources(),
        );
        let prefs = crate::PrefsService::new(phone.db.clone(), phone.session.clone());
        // An index that does not exist, so the install fails without the network.
        let plugins = crate::PluginService::new("file:///nonexistent/kopuz-index.json".into());
        phone.attach_profile(crate::hub::profile::ProfileSync::new(
            prefs,
            sources,
            Arc::new(plugins),
        ));
        let profile = phone.profile.get().unwrap();
        profile.sync(&phone.hub).await.unwrap();

        phone
            .hub
            .config
            .edit(vec![config::SettingsEdit::Ui(config::UiEdit::Theme(
                "ocean".into(),
            ))])
            .await
            .unwrap();
        profile.sync(&phone.hub).await.unwrap();

        let uploaded = server.store.lock().await.snapshot.clone();
        assert_eq!(uploaded.meta.unwrap().device_id, "phone");
        let value: serde_json::Value =
            crypto::decrypt_json(&key, aad.as_bytes(), &uploaded.ciphertext, &uploaded.nonce)
                .unwrap();
        assert_eq!(value["plugins"]["missing.plugin"][0], "example.org");
    }

    async fn serve_sync(server: MockSyncServer) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let incoming = TcpListenerStream::new(listener);
        tokio::spawn(async move {
            let _ = Server::builder()
                .add_service(SyncServiceServer::new(server))
                .serve_with_incoming(incoming)
                .await;
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn pending_watch_does_not_block_local_favorites() {
        let server = MockSyncServer::default();
        let url = serve_sync(server.clone()).await;
        let (_dir, db, sync) = build_device(&url, "device-a").await;
        let worker = sync.spawn();
        tokio::time::timeout(Duration::from_secs(5), async {
            server.watch_started.notified().await;
            db.set_favorite(Source::default().as_str(), "first-song", true)
                .await
                .unwrap();
            sync.session.invalidate(Table::Favorites);
            while server.store.lock().await.ops.is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("a favorite must sync before the first watch response");
        worker.abort();
        assert_eq!(server.store.lock().await.ops[0].namespace, NS_FAVORITES);
    }

    #[tokio::test]
    async fn e2ee_sync_pushes_ciphertext_and_converges_on_peer_device() {
        let server = MockSyncServer::default();
        let store = server.store.clone();
        let url = serve_sync(server).await;

        let (_dir_a, db_a, sync_a) = build_device(&url, "device-a").await;
        let (_dir_b, db_b, sync_b) = build_device(&url, "device-b").await;

        // Establish initial empty baseline on Device A, then add a favorite.
        sync_a.capture_local_changes().await.expect("baseline a");
        let local = Source::default();
        db_a.set_favorite(local.as_str(), "secret-track-key", true)
            .await
            .expect("fav on a");

        let status_a = sync_a.sync_now().await.expect("sync a");
        assert_eq!(status_a.pending_ops, 0);
        assert_eq!(status_a.last_server_seq, 1);

        // Verify the server received ciphertext that never leaks the plaintext track key.
        {
            let guard = store.lock().await;
            assert_eq!(guard.ops.len(), 1);
            assert!(
                !guard.ops[0]
                    .ciphertext
                    .windows("secret-track-key".len())
                    .any(|w| w == b"secret-track-key"),
                "ciphertext must not contain plaintext track key"
            );
        }

        // Device B pulls, decrypts, and applies the favorite locally.
        let status_b = sync_b.sync_now().await.expect("sync b");
        assert_eq!(status_b.last_server_seq, 1);
        assert!(
            db_b.is_favorite(local.as_str(), "secret-track-key")
                .await
                .expect("check fav on b")
        );
    }

    /// Runs against a real hub: `KOPUZ_TEST_HUB_URL=http://localhost:50051
    /// cargo test -p kopuz-daemon --lib live_hub -- --ignored`. Registers a
    /// throwaway account.
    #[tokio::test]
    #[ignore = "needs a running Kopuzer hub"]
    async fn live_hub_conditional_snapshots_and_playlist_ops() {
        let Ok(url) = std::env::var("KOPUZ_TEST_HUB_URL") else {
            return;
        };
        let (_dir, _db, sync) = build_device(&url, "live-test-device").await;
        let email = format!(
            "kopuz-live-{}@example.invalid",
            uuid::Uuid::new_v4().simple()
        );
        sync.hub
            .register(
                email,
                "correct horse battery staple".into(),
                "Live test".into(),
            )
            .await
            .expect("register on the hub");
        sync.hub.create_account_key().await.expect("account key");
        let (device_id, _, _, _) = sync.hub.ensure_device_identity().await.unwrap();

        let put = |expected: Option<u64>| PutSnapshotRequestLive {
            device_id: device_id.clone(),
            expected,
        };
        let first = super::super::snapshot::put(&sync.hub, put(None).into())
            .await
            .expect("unconditional put")
            .expect("written");
        let stamp = u64::try_from(first.updated_at_unix_ms).unwrap();
        assert!(
            super::super::snapshot::put(&sync.hub, put(Some(stamp)).into())
                .await
                .expect("guarded put")
                .is_some(),
            "a write against the current stamp succeeds"
        );
        assert!(
            super::super::snapshot::put(&sync.hub, put(Some(stamp)).into())
                .await
                .expect("stale put")
                .is_none(),
            "a write against a stale stamp is refused"
        );

        let source = config::Source::default();
        let playlist = uuid::Uuid::new_v4().to_string();
        sync.db
            .upsert_playlist_meta(&source, &playlist, "Live", None, None)
            .await
            .unwrap();
        sync.db
            .set_playlist_tracks(
                &source,
                &playlist,
                &[reader::PlaylistEntry::of("/m/x.flac")],
            )
            .await
            .unwrap();
        assert!(sync.capture_playlists().await.unwrap() > 0);
        sync.push_pending().await.expect("push playlist ops");

        let (user_id, key) = sync.hub.e2ee_key(SYNC_DOMAIN).unwrap();
        let pulled = sync
            .hub
            .authed_channel_rpc(|channel, token| async move {
                let req = authed_request(
                    PullOpsRequest {
                        since_server_seq: 0,
                        limit: 100,
                        namespace: String::new(),
                    },
                    &token,
                )?;
                SyncServiceClient::new(channel)
                    .pull_ops(req)
                    .await
                    .map(|r| r.into_inner().ops)
            })
            .await
            .expect("pull");
        let dir = tempfile::tempdir().unwrap();
        let other = db::init(&dir.path().join("other.db")).await.unwrap();
        let receiver =
            super::super::playlist_sync::PlaylistSync::new(other.clone(), sync.session.clone());
        let refs: Vec<&EncryptedOp> = pulled
            .iter()
            .filter(|op| super::super::playlist_sync::is_contract_namespace(&op.namespace))
            .collect();
        assert!(!refs.is_empty(), "the hub kept the playlist ops");
        receiver.apply_remote(&user_id, &key, &refs).await.unwrap();
        let store = other.load_playlists(&source).await.unwrap();
        assert_eq!(store.playlists[0].name, "Live");
        assert_eq!(store.playlists[0].tracks, ["/m/x.flac"]);
    }

    struct PutSnapshotRequestLive {
        device_id: String,
        expected: Option<u64>,
    }

    impl From<PutSnapshotRequestLive> for PutSnapshotRequest {
        fn from(live: PutSnapshotRequestLive) -> Self {
            PutSnapshotRequest {
                device_id: live.device_id,
                kind: "kopuz-live-test-v1".into(),
                through_server_seq: 0,
                ciphertext: vec![1, 2, 3],
                nonce: vec![0; 12],
                key_version: 1,
                expected_updated_at_unix_ms: live.expected,
            }
        }
    }
}
