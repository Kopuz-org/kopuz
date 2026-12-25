use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use tokio::sync::Notify;

use super::{Lyrics, LyricsFetch};

const LYRICS_CACHE_CAPACITY: usize = 256;

static LYRICS_CACHE: OnceLock<Mutex<LyricsCache>> = OnceLock::new();
static LYRICS_INFLIGHT: OnceLock<Mutex<HashMap<String, Arc<InflightSlot>>>> = OnceLock::new();

pub(super) struct LyricsCache {
    entries: HashMap<String, Option<Lyrics>>,
    order: VecDeque<String>,
    capacity: usize,
}

pub(super) struct InflightSlot {
    notify: Notify,
    result: Mutex<Option<(Option<Lyrics>, bool)>>,
}

impl InflightSlot {
    fn new() -> Self {
        Self {
            notify: Notify::new(),
            result: Mutex::new(None),
        }
    }

    pub(super) fn finish(&self, lyrics: Option<Lyrics>, conclusive: bool) {
        if let Ok(mut guard) = self.result.lock() {
            *guard = Some((lyrics, conclusive));
        }
        self.notify.notify_waiters();
    }

    pub(super) async fn wait(&self, timeout: std::time::Duration) -> Option<LyricsFetch> {
        let notified = self.notify.notified();
        if let Ok(guard) = self.result.lock()
            && let Some((lyrics, conclusive)) = guard.as_ref()
        {
            return Some(LyricsFetch {
                lyrics: lyrics.clone(),
                conclusive: *conclusive,
            });
        }
        tokio::time::timeout(timeout, notified).await.ok()?;
        let guard = self.result.lock().ok()?;
        guard.as_ref().map(|(lyrics, conclusive)| LyricsFetch {
            lyrics: lyrics.clone(),
            conclusive: *conclusive,
        })
    }
}

pub(super) enum InflightEntry {
    Leader(LyricsInflightGuard),
    Waiter(Arc<InflightSlot>),
}

pub(super) struct LyricsInflightGuard {
    key: String,
    slot: Arc<InflightSlot>,
}

impl LyricsInflightGuard {
    pub(super) fn finish(&self, lyrics: Option<Lyrics>, conclusive: bool) {
        self.slot.finish(lyrics, conclusive);
    }
}

impl Drop for LyricsInflightGuard {
    fn drop(&mut self) {
        if let Ok(mut inflight) = lyrics_inflight().lock()
            && inflight
                .get(&self.key)
                .is_some_and(|existing| Arc::ptr_eq(existing, &self.slot))
        {
            inflight.remove(&self.key);
        }
        // Wake any waiter even if the leader panicked or dropped early without calling finish.
        self.slot.notify.notify_waiters();
    }
}

impl LyricsCache {
    fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            capacity,
        }
    }

    pub(super) fn get_cloned(&mut self, key: &str) -> Option<Option<Lyrics>> {
        let value = self.entries.get(key).cloned()?;
        self.touch(key);
        Some(value)
    }

    pub(super) fn put(&mut self, key: String, value: Option<Lyrics>) {
        if self.entries.contains_key(&key) {
            self.entries.insert(key.clone(), value);
            self.touch(&key);
            return;
        }

        if self.entries.len() >= self.capacity {
            while let Some(oldest) = self.order.pop_front() {
                if self.entries.remove(&oldest).is_some() {
                    break;
                }
            }
        }

        self.order.push_back(key.clone());
        self.entries.insert(key, value);
    }

    fn touch(&mut self, key: &str) {
        if let Some(pos) = self.order.iter().position(|existing| existing == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.to_string());
    }
}

/// Hold an answer for this process. Surviving a restart is the daemon's job:
/// it owns the library the words are written to.
pub(super) fn remember_lyrics(cache_key: &str, value: &Option<Lyrics>) {
    if let Ok(mut cache) = lyrics_cache().lock() {
        cache.put(cache_key.to_string(), value.clone());
    }
}

/// Seed the in-memory cache from whatever the caller persisted.
pub fn prime(cache_key: &str, value: Option<Lyrics>) {
    if let Ok(mut cache) = lyrics_cache().lock() {
        cache.put(cache_key.to_string(), value);
    }
}

pub(super) fn lyrics_cache() -> &'static Mutex<LyricsCache> {
    LYRICS_CACHE.get_or_init(|| Mutex::new(LyricsCache::new(LYRICS_CACHE_CAPACITY)))
}

fn lyrics_inflight() -> &'static Mutex<HashMap<String, Arc<InflightSlot>>> {
    LYRICS_INFLIGHT.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn begin_or_join_lyrics_fetch(key: &str) -> InflightEntry {
    let Ok(mut inflight) = lyrics_inflight().lock() else {
        let slot = Arc::new(InflightSlot::new());
        return InflightEntry::Leader(LyricsInflightGuard {
            key: key.to_string(),
            slot,
        });
    };

    if let Some(existing) = inflight.get(key) {
        InflightEntry::Waiter(Arc::clone(existing))
    } else {
        let slot = Arc::new(InflightSlot::new());
        inflight.insert(key.to_string(), Arc::clone(&slot));
        InflightEntry::Leader(LyricsInflightGuard {
            key: key.to_string(),
            slot,
        })
    }
}
