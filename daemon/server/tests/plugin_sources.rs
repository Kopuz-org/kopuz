//! The official plugins, run end to end: the embedded component, loaded by the
//! plugin host, answering through the `MediaSource` facade against a fake
//! server on a local port. What a plugin does on the wire and what the host
//! makes of its answer are both covered without a real account.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use config::{MusicServer, MusicService};
use db::Source;
use server::source::{self, AuthOutcome, MixBasis, MixSeed, PlaylistOps, SourceError};
use server::sources::Sources;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn unique_db() -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("kopuz-plugin-source-{}-{seq}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("kopuz.db")
}

/// A canned answer per request path; anything else is a 404.
struct FakeServer {
    url: String,
    /// Each request's path and query, in arrival order.
    requests: Arc<Mutex<Vec<String>>>,
    routes: Arc<Mutex<HashMap<&'static str, (u16, String)>>>,
}

impl FakeServer {
    async fn start(routes: HashMap<&'static str, (u16, String)>) -> Self {
        Self::start_on("127.0.0.1", routes).await
    }

    async fn start_on(host: &str, routes: HashMap<&'static str, (u16, String)>) -> Self {
        let listener = tokio::net::TcpListener::bind((host, 0))
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        let routes = Arc::new(Mutex::new(routes));
        let served = Arc::clone(&routes);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = vec![0u8; 16 * 1024];
                let read = stream.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
                let target = request
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_string();
                seen.lock().unwrap().push(target.clone());
                let path = target.split('?').next().unwrap_or_default();
                let (status, body) = served
                    .lock()
                    .unwrap()
                    .get(path)
                    .cloned()
                    .unwrap_or((404, String::new()));
                let reply = if (300..400).contains(&status) {
                    format!(
                        "HTTP/1.1 {status} Redirect\r\nLocation: {body}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else {
                    format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                };
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        });
        Self {
            url: format!("http://{address}"),
            requests,
            routes,
        }
    }

    /// Answers `path` from now on, as a server that came back up would.
    fn answer(&self, path: &'static str, reply: (u16, String)) {
        self.routes.lock().unwrap().insert(path, reply);
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

fn subsonic_ok(data: serde_json::Value) -> (u16, String) {
    let mut response = serde_json::json!({ "status": "ok", "version": "1.16.1" });
    if let (Some(response), Some(data)) = (response.as_object_mut(), data.as_object()) {
        response.extend(data.clone());
    }
    (
        200,
        serde_json::json!({ "subsonic-response": response }).to_string(),
    )
}

fn sources_for(service: MusicService, url: &str) -> (Sources, Source) {
    let mut server = MusicServer::new_with_service("test".into(), url.into(), service);
    server.access_token = Some("hunter2".into());
    server.user_id = Some("someone".into());
    let mut sources = Sources::default();
    sources.set_active_server(server);
    let active = sources.active.clone();
    (sources, active)
}

fn subsonic_library() -> HashMap<&'static str, (u16, String)> {
    HashMap::from([
        ("/rest/ping.view", subsonic_ok(serde_json::json!({}))),
        (
            "/rest/getArtists.view",
            subsonic_ok(serde_json::json!({
                "artists": { "index": [{ "artist": [{ "id": "ar-1", "name": "Ada", "coverArt": "ar-1" }] }] }
            })),
        ),
        (
            "/rest/getAlbumList2.view",
            subsonic_ok(serde_json::json!({
                "albumList2": { "album": [{
                    "id": "al-1", "name": "First", "artist": "Ada", "artistId": "ar-1",
                    "year": 2001, "genre": "Jazz", "coverArt": "al-1"
                }] }
            })),
        ),
        (
            "/rest/getAlbum.view",
            subsonic_ok(serde_json::json!({
                "album": { "song": [
                    { "id": "s-1", "title": "One", "duration": 61, "track": 1, "bitRate": 320 },
                    { "id": "s-2", "title": "Two", "artist": "Boris", "duration": 62, "track": 2 }
                ] }
            })),
        ),
        (
            "/rest/updatePlaylist.view",
            subsonic_ok(serde_json::json!({})),
        ),
    ])
}

