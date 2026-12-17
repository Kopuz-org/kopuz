use super::*;
use server::source::{Capabilities, MediaSource, SourceError};

/// A local source that claims ratings and answers `set_rating` as told.
/// It logs what it accepts; an answer for `slow` stars comes late.
struct Rater {
    inner: Box<dyn MediaSource>,
    accept: bool,
    ratings: bool,
    slow: Option<u8>,
    accepted: std::sync::Mutex<Vec<u8>>,
}

#[async_trait::async_trait]
impl MediaSource for Rater {
    fn source(&self) -> &config::Source {
        self.inner.source()
    }
    fn db(&self) -> &db::Db {
        self.inner.db()
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            ratings: self.ratings,
            ..self.inner.capabilities()
        }
    }
    async fn add_to_playlist(&self, id: &str, keys: &[String]) -> Result<Vec<String>, SourceError> {
        self.inner.add_to_playlist(id, keys).await
    }
    async fn create_playlist(&self, name: &str, keys: &[String]) -> Result<String, SourceError> {
        self.inner.create_playlist(name, keys).await
    }
    async fn remove_from_playlist(
        &self,
        id: &str,
        track: &Track,
        position: usize,
    ) -> Result<(), SourceError> {
        self.inner.remove_from_playlist(id, track, position).await
    }
    async fn resolve_stream(
        &self,
        key: &str,
        quality: config::StreamQuality,
    ) -> Result<server::source::StreamInfo, SourceError> {
        self.inner.resolve_stream(key, quality).await
    }
    async fn validate(&self) -> server::source::AuthOutcome {
        self.inner.validate().await
    }
    async fn fetch_favorites(&self) -> Result<Vec<String>, SourceError> {
        self.inner.fetch_favorites().await
    }
    async fn push_favorite(&self, key: &str, on: bool) -> Result<(), SourceError> {
        self.inner.push_favorite(key, on).await
    }
    async fn set_rating(&self, _: &str, stars: u8) -> Result<(), SourceError> {
        if !self.accept {
            return Err(SourceError::Connectivity);
        }
        self.accepted.lock().expect("log").push(stars);
        if self.slow == Some(stars) {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        Ok(())
    }
}

fn unlocked() -> tokio::sync::Mutex<()> {
    tokio::sync::Mutex::new(())
}

async fn rater(dir: &tempfile::TempDir, accept: bool, ratings: bool) -> Rater {
    let database = db::init(&dir.path().join("rating.db")).await.expect("db");
    Rater {
        inner: server::source::local(database, config::Source::default()),
        accept,
        ratings,
        slow: None,
        accepted: std::sync::Mutex::default(),
    }
}

async fn stored(source: &Rater) -> HashMap<String, u8> {
    source
        .db()
        .server_ratings(source.source())
        .await
        .expect("ratings")
}

#[tokio::test]
async fn a_rating_the_source_took_is_stored_and_zero_clears_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = rater(&dir, true, true).await;

    rate_track(&unlocked(), &source, "t1", 4)
        .await
        .expect("rate");
    assert_eq!(stored(&source).await.get("t1"), Some(&4));

    rate_track(&unlocked(), &source, "t1", 0)
        .await
        .expect("clear");
    assert!(stored(&source).await.is_empty());
}

#[tokio::test]
async fn two_quick_ratings_end_on_the_same_stars_in_both_places() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = Rater {
        slow: Some(1),
        ..rater(&dir, true, true).await
    };
    let lock = tokio::sync::Mutex::new(());

    // The source takes 1, then 5, but answers 1 last.
    let first = rate_track(&lock, &source, "t1", 1);
    let second = async {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        rate_track(&lock, &source, "t1", 5).await
    };
    let (first, second) = tokio::join!(first, second);
    first.expect("rate 1");
    second.expect("rate 5");

    let last = *source
        .accepted
        .lock()
        .expect("log")
        .last()
        .expect("accepted");
    assert_eq!(stored(&source).await.get("t1"), Some(&last));
}

#[tokio::test]
async fn a_rating_the_source_refused_stores_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = rater(&dir, false, true).await;

    assert!(rate_track(&unlocked(), &source, "t1", 4).await.is_err());
    assert!(stored(&source).await.is_empty());
}

