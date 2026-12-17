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
use std::time::Duration;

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

const SYNC_DOMAIN: &str = "sync-ops-v1";
const KEY_VERSION: u32 = 1;
const PUSH_BATCH_LIMIT: u32 = 200;
const PULL_BATCH_LIMIT: u32 = 250;
const PERIODIC_SYNC_INTERVAL: Duration = Duration::from_secs(60);

const NS_FAVORITES: &str = "favorites";
const NS_PLAY_COUNTS: &str = "play_counts";

use super::{unix_now_ms, unix_now_secs};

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
    state: Mutex<SyncRuntime>,
}

impl HubSyncService {
    pub fn new(hub: Arc<HubService>, db: db::Db, session: SessionHandle) -> Arc<Self> {
        Arc::new(Self {
            hub,
            db,
            session,
            sync_lock: AsyncMutex::new(()),
            profile: std::sync::OnceLock::new(),
            profile_wake: tokio::sync::Notify::new(),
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
            self.db
                .hub_sync_try_apply_lww(NS_FAVORITES, &entity, now_ms, &own_device_id, false)
                .await
                .map_err(|e| ApiError::internal(format!("recording favorite lww stamp: {e}")))?;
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
            self.db
                .hub_sync_try_apply_lww(NS_FAVORITES, &entity, now_ms, &own_device_id, true)
                .await
                .map_err(|e| ApiError::internal(format!("recording unfavorite lww stamp: {e}")))?;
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
            self.db
                .hub_sync_try_apply_lww(NS_PLAY_COUNTS, &entity, now_ms, &own_device_id, false)
                .await
                .map_err(|e| ApiError::internal(format!("recording play-count lww stamp: {e}")))?;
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

    async fn run_sync_cycle(&self) -> Result<(), ApiError> {
        self.capture_local_changes().await?;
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
                let aad = op_aad(&user_id, &op.namespace, &device_id, op.client_seq);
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
            for op in &resp.ops {
                max_seq = max_seq.max(op.server_seq);
                if op.device_id == own_device_id {
                    continue;
                }
                self.apply_encrypted_op(&user_id, &key, op).await?;
            }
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

        loop {
            tokio::select! {
                incoming = stream.next() => match incoming {
                    Some(Ok(op)) => {
                        if op.device_id != own_device_id
                            && let Err(error) = self.apply_encrypted_op(&user_id, &key, &op).await
                        {
                            return WatchExit::Failed(error);
                        }
                        if let Err(error) = self
                            .db
                            .hub_sync_advance_cursor(&user_id, &hub_url, op.server_seq, unix_now_secs())
                            .await
                        {
                            tracing::warn!(%error, seq = op.server_seq, "could not advance hub sync cursor");
                        }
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
                    Ok(ApiEvent::FrontendPrefsChanged { .. } | ApiEvent::ConfigChanged { .. }
                        | ApiEvent::LibraryInvalidated { table: Table::Servers | Table::Plugins })
                        if self.profile.get().is_some() && config::is_public_hub(&hub_url) => {
                        profile_dirty = true;
                        delay.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(2));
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
mod tests;