#[tokio::test(flavor = "multi_thread")]
async fn the_subsonic_plugin_syncs_a_library_through_the_facade() {
    let server = FakeServer::start(subsonic_library()).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    let caps = src.capabilities();
    assert!(caps.sync && caps.downloads && caps.play_queue);
    assert!(caps.radio.track && caps.radio.playlist);
    assert_eq!(caps.playlists, PlaylistOps::Reorder);
    assert!(caps.ratings);

    assert_eq!(src.validate().await, AuthOutcome::Valid);

    let library = src.fetch_library().await.expect("library");
    assert_eq!(library.albums.len(), 1);
    let album = &library.albums[0];
    assert_eq!(album.id, "subsonic:al-1");
    assert_eq!(album.genre, "Jazz");
    assert_eq!(album.year, 2001);

    let titles: Vec<_> = library.tracks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["One", "Two"]);
    let first = &library.tracks[0];
    assert_eq!(first.id.uid(), "subsonic:s-1");
    assert_eq!(first.album_id, "subsonic:al-1");
    assert_eq!(
        first.artist, "Ada",
        "a song without an artist takes the album's"
    );
    assert_eq!(first.album, "First");
    assert_eq!(first.bitrate, 320);
    assert_eq!(library.tracks[1].artist, "Boris");
    assert_eq!(library.artists.len(), 1);
    assert_eq!(library.artists[0].0.id.as_deref(), Some("ar-1"));

    let every_request_signed = server
        .requests()
        .iter()
        .all(|request| request.contains("u=someone") && request.contains("t="));
    assert!(every_request_signed, "{:?}", server.requests());
    assert!(
        !server.requests().iter().any(|r| r.contains("hunter2")),
        "the password is hashed, never sent"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_custom_server_files_its_items_under_its_own_service() {
    let server = FakeServer::start(subsonic_library()).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Custom, &server.url);
    let src = source::resolve(db, &sources, &active);

    let library = src.fetch_library().await.expect("library");
    assert_eq!(library.albums[0].id, "custom:al-1");
    assert_eq!(library.tracks[0].id.uid(), "custom:s-1");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_sign_in_reads_as_expired_and_a_dead_server_as_unreachable() {
    let refused = FakeServer::start(HashMap::from([(
        "/rest/ping.view",
        (
            200,
            r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"Wrong username or password"}}}"#.to_string(),
        ),
    )]))
    .await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &refused.url);
    let src = source::resolve(db.clone(), &sources, &active);
    assert_eq!(src.validate().await, AuthOutcome::Expired);

    let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let address = closed.local_addr().expect("address");
    drop(closed);
    let (sources, active) = sources_for(MusicService::Subsonic, &format!("http://{address}"));
    let src = source::resolve(db, &sources, &active);
    assert_eq!(src.validate().await, AuthOutcome::Unreachable);
    assert_eq!(
        src.fetch_playlists().await.err(),
        Some(SourceError::Connectivity)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_in_goes_through_the_plugin() {
    let server = FakeServer::start(subsonic_library()).await;
    let client =
        server::provider::ProviderClient::new(MusicService::Subsonic, server.url.clone(), "dev");
    let session = client.login("someone", "hunter2").await.expect("signed in");
    assert_eq!(session.access_token, "hunter2");
    assert_eq!(session.user_id, "someone");

    let refused =
        FakeServer::start(HashMap::from([("/rest/ping.view", (401, String::new()))])).await;
    let client = server::provider::ProviderClient::new(MusicService::Subsonic, refused.url, "dev");
    assert_eq!(
        client.login("someone", "wrong").await.err(),
        Some(SourceError::Auth)
    );
}

/// Skipped where 127.0.0.2 is not a loopback address, as on macOS by default.
#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_off_the_configured_server_is_refused() {
    if std::net::TcpListener::bind(("127.0.0.2", 0)).is_err() {
        return;
    }
    let elsewhere = FakeServer::start_on(
        "127.0.0.2",
        HashMap::from([("/v1/account", (200, r#"{"account":{"id":1}}"#.to_string()))]),
    )
    .await;
    let bouncing = FakeServer::start(HashMap::from([(
        "/v1/account",
        (302, format!("{}/v1/account", elsewhere.url)),
    )]))
    .await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Clippsly, &bouncing.url);
    let src = source::resolve(db, &sources, &active);

    assert_ne!(src.validate().await, AuthOutcome::Valid);
    assert_eq!(bouncing.requests().len(), 1);
    assert!(
        elsewhere.requests().is_empty(),
        "the plugin never reached a host its manifest does not allow"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_playlist_add_lands_on_the_server_and_in_the_cache() {
    let server = FakeServer::start(subsonic_library()).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db.clone(), &sources, &active);

    db.upsert_playlist_meta(&active, "pl-1", "Mix", None, None)
        .await
        .unwrap();
    let landed = src
        .add_to_playlist("pl-1", &["s-1".into(), "s-2".into()])
        .await
        .expect("added");
    assert_eq!(landed, ["s-1", "s-2"]);
    let adds: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|r| r.starts_with("/rest/updatePlaylist.view") && r.contains("songIdToAdd"))
        .collect();
    assert_eq!(adds.len(), 1);
    assert!(adds[0].contains("songIdToAdd=s-1") && adds[0].contains("songIdToAdd=s-2"));

    let store = db.load_playlists(&active).await.unwrap();
    let playlist = store
        .playlists
        .iter()
        .find(|p| p.id == "pl-1")
        .expect("playlist cached");
    assert_eq!(playlist.tracks, ["s-1", "s-2"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_playlist_delete_lands_on_the_server() {
    let mut routes = subsonic_library();
    routes.insert(
        "/rest/deletePlaylist.view",
        subsonic_ok(serde_json::json!({})),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db.clone(), &sources, &active);

    src.delete_remote_playlist("pl-1").await.expect("deleted");

    let deletes: Vec<String> = server
        .requests()
        .into_iter()
        .filter(|r| r.starts_with("/rest/deletePlaylist.view"))
        .collect();
    assert_eq!(deletes.len(), 1, "requests: {:?}", server.requests());
    assert!(deletes[0].contains("id=pl-1"), "{}", deletes[0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_custom_server_reports_ratings_too() {
    let server = FakeServer::start(subsonic_library()).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Custom, &server.url);

    assert!(
        source::resolve(db, &sources, &active)
            .capabilities()
            .ratings
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rating_lands_on_the_server() {
    let mut routes = subsonic_library();
    routes.insert("/rest/setRating.view", subsonic_ok(serde_json::json!({})));
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    src.set_rating("s-1", 4).await.expect("rated");
    src.set_rating("s-1", 0).await.expect("cleared");

    let ratings: Vec<String> = server
        .requests()
        .into_iter()
        .filter(|r| r.starts_with("/rest/setRating.view"))
        .collect();
    assert_eq!(ratings.len(), 2, "requests: {:?}", server.requests());
    assert!(ratings[0].contains("id=s-1") && ratings[0].contains("rating=4"));
    assert!(ratings[1].contains("rating=0"), "{}", ratings[1]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sync_reports_the_servers_play_stats() {
    let mut routes = subsonic_library();
    routes.insert(
        "/rest/getAlbum.view",
        subsonic_ok(serde_json::json!({
            "album": { "song": [{
                "id": "s-1", "title": "One", "playCount": 3,
                "played": "2026-11-20T18:04:11.123Z", "userRating": 5
            }] }
        })),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    let library = src.fetch_library().await.expect("library");

    assert_eq!(library.tracks.len(), 1);
    assert_eq!(library.tracks[0].id.uid(), "subsonic:s-1");
    assert_eq!(
        library.track_stats,
        [db::ServerTrackStats {
            track_key: "s-1".into(),
            play_count: Some(3),
            last_played_at: Some(1_795_197_851),
            rating: Some(5),
        }]
    );
    assert!(
        server
            .requests()
            .iter()
            .any(|r| r.starts_with("/rest/getAlbum.view"))
    );
}
#[tokio::test(flavor = "multi_thread")]
async fn artist_info_comes_back_as_plain_text_with_the_servers_image() {
    let mut routes = subsonic_library();
    routes.insert(
        "/rest/getArtistInfo2.view",
        subsonic_ok(serde_json::json!({
            "artistInfo2": {
                "biography": "Jazz &amp; more. <a href=\"https://www.last.fm/music/Ada\">Read more on Last.fm</a>",
                "lastFmUrl": "https://www.last.fm/music/Ada",
                "largeImageUrl": "https://img.test/large.jpg",
                "mediumImageUrl": "https://img.test/medium.jpg",
                "similarArtist": [{ "id": "ar-2", "name": "Boris" }]
            }
        })),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    assert!(src.capabilities().artist_info);
    let info = src
        .fetch_artist_info("ar-1")
        .await
        .expect("answered")
        .expect("has info");

    assert_eq!(info.biography.as_deref(), Some("Jazz & more."));
    assert_eq!(info.link.as_deref(), Some("https://www.last.fm/music/Ada"));
    assert_eq!(info.similar.len(), 1);
    assert_eq!(info.similar[0].name, "Boris");
    assert_eq!(info.similar[0].id.as_deref(), Some("ar-2"));
    // The native source hands the server's URL on as it is; a cover ref reads it the same as `directurl:`.
    assert_eq!(info.image.as_deref(), Some("https://img.test/large.jpg"));

    let asked = server
        .requests()
        .into_iter()
        .find(|r| r.starts_with("/rest/getArtistInfo2.view"))
        .expect("asked");
    assert!(
        asked.contains("id=ar-1") && asked.contains("count=20"),
        "{asked}"
    );
    assert!(asked.contains("includeNotPresent=false"), "{asked}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_artist_without_a_biography_has_no_info() {
    let mut routes = subsonic_library();
    routes.insert(
        "/rest/getArtistInfo2.view",
        subsonic_ok(serde_json::json!({ "artistInfo2": { "biography": "" } })),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    assert_eq!(src.fetch_artist_info("ar-1").await.expect("answered"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_servers_internet_radio_stations_are_listed() {
    let mut routes = subsonic_library();
    routes.insert(
        "/rest/getInternetRadioStations.view",
        subsonic_ok(serde_json::json!({
            "internetRadioStations": { "internetRadioStation": [
                { "id": "r-1", "name": "Jazz FM", "streamUrl": "http://radio.test/jazz", "homePageUrl": "http://radio.test" },
                { "id": "r-2", "name": "Bare", "streamUrl": "http://radio.test/bare" }
            ] }
        })),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Custom, &server.url);
    let src = source::resolve(db, &sources, &active);

    assert!(src.capabilities().radio_stations);
    let stations = src.fetch_radio_stations().await.expect("listed");

    assert_eq!(stations.len(), 2);
    assert_eq!(stations[0].id, "r-1");
    assert_eq!(stations[0].stream_url, "http://radio.test/jazz");
    assert_eq!(stations[0].homepage.as_deref(), Some("http://radio.test"));
    assert_eq!(stations[1].homepage, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn playlist_radio_plays_what_sounds_like_the_playlist() {
    let song = |id: &str| serde_json::json!({ "id": id, "title": id });
    let mut routes = subsonic_library();
    routes.insert(
        "/rest/getPlaylist.view",
        subsonic_ok(serde_json::json!({
            "playlist": { "id": "pl-1", "entry": [song("s-1"), song("s-2")] }
        })),
    );
    routes.insert(
        "/rest/getOpenSubsonicExtensions.view",
        subsonic_ok(serde_json::json!({
            "openSubsonicExtensions": [{ "name": "sonicSimilarity", "versions": [1] }]
        })),
    );
    // Every seed hears the same neighbours, one of them already on the playlist.
    routes.insert(
        "/rest/getSonicSimilarTracks.view",
        subsonic_ok(serde_json::json!({
            "sonicMatch": [
                { "entry": song("s-2"), "similarity": 0.9 },
                { "entry": song("s-9"), "similarity": 0.8 },
                { "entry": song("s-8"), "similarity": 0.7 }
            ]
        })),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db.clone(), &sources, &active);

    assert!(
        src.capabilities().radio.playlist,
        "playlist radio is offered"
    );
    let page = src.start_playlist_radio("pl-1").await.expect("a mix");

    let keys: Vec<String> = page
        .tracks
        .iter()
        .map(|t| t.id.key().into_owned())
        .collect();
    assert_eq!(keys, ["s-9", "s-8"], "new songs only, each once");
    let asked = server
        .requests()
        .iter()
        .filter(|r| r.starts_with("/rest/getSonicSimilarTracks.view"))
        .count();
    assert_eq!(asked, 2, "one sonic lookup per seed");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_album_mix_follows_the_sonic_neighbours_of_its_songs() {
    let song = |id: &str| serde_json::json!({ "id": id, "title": id });
    let mut routes = mix_routes(true);
    routes.insert(
        "/rest/getSonicSimilarTracks.view",
        subsonic_ok(serde_json::json!({
            "sonicMatch": [
                { "entry": song("s-1"), "similarity": 0.9 },
                { "entry": song("s-9"), "similarity": 0.8 }
            ]
        })),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    let caps = src.capabilities();
    assert!(caps.radio.album && caps.radio.artist && caps.radio.tracks);
    let page = src
        .start_mix(MixSeed::Album, &["al-1".to_string()])
        .await
        .expect("a mix");

    assert_eq!(
        keys_of(&page),
        ["s-9"],
        "the album's own songs are left out"
    );
    assert_eq!(page.basis, Some(MixBasis::Sonic));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_artist_mix_reads_the_artists_albums() {
    let song = |id: &str| serde_json::json!({ "id": id, "title": id });
    let mut routes = mix_routes(true);
    routes.insert(
        "/rest/getArtist.view",
        subsonic_ok(serde_json::json!({
            "artist": { "id": "ar-1", "name": "Ada", "album": [{ "id": "al-1", "name": "First" }] }
        })),
    );
    routes.insert(
        "/rest/getSonicSimilarTracks.view",
        subsonic_ok(serde_json::json!({
            "sonicMatch": [{ "entry": song("s-9"), "similarity": 0.8 }]
        })),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    let page = src
        .start_mix(MixSeed::Artist, &["ar-1".to_string()])
        .await
        .expect("a mix");

    assert_eq!(keys_of(&page), ["s-9"]);
    assert_eq!(page.basis, Some(MixBasis::Sonic));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_sonic_lookup_falls_back_to_tags_and_says_so() {
    let song = |id: &str| serde_json::json!({ "id": id, "title": id });
    let mut routes = mix_routes(true);
    routes.insert(
        "/rest/getSimilarSongs.view",
        subsonic_ok(serde_json::json!({
            "similarSongs": { "song": [song("s-7"), song("s-1")] }
        })),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    let page = src
        .start_mix(MixSeed::Tracks, &["s-1".to_string()])
        .await
        .expect("a mix");

    assert_eq!(keys_of(&page), ["s-7"], "the seed is left out");
    assert_eq!(page.basis, Some(MixBasis::Metadata));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_sonic_similarity_gives_no_basis() {
    let song = |id: &str| serde_json::json!({ "id": id, "title": id });
    let mut routes = mix_routes(false);
    routes.insert(
        "/rest/getSimilarSongs.view",
        subsonic_ok(serde_json::json!({ "similarSongs": { "song": [song("s-7")] } })),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    let page = src
        .start_mix(MixSeed::Tracks, &["s-1".to_string()])
        .await
        .expect("a mix");

    assert_eq!(keys_of(&page), ["s-7"]);
    assert_eq!(page.basis, None);
    let radio = src.start_radio("s-1").await.expect("a radio");
    assert_eq!(radio.basis, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sonic_path_asks_for_both_ends_and_a_count() {
    let song = |id: &str| serde_json::json!({ "id": id, "title": id });
    let mut routes = mix_routes(true);
    routes.insert(
        "/rest/findSonicPath.view",
        subsonic_ok(serde_json::json!({
            "sonicMatch": [
                { "entry": song("s-1"), "similarity": 1.0 },
                { "entry": song("s-5"), "similarity": 0.8 },
                { "entry": song("s-2"), "similarity": 1.0 }
            ]
        })),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    assert!(src.capabilities().sonic_path);
    let page = src.sonic_path("s-1", "s-2", 25).await.expect("a path");

    assert_eq!(keys_of(&page), ["s-1", "s-5", "s-2"]);
    assert_eq!(page.basis, Some(MixBasis::Sonic));
    let requests = server.requests();
    let asked = requests
        .iter()
        .find(|r| r.starts_with("/rest/findSonicPath.view"))
        .expect("asked");
    for param in ["startSongId=s-1", "endSongId=s-2", "count=25"] {
        assert!(asked.contains(param), "{param} in {asked}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sonic_path_needs_the_extension() {
    let server = FakeServer::start(mix_routes(false)).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    let err = src.sonic_path("s-1", "s-2", 25).await.unwrap_err();
    assert!(matches!(err, SourceError::Unsupported(_)), "{err:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_extension_probe_is_asked_again() {
    // The server is up for everything but the extension list, as after a timeout.
    let mut routes = mix_routes(true);
    let advertised = routes.insert("/rest/getOpenSubsonicExtensions.view", (503, String::new()));
    routes.insert(
        "/rest/findSonicPath.view",
        subsonic_ok(serde_json::json!({
            "sonicMatch": [{ "entry": { "id": "s-1", "title": "s-1" }, "similarity": 1.0 }]
        })),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    let err = src.sonic_path("s-1", "s-2", 25).await.unwrap_err();
    assert!(matches!(err, SourceError::Unsupported(_)), "{err:?}");

    server.answer(
        "/rest/getOpenSubsonicExtensions.view",
        advertised.expect("advertised"),
    );
    let page = src.sonic_path("s-1", "s-2", 25).await;
    assert!(page.is_ok(), "the probe is retried, got {:?}", page.err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_answers_it_has_no_extensions_is_asked_once() {
    // A plain Subsonic server answers the probe with an error of its own rather than a list.
    let mut routes = subsonic_library();
    routes.insert(
        "/rest/getOpenSubsonicExtensions.view",
        (
            200,
            serde_json::json!({ "subsonic-response": {
                "status": "failed", "version": "1.16.1",
                "error": { "code": 70, "message": "Not found" }
            } })
            .to_string(),
        ),
    );
    let server = FakeServer::start(routes).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, &server.url);
    let src = source::resolve(db, &sources, &active);

    for _ in 0..2 {
        let err = src.sonic_path("s-1", "s-2", 25).await.unwrap_err();
        assert!(matches!(err, SourceError::Unsupported(_)), "{err:?}");
    }
    let probes = server
        .requests()
        .iter()
        .filter(|r| r.starts_with("/rest/getOpenSubsonicExtensions.view"))
        .count();
    assert_eq!(probes, 1, "the server's answer is kept");
}

fn mix_routes(extension: bool) -> HashMap<&'static str, (u16, String)> {
    let mut routes = subsonic_library();
    let advertised = if extension {
        serde_json::json!([{ "name": "sonicSimilarity", "versions": [1] }])
    } else {
        serde_json::json!([])
    };
    routes.insert(
        "/rest/getOpenSubsonicExtensions.view",
        subsonic_ok(serde_json::json!({ "openSubsonicExtensions": advertised })),
    );
    routes
}

fn keys_of(page: &source::RadioPage) -> Vec<String> {
    page.tracks
        .iter()
        .map(|t| t.id.key().into_owned())
        .collect()
}

#[test]
fn every_built_in_service_has_a_plugin() {
    let registry = server::plugins::registry();
    for service in MusicService::ALL {
        let plugin = registry
            .for_service(service.id())
            .unwrap_or_else(|| panic!("no plugin serves {}", service.id()));
        let native = matches!(
            service,
            MusicService::Jellyfin
                | MusicService::Subsonic
                | MusicService::Custom
                | MusicService::YtMusic
                | MusicService::AppleMusic
                | MusicService::Spotify
                | MusicService::Plex
                | MusicService::Nextcloud
                | MusicService::Smb
                | MusicService::AudioCd
        );
        assert_eq!(plugin.is_native(), native, "{}", service.id());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_resolve_is_returned_not_retried_by_the_load() {
    // The server has no stream for the track, so the Clippsly plugin's resolve fails.
    let server = FakeServer::start(HashMap::new()).await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Clippsly, &server.url);
    let src = source::resolve(db, &sources, &active);

    let opened = src
        .open_stream("7", config::StreamQuality::High, None)
        .await;
    assert!(
        opened.is_err(),
        "the resolve error is the load's answer, not Unopened, got {:?}",
        opened.ok().map(|_| "an opened stream")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plain_stream_comes_back_resolved_so_the_load_asks_once() {
    let server = FakeServer::start(HashMap::from([(
        "/v1/tracks/7/stream",
        (
            200,
            serde_json::json!({ "stream": { "url": "/media/7.mp3", "bitrate": 320 } }).to_string(),
        ),
    )]))
    .await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Clippsly, &server.url);
    let src = source::resolve(db, &sources, &active);

    let opened = src
        .open_stream("7", config::StreamQuality::High, None)
        .await;
    let Ok(server::source::Opened::Resolved(info)) = opened else {
        panic!("expected the resolved stream, got {:?}", opened.err());
    };
    assert_eq!(info.url, format!("{}/media/7.mp3", server.url));
    assert_eq!(server.requests().len(), 1, "resolved once");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subsonic_stream_is_left_to_the_load_to_resolve() {
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Subsonic, "http://music.test");
    let src = source::resolve(db, &sources, &active);

    let opened = src
        .open_stream("s-1", config::StreamQuality::High, None)
        .await;
    assert!(matches!(opened, Ok(server::source::Opened::Unopened)));
    let info = src
        .resolve_stream("s-1", config::StreamQuality::High)
        .await
        .expect("a stream URL");
    assert!(info.url.contains("/rest/stream.view"), "{}", info.url);
}

#[tokio::test(flavor = "multi_thread")]
async fn clippsly_playlists_sync_through_the_plugin() {
    let server = FakeServer::start(HashMap::from([
        (
            "/v1/playlists",
            (
                200,
                serde_json::json!({
                    "success": true,
                    "playlists": [{ "playlist_id": 4, "user_id": 1, "playlist_name": "Road" }]
                })
                .to_string(),
            ),
        ),
        (
            "/v1/playlists/4",
            (
                200,
                serde_json::json!({
                    "success": true,
                    "playlist": {
                        "playlist_id": 4,
                        "playlist_name": "Road",
                        "tracks": [
                            { "id": 12, "title": "First", "artist": "Ada", "is_explicit": true },
                            { "id": 11, "title": "Second", "artist": "Bo" }
                        ]
                    }
                })
                .to_string(),
            ),
        ),
    ]))
    .await;
    let db = db::init(&unique_db()).await.unwrap();
    let (sources, active) = sources_for(MusicService::Clippsly, &server.url);
    let src = source::resolve(db, &sources, &active);

    assert_eq!(src.capabilities().playlists, PlaylistOps::Reorder);
    let playlists = src.fetch_playlists().await.expect("playlists");
    assert_eq!(playlists.len(), 1);
    assert_eq!(
        (playlists[0].id.as_str(), playlists[0].name.as_str()),
        ("4", "Road")
    );
    let tracks = src.fetch_playlist_entries("4").await.expect("entries");
    let titles: Vec<&str> = tracks.iter().map(|track| track.title.as_str()).collect();
    assert_eq!(titles, ["First", "Second"]);
    assert!(tracks[0].explicit);
    assert_eq!(tracks[1].id.key(), "11");
}