#[tokio::test]
async fn too_many_stars_or_no_capability_is_refused_before_the_source() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = rater(&dir, true, true).await;
    let error = rate_track(&unlocked(), &source, "t1", 6)
        .await
        .expect_err("six stars");
    assert_eq!(error.code, api::ErrorCode::InvalidInput);

    let plain = rater(&dir, true, false).await;
    let error = rate_track(&unlocked(), &plain, "t1", 3)
        .await
        .expect_err("no ratings");
    assert_eq!(error.code, api::ErrorCode::Unsupported);
    assert!(stored(&plain).await.is_empty());
}

fn synced(text: &str) -> server::lyrics::LyricLine {
    server::lyrics::LyricLine {
        start_time: 1.0,
        end_time: None,
        text: text.into(),
        chunks: Vec::new(),
        parent_line_index: None,
        background: false,
        opposite_turn: false,
    }
}

#[test]
fn lyrics_carry_a_reading_only_while_romanization_is_on() {
    let lyrics = server::lyrics::Lyrics::Synced(vec![synced("사랑해"), synced("love")]);

    let on = lyrics_view(lyrics.clone(), true);
    let readings: Vec<_> = on
        .synced
        .iter()
        .map(|line| line.romanized.clone())
        .collect();
    assert_eq!(readings, vec![Some("saranghae".to_string()), None]);

    let off = lyrics_view(lyrics, false);
    assert!(off.synced.iter().all(|line| line.romanized.is_none()));
}

#[test]
fn plain_lyrics_carry_one_reading_per_line() {
    let plain = server::lyrics::Lyrics::Plain("Привет\nhello".into());
    assert_eq!(
        lyrics_view(plain.clone(), true).plain_romanized,
        vec![Some("Privet".to_string()), None]
    );
    assert!(lyrics_view(plain, false).plain_romanized.is_empty());

    let latin = server::lyrics::Lyrics::Plain("hello\nworld".into());
    assert!(lyrics_view(latin, true).plain_romanized.is_empty());
}

fn track(n: usize, artist: &str) -> Track {
    Track {
        id: reader::TrackId::Local(std::path::PathBuf::from(format!("/lib/{n}.flac"))),
        cover: None,
        album_id: format!("album-{}", n % 2),
        title: format!("song {n}"),
        artist: artist.to_string(),
        album: format!("album {}", n % 2),
        duration: 60,
        khz: 44,
        bitrate: 320,
        bit_depth: 0,
        bpm: None,
        track_number: Some(n as u32),
        disc_number: None,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        credits: Vec::new(),
        artists: vec![],
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    }
}

async fn seeded_library() -> (tempfile::TempDir, LibraryService) {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("test.db"))
        .await
        .expect("db init");
    let source = config::Source::default();
    let tracks: Vec<Track> = (0..5)
        .map(|n| track(n, if n < 3 { "Ada" } else { "Boris" }))
        .collect();
    database
        .upsert_tracks(&source, &tracks)
        .await
        .expect("seed tracks");
    let cover_cache = dir.path().join("covers");
    let service = LibraryService::new(
        database,
        source,
        Arc::new(radio::registry::StationRegistry::default()),
        cover_cache,
    );
    (dir, service)
}

#[tokio::test]
async fn tracks_pages_and_searches_the_database() {
    let (_dir, library) = seeded_library().await;

    let page = library
        .tracks(
            TrackFilter::default(),
            Page {
                offset: 0,
                limit: 2,
            },
        )
        .await
        .expect("page");
    assert_eq!(page.total, 5);
    assert_eq!(page.items.len(), 2);

    let page = library
        .tracks(
            TrackFilter {
                search: Some("song 4".into()),
                ..Default::default()
            },
            Page::default(),
        )
        .await
        .expect("search");
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].title, "song 4");

    let ada = library
        .artists(api::ArtistQuery::default(), Page::default())
        .await
        .expect("artist grid")
        .artists
        .into_iter()
        .find(|artist| artist.name == "Ada")
        .expect("Ada is listed");
    let page = library
        .artist_tracks(&ada.key, Page::default())
        .await
        .expect("artist listing");
    assert_eq!(page.total, 3);
}

