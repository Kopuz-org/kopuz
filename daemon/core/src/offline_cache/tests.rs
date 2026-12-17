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
    let cache = OfflineCache::load_with(&db, dir.path().join("offline-cache"), &settings, fetcher)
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

    let reloaded = OfflineCache::load(&fixture.db, fixture.cache_dir(), &settings(true, 10 * MB))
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
