//! The offline playback cache: songs from sources across the internet, kept from their own stream and evicted least recently played first past the cap.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use api::ApiError;
use server::playback_ref::ResolvedStreamRef;
use server::stream::stream_buffer::{Captured, CompleteSink};
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, broadcast, watch};

type CacheKey = (String, String);

/// How long a prefetch may take before it is given up.
const PREFETCH_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// How many stored songs a slow listener of `landed` may miss before it is told it lagged.
const LANDED_BACKLOG: usize = 8;

/// Where the cache keeps its songs: the data dir's `offline-cache`, or `offline-cache-debug` in a debug build, as the database splits.
pub fn default_dir() -> PathBuf {
    let name = if cfg!(debug_assertions) {
        "offline-cache-debug"
    } else {
        "offline-cache"
    };
    #[cfg(target_os = "android")]
    {
        db::config_dir().join(name)
    }
    #[cfg(not(target_os = "android"))]
    {
        config::flavor::project_dirs()
            .map(|dirs| dirs.data_dir().join(name))
            .unwrap_or_else(|| std::env::temp_dir().join(format!("kopuz-{name}")))
    }
}

/// One song the cache holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedCopy {
    pub source: String,
    pub path: PathBuf,
    pub size: u64,
    pub content_type: String,
    pub cached_at: i64,
    pub last_played_at: i64,
}

impl CachedCopy {
    fn of(row: db::CachedTrackRow) -> (CacheKey, Self) {
        (
            (row.source.clone(), row.track_key),
            Self {
                source: row.source,
                path: PathBuf::from(row.path),
                size: row.size,
                content_type: row.content_type,
                cached_at: row.cached_at,
                last_played_at: row.last_played_at,
            },
        )
    }

    fn row(&self, track_key: &str) -> db::CachedTrackRow {
        db::CachedTrackRow {
            track_key: track_key.to_string(),
            source: self.source.clone(),
            path: self.path.to_string_lossy().into_owned(),
            size: self.size,
            content_type: self.content_type.clone(),
            cached_at: self.cached_at,
            last_played_at: self.last_played_at,
        }
    }
}

/// The next song to keep ahead of time, fetched at the stream quality the playing one used.
#[derive(Clone)]
pub struct PrefetchRequest {
    pub item_id: String,
    pub source_id: String,
    pub source: Option<server::source::ActiveSource>,
    pub quality: config::StreamQuality,
}

/// How a prefetch gets a song's whole file; tests stand in for the network.
#[async_trait::async_trait]
pub trait Fetch: Send + Sync {
    async fn fetch(&self, request: &PrefetchRequest) -> Result<Captured, String>;

    async fn fetch_cancellable(
        &self,
        request: &PrefetchRequest,
        _cancel: Arc<AtomicBool>,
    ) -> Result<Captured, String> {
        self.fetch(request).await
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Limits {
    enabled: bool,
    max_bytes: u64,
}

impl Limits {
    fn of(settings: &config::Settings) -> Self {
        Self {
            enabled: settings.library.offline_cache_enabled,
            max_bytes: settings.library.offline_cache_max_bytes,
        }
    }
}

struct ActivePrefetch {
    key: CacheKey,
    cancel: Arc<AtomicBool>,
    task: tokio::task::JoinHandle<()>,
}

struct Inner {
    /// `None` keeps nothing, as a session built without a home for its cache has.
    dir: Option<PathBuf>,
    db: Option<db::Db>,
    runtime: Option<tokio::runtime::Handle>,
    entries: RwLock<HashMap<CacheKey, CachedCopy>>,
    active_source: RwLock<Option<String>>,
    limits: RwLock<Limits>,
    /// Songs a stream or a prefetch is filling a copy of now, so none is fetched twice.
    filling: Mutex<HashSet<CacheKey>>,
    /// How many of those are the playing song's own stream, which a prefetch waits out.
    foreground: watch::Sender<usize>,
    prefetch: Mutex<Option<ActivePrefetch>>,
    fetcher: Arc<dyn Fetch>,
    /// Held across a row write and the map update that follows it.
    writer: tokio::sync::Mutex<()>,
    changed: Arc<Notify>,
    /// The item id of each song as it is stored.
    landed: broadcast::Sender<String>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            dir: None,
            db: None,
            runtime: None,
            entries: RwLock::default(),
            active_source: RwLock::default(),
            limits: RwLock::new(Limits::of(&config::Settings::default())),
            filling: Mutex::default(),
            foreground: watch::channel(0).0,
            prefetch: Mutex::default(),
            fetcher: Arc::new(StreamFetch),
            writer: tokio::sync::Mutex::default(),
            changed: Arc::default(),
            landed: broadcast::channel(LANDED_BACKLOG).0,
        }
    }
}