#[tokio::test]
async fn materialize_resolves_database_contexts() {
    let (_dir, library) = seeded_library().await;

    let tracks = library
        .materialize(&QueueContext::Album {
            id: "album-1".into(),
        })
        .await
        .expect("album context");
    assert_eq!(tracks.len(), 2);

    let tracks = library
        .materialize(&QueueContext::Tracks {
            keys: vec!["/lib/2.flac".into(), "/lib/0.flac".into()],
        })
        .await
        .expect("keys context");
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0].title, "song 2");
    assert_eq!(tracks[1].title, "song 0");

    let missing = library
        .materialize(&QueueContext::Album { id: "ghost".into() })
        .await
        .expect_err("unknown album");
    assert_eq!(missing.code, api::ErrorCode::NotFound);

    let missing = library
        .materialize(&QueueContext::Playlist { id: "ghost".into() })
        .await
        .expect_err("unknown playlist");
    assert_eq!(missing.code, api::ErrorCode::NotFound);

    let radio = library
        .materialize(&QueueContext::Radio {
            station_id: "st".into(),
            stream_id: "hi".into(),
        })
        .await
        .expect("radio context");
    assert_eq!(radio[0].duration, u64::MAX);
    assert_eq!(radio[0].title, "hi");
}

/// A row from a live listing is not in the database and is not a file on
/// disk, so without the transient cache it would silently vanish from a
/// queue built by key -- which is every queue the API can build.
#[tokio::test]
async fn materialize_resolves_a_track_the_database_has_never_seen() {
    let (_dir, library) = seeded_library().await;
    let remote = Track {
        id: reader::TrackId::Server {
            service: config::MusicService::YtMusic,
            item_id: "vid-1".into(),
        },
        cover: Some("https://example.com/art.jpg".into()),
        album_id: String::new(),
        title: "from the catalog".into(),
        artist: "Someone".into(),
        album: String::new(),
        duration: 200,
        khz: 44,
        bitrate: 128,
        bit_depth: 0,
        bpm: None,
        track_number: None,
        disc_number: None,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        credits: Vec::new(),
        artists: vec![],
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    };

    let unregistered = library
        .materialize(&QueueContext::Tracks {
            keys: vec!["vid-1".into()],
        })
        .await
        .expect_err("nothing can name an unregistered key without a catalog");
    assert_eq!(unregistered.code, api::ErrorCode::NotFound);

    library.register_transient(std::slice::from_ref(&remote));
    let tracks = library
        .materialize(&QueueContext::Tracks {
            keys: vec!["vid-1".into(), "/lib/0.flac".into()],
        })
        .await
        .expect("keys context");
    assert_eq!(tracks.len(), 2, "the catalog row joins the library one");
    assert_eq!(tracks[0].title, "from the catalog");
    assert_eq!(tracks[1].title, "song 0");
}

/// Skip explicit filters a queue built from stored rows, not only fetched ones.
#[tokio::test]
async fn a_stored_explicit_track_is_skipped_when_queued_from_the_library() {
    let (_dir, library) = seeded_library().await;
    let mut explicit = track(9, "Ada");
    explicit.explicit = true;
    library
        .db
        .upsert_tracks(&config::Source::default(), std::slice::from_ref(&explicit))
        .await
        .expect("store the explicit track");

    let tracks = library
        .materialize(&QueueContext::Tracks {
            keys: vec!["/lib/0.flac".into(), "/lib/9.flac".into()],
        })
        .await
        .expect("keys context");
    assert_eq!(
        tracks.iter().map(|t| t.explicit).collect::<Vec<_>>(),
        [false, true],
        "the flag survives the database"
    );
    let (kept, _) = crate::queue_model::without_explicit(tracks, None);
    assert_eq!(
        kept.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        ["song 0"]
    );
}

fn remote(id: &str) -> Track {
    Track {
        id: reader::TrackId::Server {
            service: config::MusicService::YtMusic,
            item_id: id.into(),
        },
        title: format!("remote {id}"),
        ..track(0, "Someone")
    }
}

/// Holds one album, playlist and track the library has never seen, and nothing else.
struct FakeCatalog;

