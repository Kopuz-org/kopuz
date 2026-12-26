//! Songs fetched whole ahead of a mix, so a plugin can read their audio.
//!
//! ```text
//!  next song is remote ─▶ MixAhead::fetch ─▶ <dir>/<hash>.<ext> ─▶ ready()
//!  track changes ───────▶ MixAhead::keep(current, next): the rest is deleted
//! ```
//!
//! Not a cache: a copy lives only while its song is the playing or the next
//! one, and the directory is emptied at startup.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::runtime::Handle;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;

use server::stream::stream_buffer::{Captured, CompleteSink};

use crate::offline_cache::{Fetch, OfflineCache, PrefetchRequest, StreamFetch};

/// How long a download may take before it is given up.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Marks a file still being written; never read.
const STAGING_EXTENSION: &str = "part";

/// Called once the copy is on disk.
pub type Ready = Box<dyn FnOnce() + Send>;

/// Where the copies live, beside the offline cache and split the same way between builds.
pub fn default_dir() -> PathBuf {
    let name = if cfg!(debug_assertions) {
        "mix-ahead-debug"
    } else {
        "mix-ahead"
    };
    crate::offline_cache::default_dir().with_file_name(name)
}

/// The file stem of `item_id`'s copy: a hash, as the offline cache names its files.
fn stem(item_id: &str) -> String {
    let mut name = String::with_capacity(64);
    for byte in Sha256::digest(item_id.as_bytes()) {
        let _ = write!(name, "{byte:02x}");
    }
    name
}

type Slot = Option<(String, JoinHandle<()>)>;

struct Inner {
    /// `None` holds nothing, as a session built without a home for its copies has.
    dir: Option<PathBuf>,
    runtime: Option<Handle>,
    fetcher: Arc<dyn Fetch>,
    /// Published copies on disk, keyed by item_id, so `path()` avoids sync fs I/O on the actor loop.
    files: Mutex<HashMap<String, PathBuf>>,
    /// Live set of retained file stems; read under `fs_lock` so older sweeps never delete newer copies.
    kept: Mutex<HashSet<String>>,
    /// Serializes `publish` and `sweep` off the actor thread.
    fs_lock: Mutex<()>,
    /// The one download or wait in flight, and the song it is for. It stays
    /// after it ends, so a song that failed is not tried again.
    task: Mutex<Slot>,
    /// The wait for the playing song to land in the offline cache, which fetches it itself.
    playing: Mutex<Slot>,
}

#[derive(Clone)]
pub struct MixAhead {
    inner: Arc<Inner>,
}

impl Default for MixAhead {
    fn default() -> Self {
        Self {
            inner: Arc::new(Inner {
                dir: None,
                runtime: None,
                fetcher: Arc::new(StreamFetch),
                files: Mutex::default(),
                kept: Mutex::default(),
                fs_lock: Mutex::default(),
                task: Mutex::default(),
                playing: Mutex::default(),
            }),
        }
    }
}

impl MixAhead {
    /// Keeps its copies in `dir`; whatever an earlier run left there is deleted.
    pub fn open(dir: PathBuf) -> Self {
        Self::open_with(dir, Arc::new(StreamFetch))
    }

    pub fn open_with(dir: PathBuf, fetcher: Arc<dyn Fetch>) -> Self {
        sweep(&dir, &HashSet::new());
        Self {
            inner: Arc::new(Inner {
                dir: Some(dir),
                runtime: Handle::try_current().ok(),
                fetcher,
                files: Mutex::default(),
                kept: Mutex::default(),
                fs_lock: Mutex::default(),
                task: Mutex::default(),
                playing: Mutex::default(),
            }),
        }
    }

    /// The copy of `item_id`, if its file is there. Reads the in-memory index
    /// without blocking on filesystem I/O.
    pub fn path(&self, item_id: &str) -> Option<PathBuf> {
        let _dir = self.inner.dir.as_deref()?;
        self.inner
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(item_id)
            .cloned()
    }

    /// Remove `item_id` from the in-memory index when its copy can no longer be opened
    /// so subsequent captures or prefetches can replace it.
    pub fn invalidate(&self, item_id: &str) {
        self.inner
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(item_id);
    }