#[derive(Clone, Default)]
pub struct OfflineCache {
    inner: Arc<Inner>,
}

/// Keeps a song marked as filling until it is stored or given up.
struct Filling {
    cache: OfflineCache,
    key: CacheKey,
    foreground: bool,
}

impl Drop for Filling {
    fn drop(&mut self) {
        lock(&self.cache.inner.filling).remove(&self.key);
        if self.foreground {
            self.cache
                .inner
                .foreground
                .send_modify(|streams| *streams = streams.saturating_sub(1));
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn file_name(source_id: &str, item_id: &str, extension: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(source_id.as_bytes());
    hasher.update([0]);
    hasher.update(item_id.as_bytes());
    let mut name = String::with_capacity(72);
    for byte in hasher.finalize() {
        let _ = write!(name, "{byte:02x}");
    }
    name.push('.');
    name.push_str(extension);
    name
}

impl OfflineCache {
    /// The cache index as stored, less any song whose file is gone; strays in `dir` the index does not name are deleted.
    pub async fn load(
        db: &db::Db,
        dir: PathBuf,
        settings: &config::Settings,
    ) -> Result<Self, db::DbError> {
        Self::load_with(db, dir, settings, Arc::new(StreamFetch)).await
    }

    pub async fn load_with(
        db: &db::Db,
        dir: PathBuf,
        settings: &config::Settings,
        fetcher: Arc<dyn Fetch>,
    ) -> Result<Self, db::DbError> {
        let rows = db.offline_cache().await?;
        let dir_for_scan = dir.clone();
        let (entries, gone) = tokio::task::spawn_blocking(move || {
            let mut entries = HashMap::new();
            let mut gone = Vec::new();
            for row in rows {
                let (key, copy) = CachedCopy::of(row);
                match copy.path.is_file() {
                    true => {
                        entries.insert(key, copy);
                    }
                    false => gone.push(key),
                }
            }
            sweep_strays(&dir_for_scan, &entries);
            (entries, gone)
        })
        .await
        .unwrap_or_default();
        if !gone.is_empty() {
            db.remove_offline_cache_for(&gone).await?;
            tracing::info!(
                count = gone.len(),
                "forgot cached songs whose files are gone"
            );
        }
        let cache = Self {
            inner: Arc::new(Inner {
                dir: Some(dir),
                db: Some(db.clone()),
                runtime: tokio::runtime::Handle::try_current().ok(),
                entries: RwLock::new(entries),
                limits: RwLock::new(Limits::of(settings)),
                fetcher,
                ..Inner::default()
            }),
        };
        cache.evict().await;
        Ok(cache)
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, HashMap<CacheKey, CachedCopy>> {
        self.inner
            .entries
            .read()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, HashMap<CacheKey, CachedCopy>> {
        self.inner
            .entries
            .write()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set_active_source(&self, source: &str) {
        *self
            .inner
            .active_source
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Some(source.to_string());
    }

    fn active_source(&self) -> Option<String> {
        self.inner
            .active_source
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn resolve_key(
        entries: &HashMap<CacheKey, CachedCopy>,
        source: Option<&str>,
        item_id: &str,
    ) -> Option<CacheKey> {
        if let Some(src) = source {
            let key = (src.to_string(), item_id.to_string());
            return entries.contains_key(&key).then_some(key);
        }
        entries.keys().find(|(_, id)| id == item_id).cloned()
    }

    fn limits(&self) -> Limits {
        *self
            .inner
            .limits
            .read()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Signalled whenever a song joins or leaves the cache, for whoever re-announces the listings.
    pub fn changed(&self) -> Arc<Notify> {
        self.inner.changed.clone()
    }

    /// Told the item id of every song once it is stored, for whoever waits for one.
    pub fn landed(&self) -> broadcast::Receiver<String> {
        self.inner.landed.subscribe()
    }

    /// Follow the settings: turning the cache off only stops it adding songs, and a lower cap evicts at once.
    pub fn set_limits(&self, settings: &config::Settings) {
        let next = Limits::of(settings);
        let previous = std::mem::replace(
            &mut *self
                .inner
                .limits
                .write()
                .unwrap_or_else(PoisonError::into_inner),
            next,
        );
        if next.max_bytes < previous.max_bytes
            && let Some(runtime) = self.inner.runtime.clone()
        {
            let cache = self.clone();
            runtime.spawn(async move { cache.evict().await });
        }
    }

    /// Whether new songs are kept at all.
    pub fn enabled(&self) -> bool {
        self.inner.dir.is_some() && self.limits().enabled
    }

    pub fn status(&self) -> api::OfflineCacheStatus {
        let limits = self.limits();
        let entries = self.read();
        api::OfflineCacheStatus {
            enabled: limits.enabled,
            max_bytes: limits.max_bytes,
            used_bytes: entries.values().map(|copy| copy.size).sum(),
            tracks: entries.len() as u32,
        }
    }

    pub fn contains(&self, item_id: &str) -> bool {
        let active = self.active_source();
        Self::resolve_key(&self.read(), active.as_deref(), item_id).is_some()
    }

    pub fn contains_for(&self, source_id: &str, item_id: &str) -> bool {
        Self::resolve_key(&self.read(), Some(source_id), item_id).is_some()
    }

    /// The cached file of `item_id` in the active source if it is still there; one that is gone is forgotten.
    pub fn path(&self, item_id: &str) -> Option<PathBuf> {
        let active = self.active_source();
        self.path_matching(active.as_deref(), item_id)
    }

    /// The cached file of `(source_id, item_id)` if it is still there.
    pub fn path_for(&self, source_id: &str, item_id: &str) -> Option<PathBuf> {
        self.path_matching(Some(source_id), item_id)
    }

    fn path_matching(&self, source: Option<&str>, item_id: &str) -> Option<PathBuf> {
        let (key, path) = {
            let entries = self.read();
            let key = Self::resolve_key(&entries, source, item_id)?;
            let path = entries.get(&key)?.path.clone();
            (key, path)
        };
        if path.is_file() {
            return Some(path);
        }
        if let Some(runtime) = self.inner.runtime.clone() {
            let cache = self.clone();
            runtime.spawn(async move { cache.forget(&[key]).await });
        }
        None
    }

    /// A cached song is playing, which keeps it from eviction longest.
    pub fn played(&self, item_id: &str) {
        self.played_at(item_id, utils::unix_now());
    }

    fn played_at(&self, item_id: &str, at: i64) {
        let active = self.active_source();
        let key = {
            let mut entries = self.write();
            let Some(key) = Self::resolve_key(&entries, active.as_deref(), item_id) else {
                return;
            };
            if let Some(copy) = entries.get_mut(&key) {
                copy.last_played_at = at;
            }
            key
        };
        let (Some(db), Some(runtime)) = (self.inner.db.clone(), self.inner.runtime.clone()) else {
            return;
        };
        runtime.spawn(async move {
            if let Err(error) = db.touch_offline_cache_for(&key.0, &key.1, at).await {
                tracing::warn!(%error, "stamping a cached song as played failed");
            }
        });
    }

    fn begin_fill(&self, source_id: &str, item_id: &str, foreground: bool) -> Option<Filling> {
        let key = (source_id.to_string(), item_id.to_string());
        if !lock(&self.inner.filling).insert(key.clone()) {
            return None;
        }
        if foreground {
            self.inner.foreground.send_modify(|streams| *streams += 1);
        }
        Some(Filling {
            cache: self.clone(),
            key,
            foreground,
        })
    }

    /// A sink for the playing song's stream that keeps its whole file once it has arrived; `None` when there is nothing to keep it for.
    pub fn capture(&self, item_id: &str, source_id: &str) -> Option<CompleteSink> {
        if !self.enabled() || self.contains_for(source_id, item_id) {
            return None;
        }
        let runtime = self.inner.runtime.clone()?;
        let filling = self.begin_fill(source_id, item_id, true)?;
        Some(Box::new(move |captured: Captured| {
            runtime.spawn(async move {
                let cache = filling.cache.clone();
                if let Err(error) = cache.store(&filling.key.1, &filling.key.0, captured).await {
                    tracing::warn!(%error, "keeping a streamed song for offline listening failed");
                }
                drop(filling);
            });
        }))
    }

    /// Keep `captured` as `(source_id, item_id)`'s copy, then evict past the cap.
    pub async fn store(
        &self,
        item_id: &str,
        source_id: &str,
        captured: Captured,
    ) -> Result<(), ApiError> {
        self.store_at(item_id, source_id, captured, utils::unix_now())
            .await
    }

    async fn store_at(
        &self,
        item_id: &str,
        source_id: &str,
        captured: Captured,
        at: i64,
    ) -> Result<(), ApiError> {
        let Some(dir) = self.inner.dir.clone() else {
            return Ok(());
        };
        let limits = self.limits();
        if !limits.enabled || captured.bytes.is_empty() {
            return Ok(());
        }
        let size = captured.bytes.len() as u64;
        if size > limits.max_bytes {
            tracing::debug!(
                item = item_id,
                source = source_id,
                bytes = size,
                max_bytes = limits.max_bytes,
                "skipping offline cache for track larger than cache cap"
            );
            return Ok(());
        }
        let content_type = captured
            .content_type
            .clone()
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let extension = crate::downloads::content_type_to_ext(&content_type).unwrap_or("bin");
        let path = dir.join(file_name(source_id, item_id, extension));
        let written = path.clone();
        tokio::task::spawn_blocking(move || publish(&written, &captured.bytes))
            .await
            .map_err(|error| ApiError::internal(format!("cache write task failed: {error}")))?
            .map_err(|error| ApiError::internal(format!("offline cache io: {error}")))?;
        let copy = CachedCopy {
            source: source_id.to_string(),
            path,
            size,
            content_type,
            cached_at: at,
            last_played_at: at,
        };
        let key = (source_id.to_string(), item_id.to_string());
        let replaced = {
            let _writing = self.inner.writer.lock().await;
            if let Some(db) = &self.inner.db {
                db.put_offline_cache(&copy.row(item_id))
                    .await
                    .map_err(|error| {
                        ApiError::internal(format!("cache registration failed: {error}"))
                    })?;
            }
            self.write().insert(key, copy.clone())
        };
        if let Some(old) = replaced.filter(|old| old.path != copy.path) {
            remove_file(&dir, &old.path);
        }
        tracing::info!(
            source = source_id,
            item = item_id,
            bytes = size,
            "kept a song for offline listening"
        );
        self.evict().await;
        self.inner.changed.notify_one();
        let _ = self.inner.landed.send(item_id.to_string());
        Ok(())
    }

    /// Delete the least recently played songs until what is left fits the cap.
    async fn evict(&self) {
        let max_bytes = self.limits().max_bytes;
        let victims: Vec<CacheKey> = {
            let entries = self.read();
            let mut used: u64 = entries.values().map(|copy| copy.size).sum();
            if used <= max_bytes {
                return;
            }
            let mut order: Vec<(&CacheKey, &CachedCopy)> = entries.iter().collect();
            order.sort_by(|(a_key, a), (b_key, b)| {
                (a.last_played_at, a.cached_at, a_key).cmp(&(b.last_played_at, b.cached_at, b_key))
            });
            let mut victims = Vec::new();
            for (key, copy) in order {
                if used <= max_bytes {
                    break;
                }
                used = used.saturating_sub(copy.size);
                victims.push(key.clone());
            }
            victims
        };
        tracing::info!(
            count = victims.len(),
            "evicted the least recently played cached songs past the cap"
        );
        self.forget(&victims).await;
    }

    /// Drop these songs from the index and delete their files.
    async fn forget(&self, keys: &[CacheKey]) {
        if keys.is_empty() {
            return;
        }
        let removed: Vec<CachedCopy> = {
            let _writing = self.inner.writer.lock().await;
            if let Some(db) = &self.inner.db
                && let Err(error) = db.remove_offline_cache_for(keys).await
            {
                tracing::warn!(%error, "forgetting cached songs failed");
                return;
            }
            let mut entries = self.write();
            keys.iter().filter_map(|key| entries.remove(key)).collect()
        };
        if let Some(dir) = &self.inner.dir {
            for copy in &removed {
                remove_file(dir, &copy.path);
            }
        }
        self.inner.changed.notify_one();
    }

    /// Delete every cached song; downloads are another store and stay.
    pub async fn clear(&self) -> Result<(), ApiError> {
        let all: Vec<CacheKey> = self.read().keys().cloned().collect();
        self.forget(&all).await;
        if self.read().is_empty() {
            return Ok(());
        }
        Err(ApiError::internal("the offline cache could not be cleared"))
    }

    /// Every song kept from `source_id`, for a source that is being deleted.
    pub async fn forget_source(&self, source_id: &str) {
        let theirs: Vec<CacheKey> = self
            .read()
            .keys()
            .filter(|(src, _)| src == source_id)
            .cloned()
            .collect();
        self.forget(&theirs).await;
    }

    /// Hand `item_id`'s copy in the active source over, as a download of it does: the index forgets it and the file is the caller's to move.
    pub async fn take(&self, item_id: &str) -> Option<CachedCopy> {
        let active = self.active_source();
        self.take_matching(active.as_deref(), item_id).await
    }

    /// Hand `(source_id, item_id)`'s copy over to downloads.
    pub async fn take_for(&self, source_id: &str, item_id: &str) -> Option<CachedCopy> {
        self.take_matching(Some(source_id), item_id).await
    }

    async fn take_matching(&self, source: Option<&str>, item_id: &str) -> Option<CachedCopy> {
        let (key, copy) = {
            let entries = self.read();
            let key = Self::resolve_key(&entries, source, item_id)?;
            let copy = entries.get(&key)?.clone();
            (key, copy)
        };
        if !copy.path.is_file() {
            self.forget(&[key]).await;
            return None;
        }
        {
            let _writing = self.inner.writer.lock().await;
            if let Some(db) = &self.inner.db
                && let Err(error) = db
                    .remove_offline_cache_for(std::slice::from_ref(&key))
                    .await
            {
                tracing::warn!(%error, "handing a cached song over failed");
                return None;
            }
            self.write().remove(&key);
        }
        self.inner.changed.notify_one();
        Some(copy)
    }

    /// Fetch the next song into the cache once the playing one's stream is in; a newer request replaces one still waiting.
    pub fn prefetch(&self, request: PrefetchRequest) {
        if !self.enabled() || self.contains_for(&request.source_id, &request.item_id) {
            return;
        }
        let Some(runtime) = self.inner.runtime.clone() else {
            return;
        };
        let key = (request.source_id.clone(), request.item_id.clone());
        let mut slot = lock(&self.inner.prefetch);
        if let Some(active) = slot.as_ref() {
            if active.key == key && !active.task.is_finished() {
                return;
            }
            active.cancel.store(true, Ordering::SeqCst);
            active.task.abort();
        }
        let Some(filling) = self.begin_fill(&request.source_id, &request.item_id, false) else {
            return;
        };
        let cache = self.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_for_task = cancel.clone();
        let task = runtime.spawn(async move {
            let mut streams = cache.inner.foreground.subscribe();
            if streams.wait_for(|streams| *streams == 0).await.is_err() {
                return;
            }
            if cancel_for_task.load(Ordering::Relaxed) {
                return;
            }
            tracing::debug!(source = %request.source_id, item = %request.item_id, "prefetching the next song");
            let fetched = tokio::time::timeout(
                PREFETCH_TIMEOUT,
                cache
                    .inner
                    .fetcher
                    .fetch_cancellable(&request, cancel_for_task.clone()),
            )
            .await;
            if cancel_for_task.load(Ordering::Relaxed) {
                return;
            }
            match fetched {
                Ok(Ok(captured)) => {
                    if let Err(error) = cache
                        .store(&request.item_id, &request.source_id, captured)
                        .await
                    {
                        tracing::warn!(%error, "keeping a prefetched song failed");
                    }
                }
                Ok(Err(error)) => tracing::debug!(%error, "prefetching the next song failed"),
                Err(_) => {
                    cancel_for_task.store(true, Ordering::SeqCst);
                    tracing::debug!("prefetching the next song timed out");
                }
            }
            drop(filling);
        });
        *slot = Some(ActivePrefetch { key, cancel, task });
    }

    /// The song a prefetch was last asked for, whether or not it has landed.
    pub fn prefetching(&self) -> Option<String> {
        lock(&self.inner.prefetch)
            .as_ref()
            .map(|active| active.key.1.clone())
    }
}

/// Write through a staging file and rename, so a crash cannot leave a truncated copy that reads back as whole.
fn publish(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let staging = path.with_extension(format!("part-{}", uuid::Uuid::new_v4()));
    if let Err(error) = std::fs::write(&staging, bytes) {
        let _ = std::fs::remove_file(&staging);
        return Err(error);
    }
    std::fs::rename(&staging, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&staging);
    })
}

/// Delete a file only when it sits in the cache's own directory.
fn remove_file(dir: &Path, path: &Path) {
    let inside = path.parent().is_some_and(|parent| {
        let canonical = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.into());
        canonical(parent) == canonical(dir)
    });
    if !inside {
        tracing::warn!(path = %path.display(), "not deleting a cached file outside the cache");
        return;
    }
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "deleting a cached file failed")
        }
    }
}

/// Files the index does not name are left from a crash or a cleared index, and take room nothing counts.
fn sweep_strays(dir: &Path, entries: &HashMap<CacheKey, CachedCopy>) {
    let Ok(listing) = std::fs::read_dir(dir) else {
        return;
    };
    let kept: HashSet<&std::ffi::OsStr> = entries
        .values()
        .filter_map(|copy| copy.path.file_name())
        .collect();
    for entry in listing.flatten() {
        let path = entry.path();
        if path.is_file() && !kept.contains(entry.file_name().as_os_str()) {
            remove_file(dir, &path);
        }
    }
}

/// The real fetch: the same stream a play would open, downloaded whole.
pub(crate) struct StreamFetch;

#[async_trait::async_trait]
impl Fetch for StreamFetch {
    async fn fetch(&self, request: &PrefetchRequest) -> Result<Captured, String> {
        self.fetch_cancellable(request, Arc::new(AtomicBool::new(false)))
            .await
    }

    async fn fetch_cancellable(
        &self,
        request: &PrefetchRequest,
        cancel: Arc<AtomicBool>,
    ) -> Result<Captured, String> {
        if cancel.load(Ordering::Relaxed) {
            return Err("prefetch cancelled".into());
        }
        let source = request
            .source
            .clone()
            .ok_or_else(|| "no active source to fetch from".to_string())?;
        match source.download_track(&request.item_id, None).await {
            Ok(bytes) => {
                let (_, content_type) = crate::downloads::sniff_audio_format(&bytes);
                return Ok(Captured {
                    bytes,
                    content_type: Some(content_type.into()),
                });
            }
            Err(server::source::SourceError::Unsupported(_)) => {}
            Err(error) => return Err(error.to_string()),
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("prefetch cancelled".into());
        }
        let info = source
            .resolve_stream(&request.item_id, request.quality)
            .await
            .map_err(|error| error.to_string())?;
        if cancel.load(Ordering::Relaxed) {
            return Err("prefetch cancelled".into());
        }
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || whole_stream(info, runtime, cancel))
            .await
            .map_err(|error| error.to_string())?
    }
}

/// Download a resolved stream whole, by range where the server allows it and progressively where it does not.
fn whole_stream(
    info: server::source::StreamInfo,
    runtime: tokio::runtime::Handle,
    cancel: Arc<AtomicBool>,
) -> Result<Captured, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("prefetch cancelled".into());
    }
    let url = match ResolvedStreamRef::parse(&info.url) {
        ResolvedStreamRef::SoundCloudHls(url) => {
            let bytes = server::stream::hls_source::assemble(
                url,
                info.user_agent.as_deref(),
                info.guard.clone(),
            )
            .map_err(|error| error.to_string())?;
            let (_, content_type) = crate::downloads::sniff_audio_format(&bytes);
            return Ok(Captured {
                bytes,
                content_type: Some(content_type.into()),
            });
        }
        ResolvedStreamRef::Direct(url) => url.to_string(),
        ResolvedStreamRef::Pending(_) | ResolvedStreamRef::AppleMusicFmp4(_) => {
            return Err("this stream cannot be fetched whole".into());
        }
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let sink: CompleteSink = Box::new(move |captured| {
        let _ = tx.send(captured);
    });
    let ranged = match info.format {
        Some((_, false)) => None,
        _ => server::stream::range_source::RangeStreamSource::new_with_progress(
            url.clone(),
            info.user_agent.clone(),
            None,
            info.guard.clone(),
        )
        .and_then(|range| {
            if info.format.is_some() {
                range.check_tail()?;
            }
            Ok(range)
        })
        .ok(),
    };
    let wait = |rx: std::sync::mpsc::Receiver<Captured>| {
        let deadline = Instant::now() + PREFETCH_TIMEOUT;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("prefetch cancelled".to_string());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("the stream stopped before it was whole".to_string());
            }
            let slice = remaining.min(Duration::from_millis(100));
            match rx.recv_timeout(slice) {
                Ok(captured) => return Ok(captured),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("the stream stopped before it was whole".to_string());
                }
            }
        }
    };
    match ranged {
        Some(mut range) => {
            range.capture(sink);
            let captured = wait(rx);
            drop(range);
            captured
        }
        None => {
            let stream = server::stream::stream_buffer::StreamBuffer::capturing(
                url,
                server::stream::stream_buffer::guarded_stream_client(
                    info.user_agent,
                    info.guard.clone(),
                )
                .map_err(|error| error.to_string())?,
                info.guard,
                runtime,
                None,
                Some(sink),
            );
            let captured = wait(rx);
            drop(stream);
            captured
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1_000_000;

    fn settings(enabled: bool, max_bytes: u64) -> config::Settings {
        let mut settings = config::Settings::default();
        settings.library.offline_cache_enabled = enabled;
        settings.library.offline_cache_max_bytes = max_bytes;
        settings
    }

    fn song(bytes: usize) -> Captured {
        Captured {
            bytes: vec![7; bytes],
            content_type: Some("audio/webm".into()),
        }
    }

    struct Fixture {
        db: db::Db,
        dir: tempfile::TempDir,
        cache: OfflineCache,
    }

    impl Fixture {
        fn cache_dir(&self) -> PathBuf {
            self.dir.path().join("offline-cache")
        }

        fn files(&self) -> usize {
            std::fs::read_dir(self.cache_dir())
                .map(|listing| listing.count())
                .unwrap_or(0)
        }

        async fn keys(&self) -> Vec<String> {
            let mut keys: Vec<String> = self
                .db
                .offline_cache()
                .await
                .expect("rows")
                .into_iter()
                .map(|row| row.track_key)
                .collect();
            keys.sort();
            keys
        }
    }

    async fn fixture(settings: config::Settings, fetcher: Arc<dyn Fetch>) -> Fixture {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = db::init(&dir.path().join("cache.db")).await.expect("db");
        let cache =
            OfflineCache::load_with(&db, dir.path().join("offline-cache"), &settings, fetcher)
                .await
                .expect("cache");
        Fixture { db, dir, cache }
    }

    struct NoFetch;

    #[async_trait::async_trait]
    impl Fetch for NoFetch {
        async fn fetch(&self, _: &PrefetchRequest) -> Result<Captured, String> {
            Err("offline".into())
        }
    }

    #[tokio::test]
    async fn past_the_cap_the_least_recently_played_song_goes_first() {
        let fixture = fixture(settings(true, 3 * MB), Arc::new(NoFetch)).await;
        let cache = &fixture.cache;
        for (at, key) in [(10, "a"), (20, "b"), (30, "c")] {
            cache
                .store_at(key, "yt", song(MB as usize), at)
                .await
                .expect("kept");
        }
        cache.played_at("a", 40);

        cache
            .store_at("d", "yt", song(MB as usize), 50)
            .await
            .expect("kept");

        assert_eq!(
            fixture.keys().await,
            ["a", "c", "d"],
            "b was played longest ago"
        );
        assert_eq!(fixture.files(), 3);
        let status = cache.status();
        assert_eq!((status.used_bytes, status.tracks), (3 * MB, 3));
        assert!(status.enabled);
    }

    #[tokio::test]
    async fn downloads_are_neither_counted_nor_evicted() {
        let fixture = fixture(settings(true, 2 * MB), Arc::new(NoFetch)).await;
        let download = fixture.dir.path().join("downloaded.webm");
        std::fs::write(&download, vec![1; 5 * MB as usize]).expect("a download");
        fixture
            .db
            .set_offline_track("kept", Some(&download.to_string_lossy()))
            .await
            .expect("registered");

        for (at, key) in [(10, "a"), (20, "b"), (30, "c")] {
            fixture
                .cache
                .store_at(key, "yt", song(MB as usize), at)
                .await
                .expect("kept");
        }

        assert_eq!(fixture.cache.status().used_bytes, 2 * MB);
        assert_eq!(fixture.keys().await, ["b", "c"]);
        assert!(download.is_file());
        assert!(
            fixture
                .db
                .offline_tracks()
                .await
                .expect("rows")
                .contains_key("kept")
        );
    }

    #[tokio::test]
    async fn turned_off_it_adds_nothing_and_keeps_what_it_holds() {
        let fixture = fixture(settings(true, 10 * MB), Arc::new(NoFetch)).await;
        fixture
            .cache
            .store("a", "yt", song(1000))
            .await
            .expect("kept");

        fixture.cache.set_limits(&settings(false, 10 * MB));
        fixture
            .cache
            .store("b", "yt", song(1000))
            .await
            .expect("nothing to do");

        assert!(fixture.cache.capture("c", "yt").is_none());
        assert_eq!(fixture.keys().await, ["a"]);
        assert!(fixture.cache.path("a").is_some(), "still plays");
        assert!(!fixture.cache.status().enabled);
    }

    #[tokio::test]
    async fn clearing_deletes_every_song_and_leaves_downloads() {
        let fixture = fixture(settings(true, 10 * MB), Arc::new(NoFetch)).await;
        for key in ["a", "b"] {
            fixture
                .cache
                .store(key, "yt", song(1000))
                .await
                .expect("kept");
        }
        let download = fixture.dir.path().join("downloaded.webm");
        std::fs::write(&download, b"audio").expect("a download");

        fixture.cache.clear().await.expect("cleared");

        assert!(fixture.keys().await.is_empty());
        assert_eq!(fixture.files(), 0);
        assert_eq!(fixture.cache.status().tracks, 0);
        assert!(download.is_file());
    }

    #[tokio::test]
    async fn a_song_handed_to_the_downloads_leaves_the_index_with_its_file() {
        let fixture = fixture(settings(true, 10 * MB), Arc::new(NoFetch)).await;
        fixture
            .cache
            .store("a", "yt", song(1000))
            .await
            .expect("kept");

        let copy = fixture.cache.take("a").await.expect("cached");

        assert!(copy.path.is_file(), "the file is the caller's now");
        assert!(!fixture.cache.contains("a"));
        assert!(fixture.keys().await.is_empty());
        assert!(fixture.cache.take("a").await.is_none());
    }

    #[tokio::test]
    async fn a_stream_cut_short_keeps_nothing_and_frees_the_song() {
        let fixture = fixture(settings(true, 10 * MB), Arc::new(NoFetch)).await;

        let sink = fixture.cache.capture("a", "yt").expect("a sink");
        assert!(
            fixture.cache.capture("a", "yt").is_none(),
            "one fill at a time"
        );
        drop(sink);

        assert!(fixture.keys().await.is_empty());
        let again = fixture.cache.capture("a", "yt").expect("free again");
        let (done_tx, done_rx) = tokio::sync::oneshot::channel();
        let changed = fixture.cache.changed();
        tokio::spawn(async move {
            changed.notified().await;
            let _ = done_tx.send(());
        });
        again(song(1000));
        done_rx.await.expect("stored");
        assert_eq!(fixture.keys().await, ["a"]);
        let cached = fixture.cache.path("a").expect("a file");
        assert_eq!(std::fs::read(cached).expect("read"), vec![7; 1000]);
    }

    #[tokio::test]
    async fn the_index_drops_missing_files_and_the_directory_drops_strays_at_load() {
        let fixture = fixture(settings(true, 10 * MB), Arc::new(NoFetch)).await;
        fixture
            .cache
            .store("a", "yt", song(1000))
            .await
            .expect("kept");
        fixture
            .cache
            .store("b", "yt", song(1000))
            .await
            .expect("kept");
        let gone = fixture.cache.path("b").expect("b");
        std::fs::remove_file(gone).expect("delete");
        let stray = fixture.cache_dir().join("left-over.part-1");
        std::fs::write(&stray, b"half").expect("stray");

        let reloaded =
            OfflineCache::load(&fixture.db, fixture.cache_dir(), &settings(true, 10 * MB))
                .await
                .expect("reload");

        assert!(reloaded.contains("a"));
        assert!(!reloaded.contains("b"));
        assert_eq!(fixture.keys().await, ["a"]);
        assert!(!stray.exists());
    }

    struct Recorded(Mutex<Vec<String>>);

    #[async_trait::async_trait]
    impl Fetch for Recorded {
        async fn fetch(&self, request: &PrefetchRequest) -> Result<Captured, String> {
            lock(&self.0).push(request.item_id.clone());
            Ok(song(500))
        }
    }

    #[tokio::test]
    async fn a_prefetch_waits_for_the_playing_stream_then_keeps_the_song() {
        let fetcher = Arc::new(Recorded(Mutex::default()));
        let fixture = fixture(settings(true, 10 * MB), fetcher.clone()).await;
        let playing = fixture.cache.capture("now", "yt").expect("a sink");
        let changed = fixture.cache.changed();

        fixture.cache.prefetch(PrefetchRequest {
            item_id: "next".into(),
            source_id: "yt".into(),
            source: None,
            quality: config::StreamQuality::High,
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(lock(&fetcher.0).is_empty(), "the playing song comes first");

        playing(song(800));
        tokio::time::timeout(Duration::from_secs(10), async {
            while !(fixture.cache.contains("now") && fixture.cache.contains("next")) {
                changed.notified().await;
            }
        })
        .await
        .expect("both kept");
        assert_eq!(*lock(&fetcher.0), ["next"]);
        assert_eq!(fixture.cache.prefetching().as_deref(), Some("next"));
    }

    #[tokio::test]
    async fn same_item_id_on_two_sources_never_collides_and_oversized_track_preserves_cache() {
        let fixture = fixture(settings(true, 2 * MB), Arc::new(NoFetch)).await;
        fixture
            .cache
            .store(
                "42",
                "srv-a",
                Captured {
                    bytes: b"audio-from-a".to_vec(),
                    content_type: Some("audio/flac".into()),
                },
            )
            .await
            .expect("store a");
        fixture
            .cache
            .store(
                "42",
                "srv-b",
                Captured {
                    bytes: b"audio-from-b".to_vec(),
                    content_type: Some("audio/flac".into()),
                },
            )
            .await
            .expect("store b");

        let path_a = fixture.cache.path_for("srv-a", "42").expect("a");
        let path_b = fixture.cache.path_for("srv-b", "42").expect("b");
        assert_ne!(path_a, path_b);
        assert_eq!(std::fs::read(&path_a).unwrap(), b"audio-from-a");
        assert_eq!(std::fs::read(&path_b).unwrap(), b"audio-from-b");

        fixture.cache.set_active_source("srv-a");
        assert_eq!(fixture.cache.path("42"), Some(path_a.clone()));
        fixture.cache.set_active_source("srv-b");
        assert_eq!(fixture.cache.path("42"), Some(path_b.clone()));

        // A track larger than max_bytes is skipped rather than wiping existing entries.
        fixture
            .cache
            .store("huge", "srv-a", song(3 * MB as usize))
            .await
            .expect("skip huge");
        assert!(!fixture.cache.contains_for("srv-a", "huge"));
        assert!(fixture.cache.contains_for("srv-a", "42"));
        assert!(fixture.cache.contains_for("srv-b", "42"));
    }
}