#[async_trait::async_trait]
impl crate::catalog::CatalogQueue for FakeCatalog {
    async fn album_tracks(&self, id: &str) -> Result<Vec<Track>, ApiError> {
        match id {
            "MPREalbum" => Ok(vec![remote("a1"), remote("a2")]),
            _ => Err(ApiError::unsupported("album by ref")),
        }
    }

    async fn playlist_tracks(&self, id: &str) -> Result<Vec<Track>, ApiError> {
        match id {
            "PLcommunity" => Ok(vec![remote("p1"), remote("p2"), remote("p3")]),
            _ => Err(ApiError::not_found("that playlist has no tracks to play")),
        }
    }

    async fn track(&self, key: &str) -> Result<Option<Track>, ApiError> {
        Ok((key == "unseen").then(|| remote("unseen")))
    }

    async fn track_radio(&self, _key: &str) -> Result<RadioPage, ApiError> {
        Err(ApiError::unsupported("radio"))
    }

    async fn playlist_radio(&self, _id: &str) -> Result<RadioPage, ApiError> {
        Err(ApiError::unsupported("radio"))
    }

    async fn album_radio(&self, _id: &str) -> Result<RadioPage, ApiError> {
        Err(ApiError::unsupported("radio"))
    }

    async fn artist_radio(&self, _artist: &str) -> Result<RadioPage, ApiError> {
        Err(ApiError::unsupported("radio"))
    }

    async fn mix_radio(&self, _keys: &[String]) -> Result<RadioPage, ApiError> {
        Err(ApiError::unsupported("radio"))
    }

    async fn sonic_path(&self, _from: &str, _to: &str) -> Result<RadioPage, ApiError> {
        Err(ApiError::unsupported("sonic path"))
    }

    async fn more_radio(&self, _cursor: &str) -> Result<RadioPage, ApiError> {
        Err(ApiError::unsupported("radio"))
    }
}

async fn library_with_catalog() -> (tempfile::TempDir, LibraryService) {
    let (dir, library) = seeded_library().await;
    library.attach_catalog(Arc::new(FakeCatalog));
    (dir, library)
}

fn titles(tracks: &[Track]) -> Vec<&str> {
    tracks.iter().map(|track| track.title.as_str()).collect()
}

#[tokio::test]
async fn a_catalog_album_plays_by_its_id() {
    let (_dir, library) = library_with_catalog().await;

    let tracks = library
        .materialize(&QueueContext::Album {
            id: "MPREalbum".into(),
        })
        .await
        .expect("album the library does not hold");
    assert_eq!(titles(&tracks), ["remote a1", "remote a2"]);

    let held = library
        .materialize(&QueueContext::Album {
            id: "album-1".into(),
        })
        .await
        .expect("album the library holds");
    assert_eq!(held.len(), 2, "the library's own album is not looked up");

    let missing = library
        .materialize(&QueueContext::Album { id: "nope".into() })
        .await
        .expect_err("a source that cannot look it up has no such album");
    assert_eq!(missing.code, api::ErrorCode::NotFound);
}

#[tokio::test]
async fn an_unsaved_playlist_plays_by_its_id() {
    let (_dir, library) = library_with_catalog().await;

    let tracks = library
        .materialize(&QueueContext::Playlist {
            id: "PLcommunity".into(),
        })
        .await
        .expect("playlist the library does not hold");
    assert_eq!(titles(&tracks), ["remote p1", "remote p2", "remote p3"]);

    let missing = library
        .materialize(&QueueContext::Playlist { id: "ghost".into() })
        .await
        .expect_err("unknown playlist");
    assert_eq!(missing.code, api::ErrorCode::NotFound);
}

#[tokio::test]
async fn an_unseen_key_is_looked_up_or_refused() {
    let (_dir, library) = library_with_catalog().await;

    let tracks = library
        .materialize(&QueueContext::Tracks {
            keys: vec!["unseen".into(), "/lib/0.flac".into()],
        })
        .await
        .expect("the source names the unseen key");
    assert_eq!(titles(&tracks), ["remote unseen", "song 0"]);

    let refused = library
        .materialize(&QueueContext::Tracks {
            keys: vec!["/lib/0.flac".into(), "nobody".into()],
        })
        .await
        .expect_err("a key no one can name");
    assert_eq!(refused.code, api::ErrorCode::NotFound);
    assert!(refused.message.contains("nobody"), "{}", refused.message);
}

