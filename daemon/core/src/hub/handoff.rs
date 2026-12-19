//! Queue handoff snapshots (`queue-handoff-v1[:<device_id>]`), as Kopuzer's
//! `docs/SYNC_PAYLOADS.md` specifies them.
//!
//! Each device keeps its own queue in its per-device kind, and the device
//! that is playing also points the shared kind at it. Another device lists
//! those queues and, on request, continues one: replaced locally and paused
//! unless asked to play. A handoff never touches playlists.

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

use api::{
    ApiError, HubQueueHandoff, Page, PlayerCommand, QueueContext, QueueMode, SetQueueRequest,
};
use hub_proto::v1::{PutSnapshotRequest, SnapshotResponse};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::playlist_crdt::{self as crdt, TrackDescriptor, is_device_id, is_uuid};
use super::{HubService, crypto, snapshot};
use crate::session::SessionHandle;

pub(crate) const SHARED_KIND: &str = "queue-handoff-v1";
const VERSION: u64 = 1;
pub(crate) const MAX_QUEUE: usize = 1000;
const MAX_PLAINTEXT: usize = 2_097_136;
const MAX_POSITION_MS: u64 = 86_400_000;

/// The per-device kind, or `None` for an id too long to form a valid kind.
pub(crate) fn device_kind(device_id: &str) -> Option<String> {
    is_device_id(device_id).then(|| format!("{SHARED_KIND}:{device_id}"))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub entry_id: String,
    #[serde(flatten)]
    pub track: TrackDescriptor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Payload {
    pub v: u64,
    pub device_id: String,
    pub hlc_ms: i64,
    pub playing: bool,
    pub position_ms: u64,
    pub current: Option<Entry>,
    pub queue: Vec<Entry>,
}

impl Payload {
    /// The payload as a receiver may use it, or `None` when the contract says
    /// to ignore it. Duplicate entry ids keep their first occurrence and a
    /// `current` naming no queue entry reads as none.
    pub(crate) fn validated(mut self, expected_device: &str) -> Option<Self> {
        if self.v != VERSION
            || self.device_id != expected_device
            || !is_device_id(&self.device_id)
            || self.hlc_ms < 0
            || self.position_ms > MAX_POSITION_MS
            || self.queue.len() > MAX_QUEUE
            || self
                .queue
                .iter()
                .chain(&self.current)
                .any(|e| !is_uuid(&e.entry_id) || !e.track.is_valid())
        {
            return None;
        }
        let mut seen = BTreeSet::new();
        self.queue.retain(|e| seen.insert(e.entry_id.clone()));
        if let Some(current) = &self.current
            && !self.queue.iter().any(|e| {
                e.entry_id == current.entry_id
                    && e.track.source == current.track.source
                    && e.track.track_key == current.track.track_key
            })
        {
            self.current = None;
        }
        if self.queue.is_empty() {
            self.position_ms = 0;
        }
        Some(self)
    }

    /// Plaintext JSON under the 2 MiB snapshot limit: metadata goes first,
    /// then the tail of the queue, never the current entry.
    pub(crate) fn encode(mut self) -> Result<Vec<u8>, ApiError> {
        let encode = |p: &Payload| {
            serde_json::to_vec(p)
                .map_err(|e| ApiError::internal(format!("encoding queue handoff: {e}")))
        };
        let mut bytes = encode(&self)?;
        if bytes.len() <= MAX_PLAINTEXT {
            return Ok(bytes);
        }
        for entry in self.queue.iter_mut() {
            entry.track.title = None;
            entry.track.artist = None;
            entry.track.album = None;
        }
        bytes = encode(&self)?;
        let current = self.current.as_ref().map(|c| c.entry_id.clone());
        while bytes.len() > MAX_PLAINTEXT && !self.queue.is_empty() {
            let drop = self.queue.len().div_ceil(10);
            let keep = self.queue.len() - drop;
            let tail_has_current = self.queue[keep..]
                .iter()
                .any(|e| Some(&e.entry_id) == current.as_ref());
            self.queue.truncate(keep);
            if tail_has_current {
                self.current = None;
            }
            bytes = encode(&self)?;
        }
        Ok(bytes)
    }
}

/// A stable entry id for the queue row at `index`: the same row keeps its id
/// across writes, which the contract asks for, without the queue storing one.
fn entry_id(device_id: &str, index: usize, key: &str) -> String {
    let digest = Sha256::digest(format!("{device_id}\n{index}\n{key}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .hyphenated()
        .to_string()
}

/// The descriptor `source` for a queue row: its service, or `local` for a file.
fn source_of(track: &api::TrackInfo) -> String {
    let service = reader::TrackId::from_legacy_path(&track.uid)
        .service()
        .map(|svc| svc.id().to_ascii_lowercase())
        .unwrap_or_default();
    let clean: String = service
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
        .take(64)
        .collect();
    if clean.is_empty() {
        "local".into()
    } else {
        clean
    }
}

fn describe(track: &api::TrackInfo) -> TrackDescriptor {
    let text = |s: &str| (!s.is_empty()).then(|| s.to_owned());
    TrackDescriptor {
        source: source_of(track),
        track_key: track.key.clone(),
        title: text(&track.title),
        artist: text(&track.artist),
        album: text(&track.album),
        duration_ms: track.duration_ms,
    }
    .clamped()
}

/// What this device last wrote, so an unchanged queue is not written again.
#[derive(Default)]
pub(crate) struct Publisher {
    last: Mutex<Option<Payload>>,
}

impl Publisher {
    /// Writes this device's queue to its per-device kind, and to the shared
    /// kind while it plays.
    pub(crate) async fn publish(
        &self,
        hub: &HubService,
        session: &SessionHandle,
        hlc_ms: i64,
    ) -> Result<(), ApiError> {
        let (user_id, key) = hub.e2ee_key(super::sync::SYNC_DOMAIN)?;
        let (device_id, _, _, _) = hub.ensure_device_identity().await?;
        let Some(kind) = device_kind(&device_id) else {
            return Ok(());
        };
        let payload = capture(session, &device_id, hlc_ms).await?;
        let unchanged = self
            .last
            .lock()
            .map(|last| {
                last.as_ref().is_some_and(|l| {
                    Payload {
                        hlc_ms,
                        ..l.clone()
                    } == payload
                })
            })
            .unwrap_or(false);
        if unchanged || current_user(hub) != Some(user_id) {
            return Ok(());
        }
        let shared = payload.current.is_some() && payload.playing;
        let plaintext = payload.clone().encode()?;
        put(hub, &key, &device_id, &kind, &plaintext, None).await?;
        if shared {
            self.point_shared(hub, &key, &device_id, &payload, &plaintext)
                .await?;
        }
        if let Ok(mut last) = self.last.lock() {
            *last = Some(payload);
        }
        Ok(())
    }

    async fn point_shared(
        &self,
        hub: &HubService,
        key: &[u8; 32],
        device_id: &str,
        payload: &Payload,
        plaintext: &[u8],
    ) -> Result<(), ApiError> {
        for _ in 0..snapshot::CONFLICT_RETRIES {
            let seen = snapshot::get(hub, SHARED_KIND).await?;
            if let Some(stored) = decrypt(key, SHARED_KIND, &seen)
                && (stored.hlc_ms, stored.device_id.as_str()) > (payload.hlc_ms, device_id)
            {
                return Ok(());
            }
            let expected = snapshot::expected_from(&seen);
            if put(hub, key, device_id, SHARED_KIND, plaintext, expected)
                .await?
                .is_some()
            {
                return Ok(());
            }
        }
        Ok(())
    }
}

fn current_user(hub: &HubService) -> Option<String> {
    hub.current_user_id()
}

async fn put(
    hub: &HubService,
    key: &[u8; 32],
    device_id: &str,
    kind: &str,
    plaintext: &[u8],
    expected: Option<u64>,
) -> Result<Option<hub_proto::v1::SnapshotMeta>, ApiError> {
    let (ciphertext, nonce) = crypto::encrypt_bytes(key, &crdt::aad(kind), plaintext)?;
    snapshot::put(
        hub,
        PutSnapshotRequest {
            device_id: device_id.to_owned(),
            kind: kind.to_owned(),
            through_server_seq: 0,
            ciphertext,
            nonce,
            key_version: super::sync::KEY_VERSION,
            expected_updated_at_unix_ms: expected,
        },
    )
    .await
}

/// The snapshot's payload when it decrypts and validates against its kind.
fn decrypt(key: &[u8; 32], kind: &str, snapshot: &SnapshotResponse) -> Option<Payload> {
    if !snapshot.found {
        return None;
    }
    let meta = snapshot.meta.as_ref()?;
    if meta.key_version > super::sync::KEY_VERSION {
        return None;
    }
    let plaintext =
        crypto::decrypt_bytes(key, &crdt::aad(kind), &snapshot.ciphertext, &snapshot.nonce).ok()?;
    if plaintext.len() > MAX_PLAINTEXT {
        return None;
    }
    let payload: Payload = serde_json::from_slice(&plaintext).ok()?;
    let expected = kind
        .strip_prefix(SHARED_KIND)
        .and_then(|rest| rest.strip_prefix(':'))
        .unwrap_or(&meta.device_id);
    if meta.device_id != expected {
        return None;
    }
    payload.validated(expected)
}

async fn capture(
    session: &SessionHandle,
    device_id: &str,
    hlc_ms: i64,
) -> Result<Payload, ApiError> {
    let state = session.state();
    let window = session
        .queue_window(Page {
            offset: 0,
            limit: MAX_QUEUE as u32,
        })
        .await?;
    let queue: Vec<Entry> = window
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| (1..=512).contains(&item.track.key.len()))
        .map(|(i, item)| Entry {
            entry_id: entry_id(device_id, i, &item.track.key),
            track: describe(&item.track),
        })
        .collect();
    let current = state.queue.index.and_then(|index| {
        let offset = index.checked_sub(window.offset)? as usize;
        let item = window.items.get(offset)?;
        queue
            .iter()
            .find(|e| e.entry_id == entry_id(device_id, offset, &item.track.key))
            .cloned()
    });
    let playing = state.position.as_ref().is_some_and(|p| p.playing);
    let position_ms = state
        .position
        .as_ref()
        .map(|p| {
            if p.playing {
                p.ms + state.now_ms.saturating_sub(p.at_ms)
            } else {
                p.ms
            }
        })
        .unwrap_or(0)
        .min(MAX_POSITION_MS);
    Ok(Payload {
        v: VERSION,
        device_id: device_id.to_owned(),
        hlc_ms,
        playing,
        position_ms: if queue.is_empty() { 0 } else { position_ms },
        current: current.filter(|_| !queue.is_empty()),
        queue,
    })
}

/// Every other device's last queue, newest first.
pub(crate) async fn list(hub: &HubService) -> Result<Vec<HubQueueHandoff>, ApiError> {
    let (_, key) = hub.e2ee_key(super::sync::SYNC_DOMAIN)?;
    let devices = hub.list_devices().await?;
    let mut out = Vec::new();
    for device in devices.into_iter().filter(|d| !d.is_current) {
        let Some(kind) = device_kind(&device.device_id) else {
            continue;
        };
        let seen = match snapshot::get(hub, &kind).await {
            Ok(seen) => seen,
            Err(error) => {
                tracing::debug!(%error, "could not read a device's queue handoff");
                continue;
            }
        };
        let Some(payload) = decrypt(&key, &kind, &seen) else {
            continue;
        };
        if payload.queue.is_empty() {
            continue;
        }
        let current = payload.current.as_ref().map(|c| &c.track);
        out.push(HubQueueHandoff {
            device_id: device.device_id,
            device_name: device.name,
            captured_at_unix_ms: payload.hlc_ms,
            playing: payload.playing,
            position_ms: payload.position_ms,
            track_count: payload.queue.len() as u32,
            current_title: current.and_then(|t| t.title.clone()).unwrap_or_default(),
            current_artist: current.and_then(|t| t.artist.clone()).unwrap_or_default(),
            current_duration_ms: current.and_then(|t| t.duration_ms),
        });
    }
    out.sort_by_key(|h| std::cmp::Reverse(h.captured_at_unix_ms));
    Ok(out)
}

/// Replaces the local queue with `device_id`'s, paused at its position unless
/// `play`. Entries this library cannot play are left out.
pub(crate) async fn resume(
    hub: &HubService,
    session: &SessionHandle,
    db: &db::Db,
    device_id: &str,
    play: bool,
) -> Result<(), ApiError> {
    let (_, key) = hub.e2ee_key(super::sync::SYNC_DOMAIN)?;
    let kind = device_kind(device_id).ok_or_else(|| ApiError::invalid_input("unknown device"))?;
    let seen = snapshot::get(hub, &kind).await?;
    let payload = decrypt(&key, &kind, &seen)
        .ok_or_else(|| ApiError::not_found("that device has no queue to continue"))?;
    let active = session.sources().active.clone();
    let keys: Vec<String> = payload
        .queue
        .iter()
        .map(|e| e.track.track_key.clone())
        .collect();
    let playable: HashMap<String, Option<u64>> = db
        .tracks_by_keys(&active, &keys)
        .await
        .map_err(|e| ApiError::internal(format!("reading the library: {e}")))?
        .into_iter()
        .map(|t| {
            (
                t.id.key().into_owned(),
                Some(t.duration.saturating_mul(1000)),
            )
        })
        .collect();
    let kept: Vec<&Entry> = payload
        .queue
        .iter()
        .filter(|e| playable.contains_key(&e.track.track_key))
        .collect();
    if kept.is_empty() {
        return Err(ApiError::not_found(
            "none of that device's queue is in this library",
        ));
    }
    let start = payload
        .current
        .as_ref()
        .and_then(|c| kept.iter().position(|e| e.entry_id == c.entry_id));
    session
        .set_queue(SetQueueRequest {
            mode: QueueMode::Replace,
            context: QueueContext::Tracks {
                keys: kept.iter().map(|e| e.track.track_key.clone()).collect(),
            },
            start_index: start.map(|i| i as u32),
            shuffle: Some(false),
        })
        .await?;
    if !play {
        session.player_command(PlayerCommand::Pause).await?;
    }
    if let Some(entry) = start.map(|i| kept[i]) {
        let duration = entry
            .track
            .duration_ms
            .or_else(|| playable.get(&entry.track.track_key).copied().flatten())
            .filter(|d| *d > 0);
        let position_ms = duration.map_or(payload.position_ms, |d| payload.position_ms.min(d));
        if position_ms > 0 {
            session
                .player_command(PlayerCommand::Seek { position_ms })
                .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, key: &str) -> Entry {
        Entry {
            entry_id: id.into(),
            track: TrackDescriptor {
                source: "jellyfin".into(),
                track_key: key.into(),
                title: Some("Song".into()),
                artist: None,
                album: None,
                duration_ms: Some(245_000),
            },
        }
    }

    const A: &str = "d3e8a5c6-ae3f-4f2b-9d2c-7b3a4f5e6d7c";
    const B: &str = "e4f9b6d7-bf40-4a3c-8e3d-8c4b5a6f7e8d";

    fn payload() -> Payload {
        Payload {
            v: 1,
            device_id: "desktop-1".into(),
            hlc_ms: 1_760_000_030_000,
            playing: true,
            position_ms: 42_000,
            current: Some(entry(A, "2f9c")),
            queue: vec![entry(A, "2f9c"), entry(B, "9a1b")],
        }
    }

    #[test]
    fn kinds_respect_the_47_byte_device_limit() {
        assert_eq!(
            device_kind("desktop-1").as_deref(),
            Some("queue-handoff-v1:desktop-1")
        );
        assert!(device_kind(&"d".repeat(47)).is_some());
        assert!(device_kind(&"d".repeat(48)).is_none());
        assert!(device_kind("has space").is_none());
    }

    #[test]
    fn decodes_the_spec_example() {
        let json = r#"{"v":1,"device_id":"desktop-1","hlc_ms":1760000030000,"playing":true,
          "position_ms":42000,
          "current":{"entry_id":"d3e8a5c6-ae3f-4f2b-9d2c-7b3a4f5e6d7c","source":"jellyfin","track_key":"2f9c","title":"Song","duration_ms":245000},
          "queue":[{"entry_id":"d3e8a5c6-ae3f-4f2b-9d2c-7b3a4f5e6d7c","source":"jellyfin","track_key":"2f9c","title":"Song","duration_ms":245000},
                   {"entry_id":"e4f9b6d7-bf40-4a3c-8e3d-8c4b5a6f7e8d","source":"jellyfin","track_key":"9a1b","title":"Song","duration_ms":245000}]}"#;
        let parsed: Payload = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.validated("desktop-1"), Some(payload()));
    }

    #[test]
    fn rejects_what_the_contract_says_to_ignore() {
        assert!(payload().validated("phone-1").is_none(), "device mismatch");
        assert!(
            Payload { v: 2, ..payload() }
                .validated("desktop-1")
                .is_none()
        );
        let mut long = payload();
        long.queue = (0..=MAX_QUEUE)
            .map(|i| entry(&uuid::Uuid::new_v4().to_string(), &i.to_string()))
            .collect();
        assert!(long.validated("desktop-1").is_none());
        let mut stray = payload();
        stray.current = Some(entry(B, "other"));
        assert_eq!(stray.validated("desktop-1").unwrap().current, None);
        let mut dupes = payload();
        dupes.queue.push(entry(A, "again"));
        assert_eq!(dupes.validated("desktop-1").unwrap().queue.len(), 2);
    }

    #[test]
    fn snapshot_aad_is_the_kind() {
        let key = [3u8; 32];
        let kind = device_kind("desktop-1").unwrap();
        let plaintext = payload().encode().unwrap();
        let (ciphertext, nonce) =
            crypto::encrypt_bytes(&key, &crdt::aad(&kind), &plaintext).unwrap();
        let found = SnapshotResponse {
            found: true,
            meta: Some(hub_proto::v1::SnapshotMeta {
                kind: kind.clone(),
                device_id: "desktop-1".into(),
                key_version: 1,
                ..Default::default()
            }),
            ciphertext,
            nonce,
        };
        assert_eq!(decrypt(&key, &kind, &found), Some(payload()));
        assert_eq!(
            decrypt(&key, SHARED_KIND, &found),
            None,
            "AAD binds the kind"
        );
    }

    #[test]
    fn entry_ids_are_stable_canonical_uuids() {
        let id = entry_id("desktop-1", 3, "key");
        assert!(is_uuid(&id));
        assert_eq!(id, entry_id("desktop-1", 3, "key"));
        assert_ne!(id, entry_id("desktop-1", 4, "key"));
    }

    #[test]
    fn oversized_queues_trim_the_tail_and_keep_current() {
        let mut big = payload();
        let long = "x".repeat(1024);
        big.queue = (0..MAX_QUEUE)
            .map(|i| {
                let mut e = entry(&uuid::Uuid::new_v4().to_string(), &"k".repeat(512));
                e.track.title = Some(long.clone());
                e.track.artist = Some(long.clone());
                e.track.album = Some(long.clone());
                if i == 0 {
                    e.entry_id = A.into();
                }
                e
            })
            .collect();
        big.current = Some(big.queue[0].clone());
        let bytes = big.encode().unwrap();
        assert!(bytes.len() <= MAX_PLAINTEXT);
        let back: Payload = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back.current.unwrap().entry_id, A);
    }
}