    /// Delete every copy but these songs', and stop a download for any other.
    pub fn keep(&self, item_ids: &[&str]) {
        let Some(dir) = self.inner.dir.clone() else {
            return;
        };
        for slot in [&self.inner.task, &self.inner.playing] {
            let mut slot = lock(slot);
            if let Some((item_id, task)) = slot.as_ref()
                && !item_ids.contains(&item_id.as_str())
            {
                task.abort();
                *slot = None;
            }
        }
        let stems: HashSet<String> = item_ids.iter().map(|item_id| stem(item_id)).collect();
        {
            let mut kept = self
                .inner
                .kept
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *kept = stems;
        }
        {
            let mut files = self
                .inner
                .files
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            files.retain(|id, _| item_ids.contains(&id.as_str()));
        }

        let inner = Arc::clone(&self.inner);
        let run_sweep = move || {
            let _fs = inner.fs_lock.lock().unwrap_or_else(PoisonError::into_inner);
            // Always read the live retained set under `fs_lock` so an older
            // sweep cannot delete a copy retained or published by a later `keep`.
            let live_kept = inner
                .kept
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            sweep(&dir, &live_kept);
        };
        if let Some(runtime) = self.inner.runtime.as_ref() {
            runtime.spawn_blocking(run_sweep);
        } else {
            run_sweep();
        }
    }

    /// Download `request`'s song whole, then call `ready`. One download runs at
    /// a time: a request for another song replaces it.
    pub fn fetch(&self, request: PrefetchRequest, ready: Ready) {
        let Some(dir) = self.inner.dir.clone() else {
            return;
        };
        let fetcher = self.inner.fetcher.clone();
        let inner = self.inner.clone();
        let item_id = request.item_id.clone();
        self.run(&self.inner.task, &item_id, async move {
            let fetched = tokio::time::timeout(FETCH_TIMEOUT, fetcher.fetch(&request)).await;
            let captured = match fetched {
                Ok(Ok(captured)) => captured,
                Ok(Err(error)) => return tracing::debug!(%error, "fetching a song ahead failed"),
                Err(_) => return tracing::debug!("fetching a song ahead timed out"),
            };
            keep_copy(inner, dir, request.item_id, captured, ready).await;
        });
    }

    /// A sink for the playing song's stream that keeps its whole file as its
    /// copy, then calls `ready`; `None` when it has a copy or there is no home for one.
    pub fn capture(&self, item_id: &str, ready: Ready) -> Option<CompleteSink> {
        let dir = self.inner.dir.clone()?;
        let runtime = self.inner.runtime.clone()?;
        if self.path(item_id).is_some() {
            return None;
        }
        let inner = self.inner.clone();
        let item_id = item_id.to_string();
        Some(Box::new(move |captured| {
            runtime.spawn(keep_copy(inner, dir, item_id, captured, ready));
        }))
    }

    /// Call `ready` once the offline cache holds `item_id`, which it fetches
    /// itself. Replaces a download or wait for another song.
    pub fn wait_for(&self, cache: OfflineCache, item_id: &str, ready: Ready) {
        self.run(
            &self.inner.task,
            item_id,
            cache_wait(cache, item_id.to_string(), ready),
        );
    }

    /// [`wait_for`](Self::wait_for) for the playing song, which does not
    /// replace the download of the next one.
    pub fn wait_for_playing(&self, cache: OfflineCache, item_id: &str, ready: Ready) {
        self.run(
            &self.inner.playing,
            item_id,
            cache_wait(cache, item_id.to_string(), ready),
        );
    }

    /// Start `work` for `item_id` in `slot`, unless it already ran for it; it replaces the work for another song.
    fn run(
        &self,
        slot: &Mutex<Slot>,
        item_id: &str,
        work: impl Future<Output = ()> + Send + 'static,
    ) {
        let Some(runtime) = self.inner.runtime.as_ref() else {
            return;
        };
        let mut slot = lock(slot);
        if slot.as_ref().is_some_and(|(held, _)| held == item_id) {
            return;
        }
        if let Some((_, task)) = slot.take() {
            task.abort();
        }
        *slot = Some((item_id.to_string(), runtime.spawn(work)));
    }

    #[cfg(test)]
    fn lock(&self) -> std::sync::MutexGuard<'_, Slot> {
        lock(&self.inner.task)
    }
}

fn lock(slot: &Mutex<Slot>) -> std::sync::MutexGuard<'_, Slot> {
    slot.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Wait until the offline cache holds `item_id`, then call `ready`.
async fn cache_wait(cache: OfflineCache, item_id: String, ready: Ready) {
    // Subscribed before the first look, so a song landing in between is not missed.
    let mut landed = cache.landed();
    while !cache.contains(&item_id) {
        let heard = tokio::time::timeout(FETCH_TIMEOUT, landed.recv()).await;
        if !matches!(heard, Ok(Ok(_) | Err(RecvError::Lagged(_)))) {
            return;
        }
    }
    ready();
}