#[tokio::test]
async fn duplicate_track_keys_keep_every_entry_and_their_indices() {
    let (_dir, library) = library_with_catalog().await;
    let library = Arc::new(library);

    let keys = vec![
        "/lib/0.flac".into(),
        "/lib/1.flac".into(),
        "/lib/0.flac".into(),
        "/lib/2.flac".into(),
        "unseen".into(),
        "unseen".into(),
    ];
    let tracks = library
        .materialize(&QueueContext::Tracks { keys: keys.clone() })
        .await
        .expect("duplicate keys materialize");
    assert_eq!(
        titles(&tracks),
        [
            "song 0",
            "song 1",
            "song 0",
            "song 2",
            "remote unseen",
            "remote unseen",
        ]
    );

    let player = player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
        .expect("headless player");
    let session = SessionHandle::spawn_with_player(
        library.clone(),
        player,
        crate::PlaybackServices::default(),
    );
    session
        .set_queue(api::SetQueueRequest {
            mode: api::QueueMode::Replace,
            context: QueueContext::Tracks { keys },
            start_index: Some(3),
            shuffle: Some(false),
        })
        .await
        .expect("set queue");
    let window = session
        .queue_window(Page::default())
        .await
        .expect("queue window");
    assert_eq!(window.total, 6);
    assert_eq!(window.items[3].track.title, "song 2");
    let state = session.state();
    assert_eq!(state.queue.index, Some(3));
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("song 2")
    );
}

