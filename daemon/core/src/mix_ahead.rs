//! Songs fetched whole ahead of a mix, so a plugin can read their audio.
//!
//! ```text
//!  next song is remote ─▶ MixAhead::fetch ─▶ <dir>/<hash>.<ext> ─▶ ready()
//!  track changes ───────▶ MixAhead::keep(current, next): the rest is deleted
//! ```
//!
//! Not a cache: a copy lives only while its song is the playing or the next
//! one, and the directory is emptied at startup.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::runtime::Handle;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;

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
    /// The one download or wait in flight, and the song it is for. It stays
    /// after it ends, so a song that failed is not tried again.
    task: Mutex<Slot>,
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
                task: Mutex::default(),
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
                task: Mutex::default(),
            }),
        }
    }

    /// The copy of `item_id`, if its file is there.
    pub fn path(&self, item_id: &str) -> Option<PathBuf> {
        let dir = self.inner.dir.as_deref()?;
        let wanted = stem(item_id);
        std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.is_file()
                    && path.file_stem().is_some_and(|name| *name == *wanted)
                    && path.extension().is_some_and(|ext| ext != STAGING_EXTENSION)
            })
    }

    /// Delete every copy but these songs', and stop a download for any other.
    pub fn keep(&self, item_ids: &[&str]) {
        let Some(dir) = self.inner.dir.as_deref() else {
            return;
        };
        let mut slot = self.lock();
        if let Some((item_id, task)) = slot.as_ref()
            && !item_ids.contains(&item_id.as_str())
        {
            task.abort();
            *slot = None;
        }
        drop(slot);

        let stems: HashSet<String> = item_ids.iter().map(|item_id| stem(item_id)).collect();
        sweep(dir, &stems);
    }

    /// Download `request`'s song whole, then call `ready`. One download runs at
    /// a time: a request for another song replaces it.
    pub fn fetch(&self, request: PrefetchRequest, ready: Ready) {
        let Some(dir) = self.inner.dir.clone() else {
            return;
        };
        let fetcher = self.inner.fetcher.clone();
        let item_id = request.item_id.clone();
        self.run(&item_id, async move {
            let fetched = tokio::time::timeout(FETCH_TIMEOUT, fetcher.fetch(&request)).await;
            let captured = match fetched {
                Ok(Ok(captured)) if !captured.bytes.is_empty() => captured,
                Ok(Ok(_)) => return tracing::debug!("a song fetched ahead came back empty"),
                Ok(Err(error)) => return tracing::debug!(%error, "fetching a song ahead failed"),
                Err(_) => return tracing::debug!("fetching a song ahead timed out"),
            };
            let content_type = captured.content_type.unwrap_or_default();
            let extension = crate::downloads::content_type_to_ext(&content_type).unwrap_or("bin");
            let stem = stem(&request.item_id);
            let written = tokio::task::spawn_blocking(move || {
                publish(&dir, &stem, extension, &captured.bytes)
            })
            .await;
            match written {
                Ok(Ok(())) => ready(),
                Ok(Err(error)) => tracing::warn!(%error, "keeping a song fetched ahead failed"),
                Err(error) => tracing::warn!(%error, "keeping a song fetched ahead failed"),
            }
        });
    }

    /// Call `ready` once the offline cache holds `item_id`, which it fetches
    /// itself. Replaces a download or wait for another song.
    pub fn wait_for(&self, cache: OfflineCache, item_id: &str, ready: Ready) {
        let item_id = item_id.to_string();
        let waited = item_id.clone();
        self.run(&waited, async move {
            // Subscribed before the first look, so a song landing in between is not missed.
            let mut landed = cache.landed();
            while !cache.contains(&item_id) {
                let heard = tokio::time::timeout(FETCH_TIMEOUT, landed.recv()).await;
                if !matches!(heard, Ok(Ok(_) | Err(RecvError::Lagged(_)))) {
                    return;
                }
            }
            ready();
        });
    }

    /// Start `work` for `item_id`, unless it already ran for it; it replaces the work for another song.
    fn run(&self, item_id: &str, work: impl Future<Output = ()> + Send + 'static) {
        let Some(runtime) = self.inner.runtime.as_ref() else {
            return;
        };
        let mut slot = self.lock();
        if slot.as_ref().is_some_and(|(held, _)| held == item_id) {
            return;
        }
        if let Some((_, task)) = slot.take() {
            task.abort();
        }
        *slot = Some((item_id.to_string(), runtime.spawn(work)));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.inner
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Write through a staging file and rename, so a half-written copy is never read.
fn publish(dir: &Path, stem: &str, extension: &str, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let staging = dir.join(format!("{stem}.{STAGING_EXTENSION}"));
    if let Err(error) = std::fs::write(&staging, bytes) {
        let _ = std::fs::remove_file(&staging);
        return Err(error);
    }
    std::fs::rename(&staging, dir.join(format!("{stem}.{extension}"))).inspect_err(|_| {
        let _ = std::fs::remove_file(&staging);
    })
}

/// Delete the files in `dir` whose stem is not in `kept`.
fn sweep(dir: &Path, kept: &HashSet<String>) {
    let Ok(listing) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in listing.flatten() {
        let path = entry.path();
        let wanted = path
            .file_stem()
            .and_then(|name| name.to_str())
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
    use server::stream::stream_buffer::Captured;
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
}