/// Write `captured` as `item_id`'s copy in `dir`, then call `ready`.
async fn keep_copy(
    inner: Arc<Inner>,
    dir: PathBuf,
    item_id: String,
    captured: Captured,
    ready: Ready,
) {
    if captured.bytes.is_empty() {
        return tracing::debug!("a song kept ahead came back empty");
    }
    let content_type = captured.content_type.unwrap_or_default();
    let extension = crate::downloads::content_type_to_ext(&content_type).unwrap_or("bin");
    let stem = stem(&item_id);
    let inner_pub = Arc::clone(&inner);
    let item_id_pub = item_id.clone();
    let written = tokio::task::spawn_blocking(move || {
        let _fs = inner_pub
            .fs_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let still_wanted = {
            let kept = inner_pub
                .kept
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            kept.is_empty() || kept.contains(&stem)
        };
        if !still_wanted {
            return Ok(None);
        }
        let path = publish(&dir, &stem, extension, &captured.bytes)?;
        inner_pub
            .files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(item_id_pub, path.clone());
        Ok::<Option<PathBuf>, std::io::Error>(Some(path))
    })
    .await;
    match written {
        Ok(Ok(Some(_))) => ready(),
        Ok(Ok(None)) => {}
        Ok(Err(error)) => tracing::warn!(%error, "keeping a song fetched ahead failed"),
        Err(error) => tracing::warn!(%error, "keeping a song fetched ahead failed"),
    }
}

/// Writes of the same song by a capture and a fetch, told apart.
static STAGED: AtomicU64 = AtomicU64::new(0);

/// The file `stem`'s copy is written to before its rename, one per write so
/// a capture and a fetch landing together do not write into each other.
fn staging_path(dir: &Path, stem: &str) -> PathBuf {
    let write = STAGED.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("{stem}.{write}.{STAGING_EXTENSION}"))
}

/// Write through a staging file and rename, so a half-written copy is never read.
fn publish(dir: &Path, stem: &str, extension: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let staging = staging_path(dir, stem);
    if let Err(error) = std::fs::write(&staging, bytes) {
        let _ = std::fs::remove_file(&staging);
        return Err(error);
    }
    let final_path = dir.join(format!("{stem}.{extension}"));
    std::fs::rename(&staging, &final_path).inspect_err(|_| {
        let _ = std::fs::remove_file(&staging);
    })?;
    Ok(final_path)
}