/// Offline mode on a source across the internet lists only songs with a copy here, and its search never leaves the library.
#[tokio::test]
async fn offline_mode_lists_only_songs_with_a_copy() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("test.db")).await.expect("db");
    let yt = config::Source::Server("yt".into());
    let songs: Vec<Track> = ["kept", "downloaded", "gone"]
        .iter()
        .enumerate()
        .map(|(n, id)| Track {
            album_id: format!("album-{n}"),
            ..remote(id)
        })
        .collect();
    database.upsert_tracks(&yt, &songs).await.expect("seed");
    database
        .set_playlist_tracks(
            &yt,
            "mix",
            &[
                "gone".into(),
                "kept".into(),
                "downloaded".into(),
                "kept".into(),
            ],
        )
        .await
        .expect("playlist");
    let download = dir.path().join("downloaded.webm");
    std::fs::write(&download, b"audio").expect("a download");
    database
        .set_offline_track("downloaded", Some(&download.to_string_lossy()))
        .await
        .expect("registered");
    let cache = crate::OfflineCache::load(
        &database,
        dir.path().join("cache"),
        &config::Settings::default(),
    )
    .await
    .expect("cache");
    cache
        .store(
            "kept",
            "yt",
            server::stream::stream_buffer::Captured {
                bytes: b"audio".to_vec(),
                content_type: Some("audio/webm".into()),
            },
        )
        .await
        .expect("cached");
    let offline = crate::OfflineIndex::load(&database)
        .await
        .expect("index")
        .with_cache(cache);
    let library = Arc::new(LibraryService::new(
        database,
        yt.clone(),
        Arc::new(radio::registry::StationRegistry::default()),
        dir.path().join("covers"),
    ));
    let player = player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
        .expect("headless player");
    let session = SessionHandle::spawn_with_player(
        library.clone(),
        player,
        crate::PlaybackServices {
            sources: Arc::new(server::sources::Sources {
                active: yt,
                ..Default::default()
            }),
            offline: offline.clone(),
            ..Default::default()
        },
    );
    library.attach_session(session.clone());
    let catalog = crate::CatalogService::new(library.db.clone(), session, library.clone());
    let titles = async |filter: TrackFilter| -> Vec<String> {
        let page = library.tracks(filter, Page::default()).await.expect("page");
        assert_eq!(page.total as usize, page.items.len());
        let mut titles: Vec<String> = page.items.into_iter().map(|row| row.title).collect();
        titles.sort();
        titles
    };
    assert_eq!(titles(TrackFilter::default()).await.len(), 3);
    let filtered = TrackFilter {
        offline: Some(true),
        ..TrackFilter::default()
    };
    assert_eq!(
        titles(filtered).await,
        ["remote downloaded", "remote kept"],
        "the filter works with offline mode off too"
    );

    offline.set_offline_mode(true);

    assert_eq!(
        titles(TrackFilter::default()).await,
        ["remote downloaded", "remote kept"]
    );
    let without = TrackFilter {
        offline: Some(false),
        ..TrackFilter::default()
    };
    assert!(titles(without).await.is_empty());
    let rows = library
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("page")
        .items;
    let kept = rows.iter().find(|row| row.key == "kept").expect("kept");
    assert!(kept.cached && !kept.offline);
    let downloaded = rows
        .iter()
        .find(|row| row.key == "downloaded")
        .expect("downloaded");
    assert!(downloaded.offline && !downloaded.cached);
    let album = library
        .album_tracks("album-2", Page::default())
        .await
        .expect("album");
    assert_eq!(album.total, 0, "gone has no copy");
    let found = library.search("remote").await.expect("search");
    assert_eq!(found.tracks.len(), 2);
    let keyed = library
        .tracks_by_keys(&["gone".to_string(), "kept".to_string()])
        .await
        .expect("by key");
    assert_eq!(keyed.len(), 1);
    let playlist = library
        .materialize(&QueueContext::Playlist { id: "mix".into() })
        .await
        .expect("offline playlist");
    assert_eq!(
        self::titles(&playlist),
        ["remote kept", "remote downloaded", "remote kept"]
    );

    let refused = catalog.catalog(None).await.expect_err("no live home");
    assert_eq!(refused.reason, Some(api::ErrorReason::OfflineMode));
    let request = |kind, id: &str| api::CatalogDetailRequest::new(kind, id.to_string());
    let refused = catalog
        .detail(request(api::CatalogItemKind::Album, "MPREalbum"))
        .await
        .expect_err("no live album");
    assert_eq!(refused.reason, Some(api::ErrorReason::OfflineMode));
    let artist = library
        .artists(api::ArtistQuery::default(), Page::default())
        .await
        .expect("artists")
        .artists
        .into_iter()
        .next()
        .expect("an artist with a copy");
    let page = catalog
        .detail(request(api::CatalogItemKind::Artist, &artist.key))
        .await
        .expect("the library's artist page");
    let mut shown: Vec<String> = page.tracks.into_iter().map(|row| row.title).collect();
    shown.sort();
    assert_eq!(shown, ["remote downloaded", "remote kept"]);
    let refused = catalog
        .detail(request(api::CatalogItemKind::Artist, "UCnowhere"))
        .await
        .expect_err("an artist the library does not file");
    assert_eq!(refused.reason, Some(api::ErrorReason::OfflineMode));
}

/// A plugin reads the audio of a catalog track the database has never seen,
/// once it is downloaded; a key nothing has made known is still no path.
#[tokio::test]
async fn audio_file_finds_the_copy_of_a_transient_track() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("test.db")).await.expect("db");
    let yt = config::Source::Server("yt".into());
    let download = dir.path().join("vid-1.webm");
    std::fs::write(&download, b"audio").expect("a download");
    let offline = crate::OfflineIndex::load(&database).await.expect("index");
    offline
        .set(
            &database,
            "vid-1",
            Some(download.to_string_lossy().into_owned()),
        )
        .await
        .expect("registered");
    let library = Arc::new(LibraryService::new(
        database,
        yt.clone(),
        Arc::new(radio::registry::StationRegistry::default()),
        dir.path().join("covers"),
    ));
    let player = player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
        .expect("headless player");
    let session = SessionHandle::spawn_with_player(
        library.clone(),
        player,
        crate::PlaybackServices {
            sources: Arc::new(server::sources::Sources {
                active: yt,
                ..Default::default()
            }),
            offline,
            ..Default::default()
        },
    );
    library.attach_session(session);

    library.register_transient(&[remote("vid-1")]);

    assert_eq!(
        library.audio_file("vid-1").await.expect("read"),
        Some(download)
    );
    assert_eq!(library.audio_file("unknown").await.expect("read"), None);
}
