//! Syncs the default folder library's playlists and the playlist folders
//! through the hub's `playlists` and `playlist_folders` op namespaces.
//!
//! The register state (`playlist_crdt`) is stored per hub user and doubles as
//! the baseline: whatever the library holds that the state does not is a
//! local edit and goes out as ops; whatever remote ops change is written back
//! into the library. Server playlists are not carried: their server already
//! syncs them.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use api::{ApiError, Table};
use hub_proto::v1::EncryptedOp;
use tokio::sync::Mutex as AsyncMutex;

use super::crypto;
use super::playlist_crdt::{
    self as crdt, FolderRecord, FolderState, LocalFolder, LocalPlaylist, MemberRecord, NS_FOLDERS,
    NS_PLAYLISTS, PlaylistRecord, Stamp, TrackDescriptor,
};
use crate::session::SessionHandle;

/// The descriptor `source` for tracks of the default folder library.
const LOCAL_SOURCE: &str = "local";

pub(crate) fn is_contract_namespace(namespace: &str) -> bool {
    matches!(namespace, NS_PLAYLISTS | NS_FOLDERS)
}

fn db_error(error: db::DbError) -> ApiError {
    ApiError::internal(format!("playlist sync storage: {error}"))
}

/// Where one hub user's register rows live, so another account signed in on
/// this install starts from its own state.
fn scope(namespace: &str, user_id: &str) -> String {
    format!("{namespace}@{user_id}")
}

/// The hub identity one capture or apply runs under.
pub(crate) struct Ctx<'a> {
    pub user_id: &'a str,
    pub hub_url: &'a str,
    pub device_id: &'a str,
}

pub(crate) struct PlaylistSync {
    db: db::Db,
    session: SessionHandle,
    lock: AsyncMutex<()>,
    /// Set while remote state has not reached the library yet; a capture then
    /// would read the stale library as local deletes.
    reconcile_pending: AtomicBool,
    /// Highest HLC seen locally or remotely, so a new op orders after it.
    hlc: AtomicI64,
}

struct State {
    playlists: BTreeMap<String, PlaylistRecord>,
    folders: FolderState,
}

impl PlaylistSync {
    pub(crate) fn new(db: db::Db, session: SessionHandle) -> Self {
        Self {
            db,
            session,
            lock: AsyncMutex::new(()),
            reconcile_pending: AtomicBool::new(true),
            hlc: AtomicI64::new(0),
        }
    }

    fn observe(&self, hlc_ms: i64) {
        self.hlc.fetch_max(hlc_ms, Ordering::SeqCst);
    }

    pub(crate) fn next_hlc(&self) -> i64 {
        let now = super::sync::unix_now_ms();
        let mut current = self.hlc.load(Ordering::SeqCst);
        loop {
            let next = now.max(current + 1);
            match self
                .hlc
                .compare_exchange(current, next, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => return next,
                Err(seen) => current = seen,
            }
        }
    }

    async fn load(&self, user_id: &str) -> Result<State, ApiError> {
        let mut playlists = BTreeMap::new();
        for (entity, json) in self
            .db
            .hub_sync_crdt_load(&scope(NS_PLAYLISTS, user_id))
            .await
            .map_err(db_error)?
        {
            match serde_json::from_str::<PlaylistRecord>(&json) {
                Ok(record) => {
                    playlists.insert(entity, record);
                }
                Err(error) => tracing::warn!(%error, "dropping unreadable playlist sync state"),
            }
        }
        let mut folders = FolderState::default();
        for (entity, json) in self
            .db
            .hub_sync_crdt_load(&scope(NS_FOLDERS, user_id))
            .await
            .map_err(db_error)?
        {
            if let Some(id) = entity.strip_prefix("folder:") {
                if let Ok(record) = serde_json::from_str::<FolderRecord>(&json) {
                    folders.folders.insert(id.to_owned(), record);
                }
            } else if let Some(id) = entity.strip_prefix("member:")
                && let Ok(record) = serde_json::from_str::<MemberRecord>(&json)
            {
                folders.members.insert(id.to_owned(), record);
            }
        }
        Ok(State { playlists, folders })
    }