/// Delete the files in `dir` whose stem is not in `kept`.
fn sweep(dir: &Path, kept: &HashSet<String>) {
    let Ok(listing) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in listing.flatten() {
        let path = entry.path();
        // The song is the name up to its first dot: `<stem>.<ext>` or `<stem>.<n>.part`.
        let wanted = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.split('.').next())
            .is_some_and(|name| kept.contains(name));
        if wanted || !path.is_file() {
            continue;
        }
        if let Err(error) = std::fs::remove_file(&path) {
            tracing::warn!(%error, path = %path.display(), "deleting a song fetched ahead failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_writers_of_one_song_stage_apart_and_are_kept() {
        let dir = tempfile::tempdir().expect("dir");
        let stem = stem("song");
        let (first, second) = (
            staging_path(dir.path(), &stem),
            staging_path(dir.path(), &stem),
        );
        assert_ne!(
            first, second,
            "a capture and a fetch would write one staging file"
        );

        std::fs::write(&first, b"x").expect("stage");
        sweep(dir.path(), &HashSet::from([stem]));
        assert!(first.is_file(), "a kept song's staging file was swept");
    }
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Bytes;

    #[async_trait::async_trait]
    impl Fetch for Bytes {
        async fn fetch(&self, _: &PrefetchRequest) -> Result<Captured, String> {
            Ok(Captured {
                bytes: b"audio".to_vec(),
                content_type: Some("audio/webm".into()),
            })
        }
    }

    struct Fails;

    #[async_trait::async_trait]
    impl Fetch for Fails {
        async fn fetch(&self, _: &PrefetchRequest) -> Result<Captured, String> {
            Err("unreachable".into())
        }
    }

    fn request(item_id: &str) -> PrefetchRequest {
        PrefetchRequest {
            item_id: item_id.into(),
            source_id: "yt".into(),
            source: None,
            quality: config::StreamQuality::default(),
        }
    }

    /// A `Ready` that signals a channel.
    fn signal() -> (Ready, tokio::sync::mpsc::UnboundedReceiver<()>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (
            Box::new(move || {
                let _ = tx.send(());
            }),
            rx,
        )
    }

    async fn called(rx: &mut tokio::sync::mpsc::UnboundedReceiver<()>) {
        tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("in time")
            .expect("ready called");
    }

    #[tokio::test]
    async fn a_fetched_song_has_a_copy_and_calls_ready() {
        let dir = tempfile::tempdir().expect("dir");
        let ahead = MixAhead::open_with(dir.path().join("ahead"), Arc::new(Bytes));
        let (ready, mut rx) = signal();

        ahead.fetch(request("ytm-a"), ready);
        called(&mut rx).await;

        let path = ahead.path("ytm-a").expect("a copy");
        assert_eq!(std::fs::read(path).expect("read"), b"audio");
        assert!(ahead.path("ytm-b").is_none());
    }

    #[tokio::test]
    async fn a_failed_fetch_leaves_no_copy_and_is_not_tried_again() {
        struct Counting(AtomicUsize);

        #[async_trait::async_trait]
        impl Fetch for Counting {
            async fn fetch(&self, _: &PrefetchRequest) -> Result<Captured, String> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Err("unreachable".into())
            }
        }

        let dir = tempfile::tempdir().expect("dir");
        let counting = Arc::new(Counting(AtomicUsize::new(0)));
        let ahead = MixAhead::open_with(dir.path().join("ahead"), counting.clone());
        let (ready, _rx) = signal();

        ahead.fetch(request("ytm-a"), ready);
        tokio::time::timeout(Duration::from_secs(10), async {
            while counting.0.load(Ordering::SeqCst) == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("asked");
        let (ready, _rx) = signal();
        ahead.fetch(request("ytm-a"), ready);
        tokio::task::yield_now().await;

        assert_eq!(counting.0.load(Ordering::SeqCst), 1);
        assert!(ahead.path("ytm-a").is_none());
    }

    #[tokio::test]
    async fn keep_deletes_every_other_copy() {
        let dir = tempfile::tempdir().expect("dir");
        let ahead = MixAhead::open_with(dir.path().join("ahead"), Arc::new(Bytes));
        for item_id in ["ytm-a", "ytm-b", "ytm-c"] {
            let (ready, mut rx) = signal();
            ahead.fetch(request(item_id), ready);
            called(&mut rx).await;
        }

        ahead.keep(&["ytm-b", "ytm-c"]);

        assert!(ahead.path("ytm-a").is_none());
        assert!(ahead.path("ytm-b").is_some());
        assert!(ahead.path("ytm-c").is_some());
    }

    #[tokio::test]
    async fn opening_deletes_what_an_earlier_run_left() {
        let dir = tempfile::tempdir().expect("dir");
        let ahead_dir = dir.path().join("ahead");
        let first = MixAhead::open_with(ahead_dir.clone(), Arc::new(Bytes));
        let (ready, mut rx) = signal();
        first.fetch(request("ytm-a"), ready);
        called(&mut rx).await;
        std::fs::write(ahead_dir.join("stray.part"), b"x").expect("stray");

        let second = MixAhead::open(ahead_dir.clone());

        assert!(second.path("ytm-a").is_none());
        assert_eq!(std::fs::read_dir(&ahead_dir).expect("dir").count(), 0);
    }

    #[tokio::test]
    async fn a_song_no_longer_wanted_stops_its_download() {
        struct Never;

        #[async_trait::async_trait]
        impl Fetch for Never {
            async fn fetch(&self, _: &PrefetchRequest) -> Result<Captured, String> {
                std::future::pending().await
            }
        }

        let dir = tempfile::tempdir().expect("dir");
        let ahead = MixAhead::open_with(dir.path().join("ahead"), Arc::new(Never));
        let (ready, _rx) = signal();
        ahead.fetch(request("ytm-a"), ready);

        ahead.keep(&["ytm-b"]);

        assert!(ahead.lock().is_none());
    }

    #[tokio::test]
    async fn waiting_for_the_cache_calls_ready_when_the_song_lands() {
        let dir = tempfile::tempdir().expect("dir");
        let db = db::init(&dir.path().join("cache.db")).await.expect("db");
        let cache = OfflineCache::load_with(
            &db,
            dir.path().join("cache"),
            &config::Settings::default(),
            Arc::new(Fails),
        )
        .await
        .expect("cache");
        let ahead = MixAhead::open_with(dir.path().join("ahead"), Arc::new(Fails));
        let (ready, mut rx) = signal();

        ahead.wait_for(cache.clone(), "ytm-a", ready);
        tokio::task::yield_now().await;
        assert!(rx.try_recv().is_err());
        let captured = Captured {
            bytes: b"audio".to_vec(),
            content_type: Some("audio/webm".into()),
        };
        cache.store("ytm-a", "yt", captured).await.expect("store");

        called(&mut rx).await;
    }

    #[tokio::test]
    async fn invalidate_clears_index_and_late_keep_preserves_retained_copy() {
        let dir = tempfile::tempdir().expect("dir");
        let ahead = MixAhead::open(dir.path().to_path_buf());
        ahead.keep(&["track-a", "track-c"]);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let sink = ahead
            .capture(
                "track-c",
                Box::new(move || {
                    let _ = tx.send(());
                }),
            )
            .expect("capture sink");
        sink(Captured {
            bytes: b"audio-c".to_vec(),
            content_type: Some("audio/mpeg".into()),
        });
        called(&mut rx).await;

        let path = ahead.path("track-c").expect("indexed copy");
        assert!(path.exists());

        ahead.invalidate("track-c");
        assert!(ahead.path("track-c").is_none());
    }
}
