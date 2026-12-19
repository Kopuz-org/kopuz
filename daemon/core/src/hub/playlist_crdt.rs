//! The `playlists` and `playlist_folders` op namespaces, as Kopuzer's
//! `docs/SYNC_PAYLOADS.md` specifies them: payload shapes and validation,
//! last-writer-wins registers ordered by `(hlc_ms, device_id, client_seq)`,
//! fractional order keys, and the diff that turns a local edit into ops.
//!
//! Everything here is pure; storage and the local library live in
//! `playlist_sync`.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use serde::{Deserialize, Serialize};

pub(crate) const NS_PLAYLISTS: &str = "playlists";
pub(crate) const NS_FOLDERS: &str = "playlist_folders";
const PAYLOAD_VERSION: u64 = 1;
/// Largest op plaintext that fits the hub's 64 KiB ciphertext limit after the GCM tag.
pub(crate) const MAX_OP_PLAINTEXT: usize = 65_520;
const MAX_ADDED_AT_MS: i64 = 4_102_444_800_000;
const MAX_DURATION_MS: u64 = 86_400_000;
const MAX_ORDER_KEY: usize = 256;

/// AAD for an op namespace or a snapshot kind under this contract.
pub(crate) fn aad(namespace_or_kind: &str) -> Vec<u8> {
    format!("kopuzer-sync-v1:{namespace_or_kind}").into_bytes()
}

/// The LWW order key of an op. Field order gives the comparison the spec
/// asks for: numeric `hlc_ms`, byte-wise `device_id`, numeric `client_seq`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Stamp {
    pub hlc_ms: i64,
    pub device_id: String,
    pub client_seq: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Reg<T> {
    pub stamp: Stamp,
    pub value: T,
}