    async fn store(
        &self,
        user_id: &str,
        state: &State,
        playlists: &BTreeSet<String>,
        folders: &BTreeSet<String>,
    ) -> Result<(), ApiError> {
        let rows: Vec<(String, String)> = playlists
            .iter()
            .filter_map(|id| Some((id.clone(), to_json(state.playlists.get(id)?)?)))
            .collect();
        if !rows.is_empty() {
            self.db
                .hub_sync_crdt_store(&scope(NS_PLAYLISTS, user_id), &rows)
                .await
                .map_err(db_error)?;
        }
        let rows: Vec<(String, String)> = folders
            .iter()
            .filter_map(|entity| {
                let json = if let Some(id) = entity.strip_prefix("folder:") {
                    to_json(state.folders.folders.get(id)?)?
                } else {
                    to_json(state.folders.members.get(entity.strip_prefix("member:")?)?)?
                };
                Some((entity.clone(), json))
            })
            .collect();
        if !rows.is_empty() {
            self.db
                .hub_sync_crdt_store(&scope(NS_FOLDERS, user_id), &rows)
                .await
                .map_err(db_error)?;
        }
        Ok(())
    }

    async fn local(&self) -> Result<(Vec<LocalPlaylist>, Vec<LocalFolder>), ApiError> {
        let source = config::Source::default();
        let store = self.db.load_playlists(&source).await.map_err(db_error)?;
        let keys: Vec<String> = store
            .playlists
            .iter()
            .flat_map(|p| p.tracks.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let known: HashMap<String, reader::Track> = self
            .db
            .tracks_by_keys(&source, &keys)
            .await
            .map_err(db_error)?
            .into_iter()
            .map(|t| (t.id.key().into_owned(), t))
            .collect();
        let describe = |key: &String| {
            let track = known.get(key);
            let text = |s: Option<&String>| s.filter(|s| !s.is_empty()).cloned();
            TrackDescriptor {
                source: LOCAL_SOURCE.into(),
                track_key: key.clone(),
                title: text(track.map(|t| &t.title)),
                artist: text(track.map(|t| &t.artist)),
                album: text(track.map(|t| &t.album)),
                duration_ms: track
                    .map(|t| t.duration.saturating_mul(1000))
                    .filter(|d| *d > 0),
            }
        };
        let playlists = store
            .playlists
            .iter()
            .map(|p| LocalPlaylist {
                id: p.id.clone(),
                name: p.name.clone(),
                tracks: p
                    .tracks
                    .iter()
                    .filter(|k| (1..=512).contains(&k.len()))
                    .map(describe)
                    .collect(),
            })
            .collect();
        let folders = store
            .folders
            .into_iter()
            .map(|f| LocalFolder {
                id: f.id,
                name: f.name,
                playlist_ids: f.playlist_ids,
            })
            .collect();
        Ok((playlists, folders))
    }

    /// Turns local playlist and folder edits into queued ops; returns how many.
    pub(crate) async fn capture(&self, ctx: &Ctx<'_>) -> Result<usize, ApiError> {
        let _guard = self.lock.lock().await;
        let mut state = self.load(ctx.user_id).await?;
        if self.reconcile_pending.load(Ordering::SeqCst) {
            self.reconcile(ctx.user_id, &mut state).await?;
        }
        let (local, folders) = self.local().await?;
        let now = super::sync::unix_now_ms();
        let mut touched_playlists = BTreeSet::new();
        let mut touched_folders = BTreeSet::new();
        let mut queued = 0;

        for op in crdt::diff_playlists(&local, &state.playlists, now) {
            let stamp = self.enqueue(ctx, NS_PLAYLISTS, &op).await?;
            let id = op.playlist_id().to_owned();
            state
                .playlists
                .entry(id.clone())
                .or_default()
                .apply(&op, &stamp);
            touched_playlists.insert(id);
            queued += 1;
        }
        let synced: BTreeSet<String> = local
            .iter()
            .filter(|p| {
                state
                    .playlists
                    .get(&p.id)
                    .is_some_and(|r| r.live_meta().is_some())
            })
            .map(|p| p.id.clone())
            .collect();
        for op in crdt::diff_folders(&folders, &synced, &state.folders) {
            let stamp = self.enqueue(ctx, NS_FOLDERS, &op).await?;
            state.folders.apply(&op, &stamp);
            touched_folders.insert(op.entity());
            queued += 1;
        }
        self.store(ctx.user_id, &state, &touched_playlists, &touched_folders)
            .await?;
        Ok(queued)
    }

    async fn enqueue<Op: serde::Serialize + Clone>(
        &self,
        ctx: &Ctx<'_>,
        namespace: &str,
        op: &Op,
    ) -> Result<Stamp, ApiError> {
        let hlc_ms = self.next_hlc();
        let payload = crdt::encode(op.clone(), hlc_ms, ctx.device_id)
            .map_err(|e| ApiError::internal(format!("encoding {namespace} op: {e}")))?;
        if payload.len() > crdt::MAX_OP_PLAINTEXT {
            return Err(ApiError::invalid_input(format!(
                "a {namespace} op exceeds the hub's 64 KiB limit"
            )));
        }
        let client_seq = self
            .db
            .hub_sync_enqueue_op(
                ctx.user_id,
                ctx.hub_url,
                namespace,
                hlc_ms,
                &payload,
                hlc_ms / 1000,
            )
            .await
            .map_err(db_error)?;
        Ok(Stamp {
            hlc_ms,
            device_id: ctx.device_id.to_owned(),
            client_seq,
        })
    }

    /// Applies a batch of remote ops from these namespaces, then writes what
    /// changed into the library. Ops that fail to decrypt or validate are
    /// skipped, as the contract asks: they stay in the log, unapplied.
    pub(crate) async fn apply_remote(
        &self,
        user_id: &str,
        key: &[u8; 32],
        ops: &[&EncryptedOp],
    ) -> Result<(), ApiError> {
        if ops.is_empty() {
            return Ok(());
        }
        let _guard = self.lock.lock().await;
        let mut state = self.load(user_id).await?;
        let mut touched_playlists = BTreeSet::new();
        let mut touched_folders = BTreeSet::new();
        for op in ops {
            if op.key_version > super::sync::KEY_VERSION {
                continue;
            }
            let Ok(plaintext) =
                crypto::decrypt_bytes(key, &crdt::aad(&op.namespace), &op.ciphertext, &op.nonce)
            else {
                tracing::debug!(seq = op.server_seq, "skipping undecryptable playlist op");
                continue;
            };
            let stamp = Stamp {
                hlc_ms: op.hlc_ms,
                device_id: op.device_id.clone(),
                client_seq: op.client_seq,
            };
            match op.namespace.as_str() {
                NS_PLAYLISTS => {
                    let Some(decoded) = crdt::decode_playlist_op(&plaintext, &stamp) else {
                        continue;
                    };
                    let id = decoded.playlist_id().to_owned();
                    if state
                        .playlists
                        .entry(id.clone())
                        .or_default()
                        .apply(&decoded, &stamp)
                    {
                        touched_playlists.insert(id);
                    }
                }
                NS_FOLDERS => {
                    let Some(decoded) = crdt::decode_folder_op(&plaintext, &stamp) else {
                        continue;
                    };
                    if state.folders.apply(&decoded, &stamp) {
                        touched_folders.insert(decoded.entity());
                    }
                }
                _ => continue,
            }
            self.observe(op.hlc_ms);
        }
        if touched_playlists.is_empty() && touched_folders.is_empty() {
            return Ok(());
        }
        self.store(user_id, &state, &touched_playlists, &touched_folders)
            .await?;
        self.reconcile_pending.store(true, Ordering::SeqCst);
        self.reconcile(user_id, &mut state).await
    }

    /// Writes the register state into the library: live playlists and
    /// folders appear with their contents and order, tombstoned ones go.
    async fn reconcile(&self, user_id: &str, state: &mut State) -> Result<(), ApiError> {
        let source = config::Source::default();
        let resolved = self.resolve_keys(state).await?;
        if !resolved.is_empty() {
            self.store(user_id, state, &resolved, &BTreeSet::new())
                .await?;
        }
        let store = self.db.load_playlists(&source).await.map_err(db_error)?;
        let current: HashMap<&str, &reader::models::Playlist> =
            store.playlists.iter().map(|p| (p.id.as_str(), p)).collect();
        let mut playlists_changed = false;
        for (id, record) in &state.playlists {
            let existing = current.get(id.as_str());
            let Some(meta) = record.live_meta() else {
                if record.is_tombstoned() && existing.is_some() {
                    self.db
                        .delete_playlist(&source, id)
                        .await
                        .map_err(db_error)?;
                    self.db
                        .set_playlist_folder(id, None)
                        .await
                        .map_err(db_error)?;
                    playlists_changed = true;
                }
                continue;
            };
            if existing.is_none_or(|p| p.name != meta.title) {
                let cover = existing
                    .and_then(|p| p.cover_path.as_ref())
                    .and_then(|p| p.to_str());
                let tag = existing.and_then(|p| p.image_tag.as_deref());
                self.db
                    .upsert_playlist_meta(&source, id, &meta.title, cover, tag)
                    .await
                    .map_err(db_error)?;
                playlists_changed = true;
            }
            let wanted: Vec<String> = record
                .live_entries()
                .iter()
                .map(|e| e.key.to_owned())
                .collect();
            if existing.is_none_or(|p| p.tracks != wanted) {
                let entries: Vec<reader::PlaylistEntry> =
                    wanted.into_iter().map(reader::PlaylistEntry::of).collect();
                self.db
                    .set_playlist_tracks(&source, id, &entries)
                    .await
                    .map_err(db_error)?;
                playlists_changed = true;
            }
        }

        let folders_changed = self.reconcile_folders(state, &store.folders).await?;
        self.reconcile_pending.store(false, Ordering::SeqCst);
        if playlists_changed {
            self.session.invalidate(Table::Playlists);
        }
        if folders_changed || playlists_changed {
            self.session.invalidate(Table::Folders);
        }
        Ok(())
    }

    async fn reconcile_folders(
        &self,
        state: &State,
        local: &[reader::PlaylistFolder],
    ) -> Result<bool, ApiError> {
        let mut changed = false;
        let current: HashMap<&str, &reader::PlaylistFolder> =
            local.iter().map(|f| (f.id.as_str(), f)).collect();
        for (id, record) in &state.folders.folders {
            if record.is_tombstoned() && current.contains_key(id.as_str()) {
                self.db.delete_folder(id).await.map_err(db_error)?;
                changed = true;
            }
        }
        let synced = |id: &str| {
            state
                .playlists
                .get(id)
                .is_some_and(|r| r.live_meta().is_some())
        };
        for (id, meta) in state.folders.live_folders() {
            let existing = current.get(id);
            if existing.is_none_or(|f| f.name != meta.name) {
                self.db
                    .create_folder(id, &meta.name)
                    .await
                    .map_err(db_error)?;
                changed = true;
            }
            // Playlists the hub does not carry (a server's) keep their place.
            let mut wanted: Vec<String> = state
                .folders
                .members_of(id)
                .into_iter()
                .map(|(p, _)| p.to_owned())
                .filter(|p| synced(p))
                .collect();
            if let Some(folder) = existing {
                wanted.extend(folder.playlist_ids.iter().filter(|p| !synced(p)).cloned());
            }
            if existing.is_none_or(|f| f.playlist_ids != wanted) {
                self.db
                    .set_folder_playlists(id, &wanted)
                    .await
                    .map_err(db_error)?;
                changed = true;
            }
        }
        // A synced playlist the state puts at the root leaves its local folder.
        for folder in local {
            for playlist in &folder.playlist_ids {
                if synced(playlist)
                    && state.folders.container(playlist).is_none()
                    && state
                        .folders
                        .folders
                        .get(&folder.id)
                        .is_some_and(FolderRecord::is_live)
                {
                    self.db
                        .set_playlist_folder(playlist, None)
                        .await
                        .map_err(db_error)?;
                    changed = true;
                }
            }
        }
        Ok(changed)
    }

    /// Finds this library's copy of entries another device added from its own
    /// folder library, by title and artist, since file paths differ between
    /// devices. An entry that matches nothing keeps its key and is marked
    /// tried, so the library is scanned only when something new arrives.
    async fn resolve_keys(&self, state: &mut State) -> Result<BTreeSet<String>, ApiError> {
        let source = config::Source::default();
        let mut pending: Vec<(String, String, String)> = Vec::new();
        for (playlist_id, record) in &state.playlists {
            for (entry_id, entry) in &record.entries {
                let Some(track) = entry
                    .content
                    .as_ref()
                    .and_then(|c| c.value.track.as_ref())
                    .filter(|t| t.source == LOCAL_SOURCE)
                else {
                    continue;
                };
                if entry.local_key.is_none() {
                    pending.push((
                        playlist_id.clone(),
                        entry_id.clone(),
                        track.track_key.clone(),
                    ));
                }
            }
        }
        if pending.is_empty() {
            return Ok(BTreeSet::new());
        }
        let keys: Vec<String> = pending.iter().map(|(_, _, k)| k.clone()).collect();
        let present: BTreeSet<String> = self
            .db
            .tracks_by_keys(&source, &keys)
            .await
            .map_err(db_error)?
            .into_iter()
            .map(|t| t.id.key().into_owned())
            .collect();
        let mut by_tags: Option<HashMap<(String, String), String>> = None;
        let mut touched = BTreeSet::new();
        for (playlist_id, entry_id, key) in pending {
            let local_key = if present.contains(&key) {
                key
            } else {
                if by_tags.is_none() {
                    by_tags = Some(self.library_by_tags(&source).await?);
                }
                let Some(entry) = state
                    .playlists
                    .get(&playlist_id)
                    .and_then(|r| r.entries.get(&entry_id))
                else {
                    continue;
                };
                let tags = entry
                    .content
                    .as_ref()
                    .and_then(|c| c.value.track.as_ref())
                    .and_then(|t| {
                        Some((
                            normalize(t.title.as_ref()?),
                            normalize(t.artist.as_deref().unwrap_or("")),
                        ))
                    });
                tags.and_then(|tags| by_tags.as_ref()?.get(&tags).cloned())
                    .unwrap_or(key)
            };
            if let Some(entry) = state
                .playlists
                .get_mut(&playlist_id)
                .and_then(|r| r.entries.get_mut(&entry_id))
            {
                entry.local_key = Some(local_key);
                touched.insert(playlist_id);
            }
        }
        Ok(touched)
    }

    async fn library_by_tags(
        &self,
        source: &config::Source,
    ) -> Result<HashMap<(String, String), String>, ApiError> {
        const PAGE: u32 = 2_000;
        let filter = db::TrackFilter::new(source.clone());
        let mut out = HashMap::new();
        let mut offset = 0;
        loop {
            let page = self
                .db
                .tracks_page(
                    &filter,
                    db::Page {
                        offset,
                        limit: PAGE,
                    },
                )
                .await
                .map_err(db_error)?;
            let fetched = page.len();
            for track in page {
                out.entry((normalize(&track.title), normalize(&track.artist)))
                    .or_insert_with(|| track.id.key().into_owned());
            }
            if fetched < PAGE as usize {
                return Ok(out);
            }
            offset += PAGE;
        }
    }
}

fn normalize(s: &str) -> String {
    s.trim().to_lowercase()
}

fn to_json<T: serde::Serialize>(value: &T) -> Option<String> {
    serde_json::to_string(value).ok()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    async fn device(dir: &std::path::Path, name: &str) -> (db::Db, PlaylistSync) {
        let database = db::init(&dir.join(format!("{name}.db"))).await.expect("db");
        let library = Arc::new(crate::LibraryService::new(
            database.clone(),
            config::Source::default(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.join(format!("{name}-covers")),
        ));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_player(library, player, Default::default());
        let sync = PlaylistSync::new(database.clone(), session);
        (database, sync)
    }

    /// The outbox as the hub would relay it: encrypted under the contract's AAD.
    async fn relay(database: &db::Db, key: &[u8; 32], device_id: &str) -> Vec<EncryptedOp> {
        let pending = database.hub_sync_pending_ops(500).await.expect("outbox");
        database
            .hub_sync_ack_outbox(pending.last().map_or(0, |op| op.client_seq))
            .await
            .expect("ack");
        pending
            .into_iter()
            .enumerate()
            .map(|(i, op)| {
                let (ciphertext, nonce) = crypto::encrypt_bytes(
                    key,
                    &crdt::aad(&op.namespace),
                    op.payload_json.as_bytes(),
                )
                .expect("encrypt");
                EncryptedOp {
                    server_seq: i as u64 + 1,
                    device_id: device_id.into(),
                    client_seq: op.client_seq,
                    hlc_ms: op.hlc_ms,
                    namespace: op.namespace,
                    ciphertext,
                    nonce,
                    key_version: 1,
                    received_at_unix_ms: 0,
                }
            })
            .collect()
    }

    #[tokio::test]
    async fn a_playlist_and_its_folder_reach_another_device() {
        let dir = tempfile::tempdir().expect("tempdir");
        let key = [7u8; 32];
        let source = config::Source::default();
        let (desktop_db, desktop) = device(dir.path(), "desktop").await;
        let (phone_db, phone) = device(dir.path(), "phone").await;

        let playlist = uuid::Uuid::new_v4().to_string();
        let folder = uuid::Uuid::new_v4().to_string();
        desktop_db
            .upsert_playlist_meta(&source, &playlist, "Late Night", None, None)
            .await
            .unwrap();
        let tracks: Vec<reader::PlaylistEntry> = ["/m/a.flac", "/m/b.flac", "/m/a.flac"]
            .into_iter()
            .map(reader::PlaylistEntry::of)
            .collect();
        desktop_db
            .set_playlist_tracks(&source, &playlist, &tracks)
            .await
            .unwrap();
        desktop_db.create_folder(&folder, "Evening").await.unwrap();
        desktop_db
            .set_playlist_folder(&playlist, Some(&folder))
            .await
            .unwrap();

        let ctx = Ctx {
            user_id: "user-1",
            hub_url: "http://hub",
            device_id: "desktop-1",
        };
        assert!(desktop.capture(&ctx).await.unwrap() > 0);
        assert_eq!(
            desktop.capture(&ctx).await.unwrap(),
            0,
            "nothing new to send"
        );

        let ops = relay(&desktop_db, &key, "desktop-1").await;
        let refs: Vec<&EncryptedOp> = ops.iter().collect();
        phone.apply_remote("user-1", &key, &refs).await.unwrap();

        let store = phone_db.load_playlists(&source).await.unwrap();
        assert_eq!(store.playlists.len(), 1);
        assert_eq!(store.playlists[0].name, "Late Night");
        assert_eq!(
            store.playlists[0].tracks,
            ["/m/a.flac", "/m/b.flac", "/m/a.flac"]
        );
        assert_eq!(store.folders.len(), 1);
        assert_eq!(store.folders[0].name, "Evening");
        assert_eq!(
            store.folders[0].playlist_ids,
            std::slice::from_ref(&playlist)
        );

        // The phone reorders and renames; the desktop follows.
        let phone_ctx = Ctx {
            user_id: "user-1",
            hub_url: "http://hub",
            device_id: "phone-1",
        };
        assert_eq!(
            phone.capture(&phone_ctx).await.unwrap(),
            0,
            "a reconcile is not an edit"
        );
        let reordered: Vec<reader::PlaylistEntry> = ["/m/b.flac", "/m/a.flac"]
            .into_iter()
            .map(reader::PlaylistEntry::of)
            .collect();
        phone_db
            .set_playlist_tracks(&source, &playlist, &reordered)
            .await
            .unwrap();
        phone_db
            .upsert_playlist_meta(&source, &playlist, "Later Night", None, None)
            .await
            .unwrap();
        assert!(phone.capture(&phone_ctx).await.unwrap() > 0);
        let ops = relay(&phone_db, &key, "phone-1").await;
        let refs: Vec<&EncryptedOp> = ops.iter().collect();
        desktop.apply_remote("user-1", &key, &refs).await.unwrap();
        let store = desktop_db.load_playlists(&source).await.unwrap();
        assert_eq!(store.playlists[0].name, "Later Night");
        assert_eq!(store.playlists[0].tracks, ["/m/b.flac", "/m/a.flac"]);

        // A delete removes it everywhere and is not re-created by a later capture.
        desktop_db
            .delete_playlist(&source, &playlist)
            .await
            .unwrap();
        assert!(desktop.capture(&ctx).await.unwrap() > 0);
        let ops = relay(&desktop_db, &key, "desktop-1").await;
        let refs: Vec<&EncryptedOp> = ops.iter().collect();
        phone.apply_remote("user-1", &key, &refs).await.unwrap();
        assert!(
            phone_db
                .load_playlists(&source)
                .await
                .unwrap()
                .playlists
                .is_empty()
        );
        assert_eq!(phone.capture(&phone_ctx).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn ops_under_the_wrong_aad_are_skipped() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (phone_db, phone) = device(dir.path(), "phone").await;
        let key = [7u8; 32];
        let playlist = uuid::Uuid::new_v4().to_string();
        let payload = crdt::encode(
            crdt::PlaylistOp::Create {
                playlist_id: playlist,
                title: "x".into(),
                description: String::new(),
            },
            10,
            "desktop-1",
        )
        .unwrap();
        let (ciphertext, nonce) =
            crypto::encrypt_bytes(&key, b"kopuzer-sync-v1:favorites", payload.as_bytes()).unwrap();
        let op = EncryptedOp {
            server_seq: 1,
            device_id: "desktop-1".into(),
            client_seq: 1,
            hlc_ms: 10,
            namespace: NS_PLAYLISTS.into(),
            ciphertext,
            nonce,
            key_version: 1,
            received_at_unix_ms: 0,
        };
        phone.apply_remote("user-1", &key, &[&op]).await.unwrap();
        assert!(
            phone_db
                .load_playlists(&config::Source::default())
                .await
                .unwrap()
                .playlists
                .is_empty()
        );
    }
}