/// Writes `value` when `stamp` is strictly greater than the stored one, so a
/// replayed op is a no-op and arrival order never matters.
fn write<T>(slot: &mut Option<Reg<T>>, stamp: &Stamp, value: T) -> bool {
    if slot.as_ref().is_some_and(|reg| *stamp <= reg.stamp) {
        return false;
    }
    *slot = Some(Reg {
        stamp: stamp.clone(),
        value,
    });
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TrackDescriptor {
    pub source: String,
    pub track_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
}

impl TrackDescriptor {
    pub(crate) fn is_valid(&self) -> bool {
        let text = |s: &Option<String>| s.as_ref().is_none_or(|s| s.len() <= 1024);
        (1..=64).contains(&self.source.len())
            && self
                .source
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            && (1..=512).contains(&self.track_key.len())
            && text(&self.title)
            && text(&self.artist)
            && text(&self.album)
            && self.duration_ms.is_none_or(|d| d <= MAX_DURATION_MS)
    }

    /// Drops metadata that would break a limit, keeping the identity.
    pub(crate) fn clamped(mut self) -> Self {
        for field in [&mut self.title, &mut self.artist, &mut self.album] {
            if field.as_ref().is_some_and(|s| s.len() > 1024) {
                *field = None;
            }
        }
        self.duration_ms = self.duration_ms.filter(|d| *d <= MAX_DURATION_MS);
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum PlaylistOp {
    #[serde(rename = "playlist.create")]
    Create {
        playlist_id: String,
        title: String,
        description: String,
    },
    #[serde(rename = "playlist.update")]
    Update {
        playlist_id: String,
        title: String,
        description: String,
    },
    #[serde(rename = "playlist.delete")]
    Delete { playlist_id: String },
    #[serde(rename = "playlist.entry.put")]
    EntryPut {
        playlist_id: String,
        entry_id: String,
        track: TrackDescriptor,
        order_key: String,
        added_at_ms: i64,
    },
    #[serde(rename = "playlist.entry.move")]
    EntryMove {
        playlist_id: String,
        entry_id: String,
        order_key: String,
    },
    #[serde(rename = "playlist.entry.delete")]
    EntryDelete {
        playlist_id: String,
        entry_id: String,
    },
}

impl PlaylistOp {
    pub(crate) fn playlist_id(&self) -> &str {
        match self {
            Self::Create { playlist_id, .. }
            | Self::Update { playlist_id, .. }
            | Self::Delete { playlist_id }
            | Self::EntryPut { playlist_id, .. }
            | Self::EntryMove { playlist_id, .. }
            | Self::EntryDelete { playlist_id, .. } => playlist_id,
        }
    }

    fn is_valid(&self) -> bool {
        let meta =
            |title: &str, description: &str| title.len() <= 1024 && description.len() <= 4096;
        is_uuid(self.playlist_id())
            && match self {
                Self::Create {
                    title, description, ..
                }
                | Self::Update {
                    title, description, ..
                } => meta(title, description),
                Self::Delete { .. } => true,
                Self::EntryPut {
                    entry_id,
                    track,
                    order_key,
                    added_at_ms,
                    ..
                } => {
                    is_uuid(entry_id)
                        && track.is_valid()
                        && is_order_key(order_key)
                        && (0..=MAX_ADDED_AT_MS).contains(added_at_ms)
                }
                Self::EntryMove {
                    entry_id,
                    order_key,
                    ..
                } => is_uuid(entry_id) && is_order_key(order_key),
                Self::EntryDelete { entry_id, .. } => is_uuid(entry_id),
            }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub(crate) enum FolderOp {
    #[serde(rename = "folder.create")]
    Create {
        folder_id: String,
        name: String,
        parent_id: Option<String>,
        order_key: String,
    },
    #[serde(rename = "folder.update")]
    Update {
        folder_id: String,
        name: String,
        parent_id: Option<String>,
    },
    #[serde(rename = "folder.move")]
    Move {
        folder_id: String,
        order_key: String,
    },
    #[serde(rename = "folder.delete")]
    Delete { folder_id: String },
    #[serde(rename = "folder.playlist.set")]
    PlaylistSet {
        playlist_id: String,
        folder_id: Option<String>,
        order_key: String,
    },
    #[serde(rename = "folder.playlist.move")]
    PlaylistMove {
        playlist_id: String,
        order_key: String,
    },
    #[serde(rename = "folder.playlist.remove")]
    PlaylistRemove { playlist_id: String },
}

impl FolderOp {
    /// The stored entity this op writes: a folder or a playlist's membership.
    pub(crate) fn entity(&self) -> String {
        match self {
            Self::Create { folder_id, .. }
            | Self::Update { folder_id, .. }
            | Self::Move { folder_id, .. }
            | Self::Delete { folder_id } => folder_entity(folder_id),
            Self::PlaylistSet { playlist_id, .. }
            | Self::PlaylistMove { playlist_id, .. }
            | Self::PlaylistRemove { playlist_id } => member_entity(playlist_id),
        }
    }

    fn is_valid(&self) -> bool {
        let parent = |p: &Option<String>| p.as_deref().is_none_or(is_uuid);
        let name = |n: &str| (1..=512).contains(&n.len());
        match self {
            Self::Create {
                folder_id,
                name: n,
                parent_id,
                order_key,
            } => is_uuid(folder_id) && name(n) && parent(parent_id) && is_order_key(order_key),
            Self::Update {
                folder_id,
                name: n,
                parent_id,
            } => is_uuid(folder_id) && name(n) && parent(parent_id),
            Self::Move {
                folder_id,
                order_key,
            } => is_uuid(folder_id) && is_order_key(order_key),
            Self::Delete { folder_id } => is_uuid(folder_id),
            Self::PlaylistSet {
                playlist_id,
                folder_id,
                order_key,
            } => is_uuid(playlist_id) && parent(folder_id) && is_order_key(order_key),
            Self::PlaylistMove {
                playlist_id,
                order_key,
            } => is_uuid(playlist_id) && is_order_key(order_key),
            Self::PlaylistRemove { playlist_id } => is_uuid(playlist_id),
        }
    }
}

pub(crate) fn folder_entity(folder_id: &str) -> String {
    format!("folder:{folder_id}")
}

pub(crate) fn member_entity(playlist_id: &str) -> String {
    format!("member:{playlist_id}")
}

#[derive(Serialize, Deserialize)]
struct Envelope<Op> {
    v: u64,
    hlc_ms: i64,
    device_id: String,
    #[serde(flatten)]
    op: Op,
}

/// Plaintext JSON for `op`, stamped with the envelope fields it must repeat.
pub(crate) fn encode<Op: Serialize>(
    op: Op,
    hlc_ms: i64,
    device_id: &str,
) -> serde_json::Result<String> {
    serde_json::to_string(&Envelope {
        v: PAYLOAD_VERSION,
        hlc_ms,
        device_id: device_id.to_owned(),
        op,
    })
}

/// Decodes one op, or `None` when it must not be applied: an unknown `v`, a
/// malformed or out-of-range field, or an envelope mismatch.
fn decode<Op: serde::de::DeserializeOwned>(plaintext: &[u8], stamp: &Stamp) -> Option<Op> {
    let value: serde_json::Value = serde_json::from_slice(plaintext).ok()?;
    if value.get("v")?.as_u64()? != PAYLOAD_VERSION {
        return None;
    }
    let envelope: Envelope<Op> = serde_json::from_value(value).ok()?;
    (envelope.hlc_ms == stamp.hlc_ms
        && envelope.hlc_ms >= 0
        && envelope.device_id == stamp.device_id
        && is_device_id(&envelope.device_id))
    .then_some(envelope.op)
}

pub(crate) fn decode_playlist_op(plaintext: &[u8], stamp: &Stamp) -> Option<PlaylistOp> {
    decode::<PlaylistOp>(plaintext, stamp).filter(PlaylistOp::is_valid)
}

pub(crate) fn decode_folder_op(plaintext: &[u8], stamp: &Stamp) -> Option<FolderOp> {
    decode::<FolderOp>(plaintext, stamp).filter(FolderOp::is_valid)
}

pub(crate) fn is_uuid(s: &str) -> bool {
    s.len() == 36 && uuid::Uuid::parse_str(s).is_ok_and(|id| id.hyphenated().to_string() == s)
}

pub(crate) fn is_device_id(s: &str) -> bool {
    (1..=47).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

// ---- Fractional order keys ------------------------------------------------

const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

fn digit(c: u8) -> Option<usize> {
    ALPHABET.iter().position(|&a| a == c)
}

fn is_order_key(s: &str) -> bool {
    (1..=MAX_ORDER_KEY).contains(&s.len()) && s.bytes().all(|b| digit(b).is_some())
}

/// A key strictly between `lo` and `hi` (`None` for an open end), exactly as
/// the contract's `between` defines it; `None` when there is no such key.
pub(crate) fn between(lo: Option<&str>, hi: Option<&str>) -> Option<String> {
    let ch = |d: usize| ALPHABET[d] as char;
    match (lo, hi) {
        (Some(lo), Some(hi)) if lo >= hi => None,
        (None, None) => Some("V".into()),
        (Some(lo), None) => {
            let bytes = lo.as_bytes();
            match bytes.iter().position(|&b| digit(b).is_some_and(|d| d < 61)) {
                Some(i) => Some(format!("{}{}", &lo[..i], ch(digit(bytes[i])? + 1))),
                None => Some(format!("{lo}V")),
            }
        }
        (None, Some(hi)) => {
            let bytes = hi.as_bytes();
            match bytes.iter().position(|&b| digit(b).is_some_and(|d| d > 0)) {
                Some(i) => Some(format!("{}{}", &hi[..i], ch(digit(bytes[i])? - 1))),
                None if hi.len() > 1 => Some(hi[..hi.len() - 1].to_owned()),
                None => None,
            }
        }
        (Some(lo), Some(hi)) => {
            let (l, h) = (lo.as_bytes(), hi.as_bytes());
            let k = l.iter().zip(h).take_while(|(a, b)| a == b).count();
            if k < l.len() && k < h.len() {
                let (dl, dh) = (digit(l[k])?, digit(h[k])?);
                if dh - dl >= 2 {
                    return Some(format!("{}{}", &lo[..k], ch((dl + dh) / 2)));
                }
                let rest = between(Some(&lo[k + 1..]).filter(|s| !s.is_empty()), None)?;
                return Some(format!("{}{rest}", &lo[..=k]));
            }
            // k == lo.len(): lo is a proper prefix of hi.
            let dh = digit(h[k])?;
            if dh > 0 {
                Some(format!("{lo}{}", ch(dh / 2)))
            } else if k + 1 < h.len() {
                Some(hi[..=k].to_owned())
            } else {
                None
            }
        }
    }
}

/// Fresh, evenly spaced keys for `n` items, for when `between` runs out.
pub(crate) fn rebalance(n: usize) -> Vec<String> {
    let digits = |mut x: u128| {
        let mut d = 1;
        while x >= 62 {
            x /= 62;
            d += 1;
        }
        d
    };
    let n = n as u128;
    let len = digits(64 * (n + 1)).max(6);
    let span = 62u128.pow(len);
    (0..n)
        .map(|i| {
            let mut value = (i + 1) * (span / (n + 1)) + ((i + 1) * (span % (n + 1))) / (n + 1);
            let mut key = vec![b'0'; len as usize];
            for slot in key.iter_mut().rev() {
                *slot = ALPHABET[(value % 62) as usize];
                value /= 62;
            }
            String::from_utf8(key).unwrap_or_default()
        })
        .collect()
}

/// Where each item of a desired order lands against an existing sorted list
/// matched by key: which existing item it is, and the order key to write when
/// it is new or has to move. Items in the longest already-ordered run keep
/// their keys, so a reorder moves as few items as it can.
pub(crate) struct Placement {
    pub existing: Option<usize>,
    pub key: Option<String>,
}

pub(crate) fn place(desired: &[&str], existing: &[(&str, &str)]) -> Vec<Placement> {
    let mut by_key: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for (i, (key, _)) in existing.iter().enumerate() {
        by_key.entry(key).or_default().push_back(i);
    }
    let matched: Vec<Option<usize>> = desired
        .iter()
        .map(|key| by_key.get_mut(key).and_then(VecDeque::pop_front))
        .collect();
    let keep = longest_increasing(&matched);

    let fixed = |i: usize| -> Option<&str> {
        keep.contains(&i)
            .then(|| matched[i].map(|m| existing[m].1))
            .flatten()
    };
    let mut keys: Vec<Option<String>> = vec![None; desired.len()];
    let mut ok = true;
    let mut i = 0;
    let mut prev: Option<&str> = None;
    while i < desired.len() && ok {
        if let Some(key) = fixed(i) {
            prev = Some(key);
            i += 1;
            continue;
        }
        let end = (i..desired.len())
            .find(|&j| fixed(j).is_some())
            .unwrap_or(desired.len());
        let next = (end < desired.len()).then(|| fixed(end)).flatten();
        match run_keys(prev, next, end - i) {
            Some(run) => {
                for (slot, key) in keys[i..end].iter_mut().zip(run) {
                    *slot = Some(key);
                }
            }
            None => ok = false,
        }
        prev = next;
        i = end + 1;
    }
    if !ok {
        let fresh = rebalance(desired.len());
        return matched
            .into_iter()
            .zip(fresh)
            .map(|(existing_index, key)| Placement {
                key: (existing_index.map(|m| existing[m].1) != Some(key.as_str())).then_some(key),
                existing: existing_index,
            })
            .collect();
    }
    matched
        .into_iter()
        .zip(keys)
        .map(|(existing, key)| Placement { existing, key })
        .collect()
}

/// `count` increasing keys strictly between `lo` and `hi`. A long run shares
/// one prefix with evenly spaced fixed-width suffixes, so appending a large
/// batch doesn't grow keys by a character every few dozen items.
fn run_keys(lo: Option<&str>, hi: Option<&str>, count: usize) -> Option<Vec<String>> {
    let fits = |k: &str| {
        k.len() <= MAX_ORDER_KEY && lo.is_none_or(|lo| lo < k) && hi.is_none_or(|hi| k < hi)
    };
    let base = between(lo, hi)?;
    if count > 1 {
        let spread: Vec<String> = rebalance(count)
            .into_iter()
            .map(|suffix| format!("{base}{suffix}"))
            .collect();
        if spread.iter().all(|k| fits(k)) {
            return Some(spread);
        }
    }
    let mut out = Vec::with_capacity(count);
    let mut prev = lo.map(str::to_owned);
    for _ in 0..count {
        let key = between(prev.as_deref(), hi).filter(|k| fits(k))?;
        prev = Some(key.clone());
        out.push(key);
    }
    Some(out)
}

/// Positions (into `seq`) of a longest strictly increasing run of the matched
/// indexes; unmatched positions never belong to it.
fn longest_increasing(seq: &[Option<usize>]) -> BTreeSet<usize> {
    let mut tails: Vec<usize> = Vec::new();
    let mut parent: Vec<Option<usize>> = vec![None; seq.len()];
    for (pos, value) in seq.iter().enumerate() {
        let Some(value) = value else { continue };
        let at = tails.partition_point(|&t| seq[t].is_some_and(|v| v < *value));
        parent[pos] = at.checked_sub(1).map(|p| tails[p]);
        if at == tails.len() {
            tails.push(pos);
        } else {
            tails[at] = pos;
        }
    }
    let mut out = BTreeSet::new();
    let mut cursor = tails.last().copied();
    while let Some(pos) = cursor {
        out.insert(pos);
        cursor = parent[pos];
    }
    out
}

// ---- `playlists` state -----------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PlaylistMeta {
    pub title: String,
    pub description: String,
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct EntryContent {
    pub deleted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<TrackDescriptor>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct EntryRecord {
    pub content: Option<Reg<EntryContent>>,
    pub order_key: Option<Reg<String>>,
    /// This device's key for the track when it differs from `track_key`
    /// (a local file found by its tags). Never replicated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct PlaylistRecord {
    pub meta: Option<Reg<PlaylistMeta>>,
    #[serde(default)]
    pub entries: BTreeMap<String, EntryRecord>,
}

impl PlaylistRecord {
    pub(crate) fn live_meta(&self) -> Option<&PlaylistMeta> {
        self.meta.as_ref().map(|r| &r.value).filter(|m| !m.deleted)
    }

    pub(crate) fn is_tombstoned(&self) -> bool {
        self.meta.as_ref().is_some_and(|r| r.value.deleted)
    }

    /// Applies `op`; `true` when a register changed.
    pub(crate) fn apply(&mut self, op: &PlaylistOp, stamp: &Stamp) -> bool {
        match op {
            PlaylistOp::Create {
                title, description, ..
            }
            | PlaylistOp::Update {
                title, description, ..
            } => write(
                &mut self.meta,
                stamp,
                PlaylistMeta {
                    title: title.clone(),
                    description: description.clone(),
                    deleted: false,
                },
            ),
            PlaylistOp::Delete { .. } => write(
                &mut self.meta,
                stamp,
                PlaylistMeta {
                    title: String::new(),
                    description: String::new(),
                    deleted: true,
                },
            ),
            PlaylistOp::EntryPut {
                entry_id,
                track,
                order_key,
                ..
            } => {
                let entry = self.entries.entry(entry_id.clone()).or_default();
                let before = entry.content.as_ref().and_then(|r| r.value.track.clone());
                let content = write(
                    &mut entry.content,
                    stamp,
                    EntryContent {
                        deleted: false,
                        track: Some(track.clone()),
                    },
                );
                if content
                    && before
                        .is_none_or(|b| b.source != track.source || b.track_key != track.track_key)
                {
                    entry.local_key = None;
                }
                let order = write(&mut entry.order_key, stamp, order_key.clone());
                content || order
            }
            PlaylistOp::EntryMove {
                entry_id,
                order_key,
                ..
            } => write(
                &mut self.entries.entry(entry_id.clone()).or_default().order_key,
                stamp,
                order_key.clone(),
            ),
            PlaylistOp::EntryDelete { entry_id, .. } => write(
                &mut self.entries.entry(entry_id.clone()).or_default().content,
                stamp,
                EntryContent {
                    deleted: true,
                    track: None,
                },
            ),
        }
    }

    /// Live entries sorted by `(order_key, entry_id)`.
    pub(crate) fn live_entries(&self) -> Vec<LiveEntry<'_>> {
        let mut out: Vec<LiveEntry<'_>> = self
            .entries
            .iter()
            .filter_map(|(entry_id, record)| {
                let content = &record.content.as_ref()?.value;
                let track = content.track.as_ref().filter(|_| !content.deleted)?;
                Some(LiveEntry {
                    entry_id,
                    order_key: &record.order_key.as_ref()?.value,
                    key: record.local_key.as_deref().unwrap_or(&track.track_key),
                })
            })
            .collect();
        out.sort_by(|a, b| (a.order_key, a.entry_id).cmp(&(b.order_key, b.entry_id)));
        out
    }
}

pub(crate) struct LiveEntry<'a> {
    pub entry_id: &'a str,
    pub order_key: &'a str,
    /// The key this device stores in the playlist for the entry.
    pub key: &'a str,
}

/// One local playlist as the library holds it.
pub(crate) struct LocalPlaylist {
    pub id: String,
    pub name: String,
    pub tracks: Vec<TrackDescriptor>,
}

/// The ops that bring `records` to the local playlists. A playlist the state
/// knows and the library no longer has is deleted; one the state has
/// tombstoned is left for the reconcile to remove, never re-created.
pub(crate) fn diff_playlists(
    local: &[LocalPlaylist],
    records: &BTreeMap<String, PlaylistRecord>,
    now_ms: i64,
) -> Vec<PlaylistOp> {
    let mut ops = Vec::new();
    let empty = PlaylistRecord::default();
    for playlist in local.iter().filter(|p| is_uuid(&p.id)) {
        let record = records.get(&playlist.id).unwrap_or(&empty);
        if record.is_tombstoned() {
            continue;
        }
        let title = clip(&playlist.name, 1024);
        match record.live_meta() {
            None => ops.push(PlaylistOp::Create {
                playlist_id: playlist.id.clone(),
                title,
                description: String::new(),
            }),
            Some(meta) if meta.title != title => ops.push(PlaylistOp::Update {
                playlist_id: playlist.id.clone(),
                title,
                description: meta.description.clone(),
            }),
            Some(_) => {}
        }
        diff_entries(&playlist.id, &playlist.tracks, record, now_ms, &mut ops);
    }
    let present: BTreeSet<&str> = local.iter().map(|p| p.id.as_str()).collect();
    for (id, record) in records {
        if record.live_meta().is_some() && !present.contains(id.as_str()) {
            ops.push(PlaylistOp::Delete {
                playlist_id: id.clone(),
            });
        }
    }
    ops
}

fn diff_entries(
    playlist_id: &str,
    tracks: &[TrackDescriptor],
    record: &PlaylistRecord,
    now_ms: i64,
    ops: &mut Vec<PlaylistOp>,
) {
    let live = record.live_entries();
    let desired: Vec<&str> = tracks.iter().map(|t| t.track_key.as_str()).collect();
    let existing: Vec<(&str, &str)> = live.iter().map(|e| (e.key, e.order_key)).collect();
    let placements = place(&desired, &existing);
    let kept: BTreeSet<usize> = placements.iter().filter_map(|p| p.existing).collect();
    for (i, entry) in live.iter().enumerate() {
        if !kept.contains(&i) {
            ops.push(PlaylistOp::EntryDelete {
                playlist_id: playlist_id.to_owned(),
                entry_id: entry.entry_id.to_owned(),
            });
        }
    }
    for (placement, track) in placements.into_iter().zip(tracks) {
        match (placement.existing, placement.key) {
            (Some(i), Some(order_key)) => ops.push(PlaylistOp::EntryMove {
                playlist_id: playlist_id.to_owned(),
                entry_id: live[i].entry_id.to_owned(),
                order_key,
            }),
            (None, Some(order_key)) => ops.push(PlaylistOp::EntryPut {
                playlist_id: playlist_id.to_owned(),
                entry_id: uuid::Uuid::new_v4().to_string(),
                track: track.clone().clamped(),
                order_key,
                added_at_ms: now_ms.clamp(0, MAX_ADDED_AT_MS),
            }),
            (_, None) => {}
        }
    }
}

fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

// ---- `playlist_folders` state ---------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct FolderMeta {
    pub name: String,
    pub parent_id: Option<String>,
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Membership {
    Folder { folder_id: String },
    Root,
    Removed,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct FolderRecord {
    pub meta: Option<Reg<FolderMeta>>,
    pub order_key: Option<Reg<String>>,
}

impl FolderRecord {
    pub(crate) fn is_live(&self) -> bool {
        self.meta.as_ref().is_some_and(|m| !m.value.deleted) && self.order_key.is_some()
    }

    pub(crate) fn is_tombstoned(&self) -> bool {
        self.meta.as_ref().is_some_and(|m| m.value.deleted)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct MemberRecord {
    pub folder: Option<Reg<Membership>>,
    pub order_key: Option<Reg<String>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FolderState {
    pub folders: BTreeMap<String, FolderRecord>,
    pub members: BTreeMap<String, MemberRecord>,
}

impl FolderState {
    pub(crate) fn apply(&mut self, op: &FolderOp, stamp: &Stamp) -> bool {
        match op {
            FolderOp::Create {
                folder_id,
                name,
                parent_id,
                order_key,
            } => {
                let folder = self.folders.entry(folder_id.clone()).or_default();
                let meta = write(
                    &mut folder.meta,
                    stamp,
                    FolderMeta {
                        name: name.clone(),
                        parent_id: parent_id.clone(),
                        deleted: false,
                    },
                );
                let order = write(&mut folder.order_key, stamp, order_key.clone());
                meta || order
            }
            FolderOp::Update {
                folder_id,
                name,
                parent_id,
            } => write(
                &mut self.folders.entry(folder_id.clone()).or_default().meta,
                stamp,
                FolderMeta {
                    name: name.clone(),
                    parent_id: parent_id.clone(),
                    deleted: false,
                },
            ),
            FolderOp::Move {
                folder_id,
                order_key,
            } => write(
                &mut self.folders.entry(folder_id.clone()).or_default().order_key,
                stamp,
                order_key.clone(),
            ),
            FolderOp::Delete { folder_id } => write(
                &mut self.folders.entry(folder_id.clone()).or_default().meta,
                stamp,
                FolderMeta {
                    name: String::new(),
                    parent_id: None,
                    deleted: true,
                },
            ),
            FolderOp::PlaylistSet {
                playlist_id,
                folder_id,
                order_key,
            } => {
                let member = self.members.entry(playlist_id.clone()).or_default();
                let target = match folder_id {
                    Some(folder_id) => Membership::Folder {
                        folder_id: folder_id.clone(),
                    },
                    None => Membership::Root,
                };
                let folder = write(&mut member.folder, stamp, target);
                let order = write(&mut member.order_key, stamp, order_key.clone());
                folder || order
            }
            FolderOp::PlaylistMove {
                playlist_id,
                order_key,
            } => write(
                &mut self
                    .members
                    .entry(playlist_id.clone())
                    .or_default()
                    .order_key,
                stamp,
                order_key.clone(),
            ),
            FolderOp::PlaylistRemove { playlist_id } => write(
                &mut self.members.entry(playlist_id.clone()).or_default().folder,
                stamp,
                Membership::Removed,
            ),
        }
    }

    /// The live folder a playlist displays in, or `None` for the root.
    pub(crate) fn container(&self, playlist_id: &str) -> Option<&str> {
        match &self.members.get(playlist_id)?.folder.as_ref()?.value {
            Membership::Folder { folder_id }
                if self
                    .folders
                    .get(folder_id)
                    .is_some_and(FolderRecord::is_live) =>
            {
                Some(folder_id)
            }
            _ => None,
        }
    }

    /// Playlists in `folder_id`, sorted by `(order_key, playlist_id)` with
    /// keyless ones last.
    pub(crate) fn members_of(&self, folder_id: &str) -> Vec<(&str, Option<&str>)> {
        let mut out: Vec<(&str, Option<&str>)> = self
            .members
            .iter()
            .filter(|(id, _)| self.container(id) == Some(folder_id))
            .map(|(id, m)| (id.as_str(), m.order_key.as_ref().map(|r| r.value.as_str())))
            .collect();
        out.sort_by(|a, b| match (a.1, b.1) {
            (Some(x), Some(y)) => (x, a.0).cmp(&(y, b.0)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.0.cmp(b.0),
        });
        out
    }

    /// Live folders sorted by `(order_key, folder_id)`.
    pub(crate) fn live_folders(&self) -> Vec<(&str, &FolderMeta)> {
        let mut out: Vec<(&str, &str, &FolderMeta)> = self
            .folders
            .iter()
            .filter(|(_, f)| f.is_live())
            .filter_map(|(id, f)| {
                Some((
                    f.order_key.as_ref()?.value.as_str(),
                    id.as_str(),
                    &f.meta.as_ref()?.value,
                ))
            })
            .collect();
        out.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        out.into_iter().map(|(_, id, meta)| (id, meta)).collect()
    }
}

/// One local folder as the library holds it, its playlists in order.
pub(crate) struct LocalFolder {
    pub id: String,
    pub name: String,
    pub playlist_ids: Vec<String>,
}

/// The ops that bring the folder state to the local folders. Only playlists
/// in `synced` (the ones the `playlists` namespace carries) get a membership.
pub(crate) fn diff_folders(
    local: &[LocalFolder],
    synced: &BTreeSet<String>,
    state: &FolderState,
) -> Vec<FolderOp> {
    let mut ops = Vec::new();
    let mut last_key: Option<String> = state
        .folders
        .values()
        .filter_map(|f| f.order_key.as_ref().map(|r| r.value.clone()))
        .max();
    let local_folders: Vec<&LocalFolder> = local.iter().filter(|f| is_uuid(&f.id)).collect();
    let present: BTreeSet<&str> = local_folders.iter().map(|f| f.id.as_str()).collect();

    for folder in &local_folders {
        let record = state.folders.get(&folder.id);
        let name = clip(folder.name.trim(), 512);
        let name = if name.is_empty() {
            "Folder".to_owned()
        } else {
            name
        };
        match record {
            Some(r) if r.is_tombstoned() => continue,
            Some(r) if r.is_live() => {
                if let Some(meta) = r.meta.as_ref().map(|m| &m.value)
                    && meta.name != name
                {
                    ops.push(FolderOp::Update {
                        folder_id: folder.id.clone(),
                        name,
                        parent_id: meta.parent_id.clone(),
                    });
                }
            }
            _ => {
                let Some(order_key) = between(last_key.as_deref(), None) else {
                    continue;
                };
                last_key = Some(order_key.clone());
                ops.push(FolderOp::Create {
                    folder_id: folder.id.clone(),
                    name,
                    parent_id: None,
                    order_key,
                });
            }
        }
    }
    for (id, record) in &state.folders {
        if record.is_live() && !present.contains(id.as_str()) {
            ops.push(FolderOp::Delete {
                folder_id: id.clone(),
            });
        }
    }

    // Each synced playlist sits in its first local folder, else the root.
    let mut desired: BTreeMap<&str, &str> = BTreeMap::new();
    for folder in &local_folders {
        for playlist in folder.playlist_ids.iter().filter(|p| synced.contains(*p)) {
            desired.entry(playlist).or_insert(&folder.id);
        }
    }
    for folder in &local_folders {
        if state
            .folders
            .get(&folder.id)
            .is_some_and(FolderRecord::is_tombstoned)
        {
            continue;
        }
        let mut seen = BTreeSet::new();
        let wanted: Vec<&str> = folder
            .playlist_ids
            .iter()
            .map(String::as_str)
            .filter(|p| desired.get(p) == Some(&folder.id.as_str()) && seen.insert(*p))
            .collect();
        let current = state.members_of(&folder.id);
        let keyed: Vec<(&str, &str)> = current
            .iter()
            .filter_map(|(id, key)| Some((*id, (*key)?)))
            .collect();
        for (placement, playlist_id) in place(&wanted, &keyed).into_iter().zip(&wanted) {
            match (placement.existing, placement.key) {
                (Some(_), Some(order_key)) => ops.push(FolderOp::PlaylistMove {
                    playlist_id: (*playlist_id).to_owned(),
                    order_key,
                }),
                (None, Some(order_key)) => ops.push(FolderOp::PlaylistSet {
                    playlist_id: (*playlist_id).to_owned(),
                    folder_id: Some(folder.id.clone()),
                    order_key,
                }),
                (_, None) => {}
            }
        }
    }
    for playlist in synced {
        if desired.contains_key(playlist.as_str()) {
            continue;
        }
        if let Some(folder) = state.container(playlist)
            && present.contains(folder)
        {
            ops.push(FolderOp::PlaylistRemove {
                playlist_id: playlist.clone(),
            });
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: &str = "7b0f0a2e-4a51-4f53-9a1a-3d5f6c2b9e10";
    const E: &str = "b6d4f8e2-6d9a-4a83-9a4d-0f8a3c1e2b71";
    const F: &str = "a1e6f3c4-8c1e-4c0b-9b0a-5f1e2d3c4b5a";

    fn stamp(hlc_ms: i64, device_id: &str, client_seq: u64) -> Stamp {
        Stamp {
            hlc_ms,
            device_id: device_id.into(),
            client_seq,
        }
    }

    fn track(key: &str) -> TrackDescriptor {
        TrackDescriptor {
            source: "local".into(),
            track_key: key.into(),
            title: Some(key.to_uppercase()),
            artist: None,
            album: None,
            duration_ms: Some(1000),
        }
    }

    fn apply_all(record: &mut PlaylistRecord, ops: &[PlaylistOp], device: &str, from: i64) {
        for (i, op) in ops.iter().enumerate() {
            record.apply(op, &stamp(from + i as i64, device, i as u64 + 1));
        }
    }

    fn keys(record: &PlaylistRecord) -> Vec<String> {
        record
            .live_entries()
            .iter()
            .map(|e| e.key.to_owned())
            .collect()
    }

    #[test]
    fn aad_uses_the_namespace_or_kind() {
        assert_eq!(aad(NS_PLAYLISTS), b"kopuzer-sync-v1:playlists");
        assert_eq!(
            aad("queue-handoff-v1:desktop-1"),
            b"kopuzer-sync-v1:queue-handoff-v1:desktop-1"
        );
    }

    #[test]
    fn decodes_the_spec_example_and_round_trips() {
        let json = r#"{
          "v": 1, "type": "playlist.entry.put", "hlc_ms": 1760000000200,
          "device_id": "desktop-1",
          "playlist_id": "7b0f0a2e-4a51-4f53-9a1a-3d5f6c2b9e10",
          "entry_id": "b6d4f8e2-6d9a-4a83-9a4d-0f8a3c1e2b71",
          "track": { "source": "jellyfin", "track_key": "2f9c8f5a7c4a4c1e",
                     "title": "Example Song", "artist": "Example Artist",
                     "album": "Example Album", "duration_ms": 245000 },
          "order_key": "V", "added_at_ms": 1760000000200, "future": true
        }"#;
        let at = stamp(1_760_000_000_200, "desktop-1", 9);
        let op = decode_playlist_op(json.as_bytes(), &at).expect("valid op");
        assert!(matches!(&op, PlaylistOp::EntryPut { order_key, .. } if order_key == "V"));
        let encoded = encode(op.clone(), at.hlc_ms, "desktop-1").unwrap();
        assert_eq!(decode_playlist_op(encoded.as_bytes(), &at), Some(op));
    }

    #[test]
    fn rejects_unknown_versions_mismatches_and_bad_fields() {
        let at = stamp(5, "phone-1", 1);
        let delete = |v: u64, hlc: i64, device: &str, id: &str| {
            format!(
                r#"{{"v":{v},"type":"playlist.delete","hlc_ms":{hlc},"device_id":"{device}","playlist_id":"{id}"}}"#
            )
        };
        assert!(decode_playlist_op(delete(1, 5, "phone-1", P).as_bytes(), &at).is_some());
        assert!(decode_playlist_op(delete(2, 5, "phone-1", P).as_bytes(), &at).is_none());
        assert!(decode_playlist_op(delete(1, 6, "phone-1", P).as_bytes(), &at).is_none());
        assert!(decode_playlist_op(delete(1, 5, "phone-2", P).as_bytes(), &at).is_none());
        let upper = P.to_uppercase();
        assert!(decode_playlist_op(delete(1, 5, "phone-1", &upper).as_bytes(), &at).is_none());
        let float = r#"{"v":1,"type":"playlist.delete","hlc_ms":5.0,"device_id":"phone-1","playlist_id":"7b0f0a2e-4a51-4f53-9a1a-3d5f6c2b9e10"}"#;
        assert!(decode_playlist_op(float.as_bytes(), &at).is_none());
        let unknown = r#"{"v":1,"type":"playlist.merge","hlc_ms":5,"device_id":"phone-1","playlist_id":"7b0f0a2e-4a51-4f53-9a1a-3d5f6c2b9e10"}"#;
        assert!(decode_playlist_op(unknown.as_bytes(), &at).is_none());
    }

    #[test]
    fn between_follows_the_contract() {
        assert_eq!(between(None, None).as_deref(), Some("V"));
        assert_eq!(between(Some("V"), None).as_deref(), Some("W"));
        assert_eq!(between(Some("z"), None).as_deref(), Some("zV"));
        assert_eq!(between(None, Some("V")).as_deref(), Some("U"));
        assert_eq!(between(None, Some("01")).as_deref(), Some("00"));
        assert_eq!(between(None, Some("00")).as_deref(), Some("0"));
        assert_eq!(between(None, Some("0")), None);
        assert_eq!(between(Some("V"), Some("X")).as_deref(), Some("W"));
        assert_eq!(between(Some("V"), Some("W")).as_deref(), Some("VV"));
        assert_eq!(between(Some("V"), Some("VV")).as_deref(), Some("VF"));
        assert_eq!(between(Some("V"), Some("V0")), None);
        assert_eq!(between(Some("V"), Some("V01")).as_deref(), Some("V0"));
        assert_eq!(between(Some("W"), Some("V")), None);
        for (lo, hi) in [("V", "W"), ("a", "b"), ("Vz", "W"), ("1", "10V")] {
            let mid = between(Some(lo), Some(hi)).unwrap();
            assert!(
                lo < mid.as_str() && mid.as_str() < hi,
                "{lo} < {mid} < {hi}"
            );
        }
    }

    #[test]
    fn rebalance_spreads_fixed_width_increasing_keys() {
        let keys = rebalance(5);
        assert_eq!(keys.len(), 5);
        assert!(keys.iter().all(|k| k.len() == 6 && is_order_key(k)));
        assert!(keys.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn registers_converge_regardless_of_order() {
        let put = PlaylistOp::EntryPut {
            playlist_id: P.into(),
            entry_id: E.into(),
            track: track("a"),
            order_key: "V".into(),
            added_at_ms: 0,
        };
        let move_w = PlaylistOp::EntryMove {
            playlist_id: P.into(),
            entry_id: E.into(),
            order_key: "W".into(),
        };
        let move_x = PlaylistOp::EntryMove {
            playlist_id: P.into(),
            entry_id: E.into(),
            order_key: "X".into(),
        };
        let delete = PlaylistOp::EntryDelete {
            playlist_id: P.into(),
            entry_id: E.into(),
        };
        let ops = [
            (put, stamp(200, "desktop-1", 1)),
            (move_w, stamp(300, "desktop-1", 2)),
            (move_x, stamp(350, "phone-1", 1)),
            (delete, stamp(250, "phone-1", 2)),
        ];
        let mut forward = PlaylistRecord::default();
        for (op, at) in &ops {
            forward.apply(op, at);
        }
        let mut backward = PlaylistRecord::default();
        for (op, at) in ops.iter().rev() {
            backward.apply(op, at);
        }
        assert_eq!(forward, backward);
        let entry = &forward.entries[E];
        assert_eq!(entry.order_key.as_ref().unwrap().value, "X");
        assert!(entry.content.as_ref().unwrap().value.deleted);
        // Replaying is a no-op.
        assert!(!forward.apply(&ops[0].0, &ops[0].1));
    }

    #[test]
    fn delete_tombstone_beats_older_updates_and_yields_to_newer() {
        let mut record = PlaylistRecord::default();
        let create = |t: &str| PlaylistOp::Update {
            playlist_id: P.into(),
            title: t.into(),
            description: String::new(),
        };
        record.apply(
            &PlaylistOp::Delete {
                playlist_id: P.into(),
            },
            &stamp(10, "a", 1),
        );
        record.apply(&create("old"), &stamp(5, "b", 1));
        assert!(record.is_tombstoned());
        record.apply(&create("new"), &stamp(20, "b", 2));
        assert_eq!(record.live_meta().unwrap().title, "new");
    }

    #[test]
    fn diff_round_trips_adds_moves_and_removes() {
        let local = |keys: &[&str]| LocalPlaylist {
            id: P.into(),
            name: "Late Night".into(),
            tracks: keys.iter().map(|k| track(k)).collect(),
        };
        let mut records = BTreeMap::new();
        let first = diff_playlists(&[local(&["a", "b", "c"])], &records, 1);
        assert!(matches!(first[0], PlaylistOp::Create { .. }));
        let mut record = PlaylistRecord::default();
        apply_all(&mut record, &first, "desktop-1", 100);
        assert_eq!(keys(&record), ["a", "b", "c"]);
        records.insert(P.to_owned(), record.clone());

        assert!(diff_playlists(&[local(&["a", "b", "c"])], &records, 2).is_empty());

        let reorder = diff_playlists(&[local(&["c", "a", "d"])], &records, 3);
        assert_eq!(
            reorder
                .iter()
                .filter(|op| matches!(op, PlaylistOp::EntryMove { .. }))
                .count(),
            1,
            "only the moved entry gets a new key: {reorder:?}"
        );
        apply_all(&mut record, &reorder, "desktop-1", 200);
        assert_eq!(keys(&record), ["c", "a", "d"]);
        records.insert(P.to_owned(), record);

        let gone = diff_playlists(&[], &records, 4);
        assert_eq!(
            gone,
            vec![PlaylistOp::Delete {
                playlist_id: P.into()
            }]
        );
    }

    #[test]
    fn duplicate_tracks_keep_distinct_entries() {
        let local = LocalPlaylist {
            id: P.into(),
            name: "Dupes".into(),
            tracks: vec![track("a"), track("a"), track("b")],
        };
        let mut record = PlaylistRecord::default();
        apply_all(
            &mut record,
            &diff_playlists(&[local], &BTreeMap::new(), 1),
            "d",
            1,
        );
        assert_eq!(keys(&record), ["a", "a", "b"]);
    }

    #[test]
    fn folders_follow_local_membership() {
        let synced: BTreeSet<String> = [P.to_owned()].into();
        let local = vec![LocalFolder {
            id: F.into(),
            name: "Workout".into(),
            playlist_ids: vec![P.into()],
        }];
        let mut state = FolderState::default();
        let ops = diff_folders(&local, &synced, &state);
        for (i, op) in ops.iter().enumerate() {
            state.apply(op, &stamp(10 + i as i64, "d", i as u64 + 1));
        }
        assert_eq!(state.container(P), Some(F));
        assert_eq!(state.live_folders()[0].1.name, "Workout");
        assert!(diff_folders(&local, &synced, &state).is_empty());

        let out = vec![LocalFolder {
            id: F.into(),
            name: "Gym".into(),
            playlist_ids: Vec::new(),
        }];
        let ops = diff_folders(&out, &synced, &state);
        assert!(ops.contains(&FolderOp::PlaylistRemove {
            playlist_id: P.into()
        }));
        assert!(
            ops.iter()
                .any(|op| matches!(op, FolderOp::Update { name, .. } if name == "Gym"))
        );
        for (i, op) in ops.iter().enumerate() {
            state.apply(op, &stamp(50 + i as i64, "d", 10 + i as u64));
        }
        assert_eq!(state.container(P), None);

        let ops = diff_folders(&[], &synced, &state);
        assert_eq!(
            ops,
            vec![FolderOp::Delete {
                folder_id: F.into()
            }]
        );
    }

    #[test]
    fn membership_to_a_deleted_folder_shows_at_root() {
        let mut state = FolderState::default();
        state.apply(
            &FolderOp::Create {
                folder_id: F.into(),
                name: "Workout".into(),
                parent_id: None,
                order_key: "V".into(),
            },
            &stamp(1, "a", 1),
        );
        state.apply(
            &FolderOp::PlaylistSet {
                playlist_id: P.into(),
                folder_id: Some(F.into()),
                order_key: "V".into(),
            },
            &stamp(2, "a", 2),
        );
        assert_eq!(state.container(P), Some(F));
        state.apply(
            &FolderOp::Delete {
                folder_id: F.into(),
            },
            &stamp(3, "b", 1),
        );
        assert_eq!(state.container(P), None);
        // An older update can't resurrect it.
        state.apply(
            &FolderOp::Update {
                folder_id: F.into(),
                name: "Old".into(),
                parent_id: None,
            },
            &stamp(2, "c", 1),
        );
        assert!(state.live_folders().is_empty());
    }
}
