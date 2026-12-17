use std::sync::Mutex;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;
use crate::subsonic::credits_of;

fn subsonic_ok(data: serde_json::Value) -> (u16, String) {
    let mut response = serde_json::json!({
        "status": "ok",
        "version": "1.16.1",
        "type": "navidrome",
        "serverVersion": "0.55.0",
        "openSubsonic": true
    });
    if let (Some(response), Some(data)) = (response.as_object_mut(), data.as_object()) {
        response.extend(data.clone());
    }
    (
        200,
        serde_json::json!({ "subsonic-response": response }).to_string(),
    )
}

async fn fake_subsonic(
    routes: HashMap<&'static str, (u16, String)>,
) -> (String, Arc<Mutex<Vec<(String, String, String)>>>) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::clone(&seen);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buffer = vec![0u8; 32 * 1024];
            let read = stream.read(&mut buffer).await.unwrap_or(0);
            let raw = String::from_utf8_lossy(&buffer[..read]).into_owned();
            let (head, body_part) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
            let mut words = head.split_whitespace();
            let method = words.next().unwrap_or_default().to_string();
            let target = words.next().unwrap_or_default().to_string();
            requests
                .lock()
                .unwrap()
                .push((method, target.clone(), body_part.to_string()));
            let path = target.split('?').next().unwrap_or_default();
            let (status, body) = routes.get(path).cloned().unwrap_or((404, String::new()));
            let reply = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes()).await;
        }
    });
    (format!("http://{address}"), seen)
}

async fn source_for(url: &str) -> SubsonicSource {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = db::init(&dir.path().join("test.db")).await.expect("db");
    std::mem::forget(dir);
    SubsonicSource::new(
        db,
        Source::Server("sub-1".into()),
        &ServerConn {
            service: MusicService::Subsonic,
            url: url.to_string(),
            token: "pw".into(),
            user_id: "alice".into(),
            device_id: "dev".into(),
            apple_music_storefront: String::new(),
            apple_music_language: String::new(),
            account: None,
            folders: Vec::new(),
            plugin_service: None,
        },
    )
}

#[test]
fn spread_takes_as_many_seeds_as_it_can() {
    let four = [0, 1, 2, 3];
    let ten: Vec<usize> = (0..10).collect();

    assert_eq!(spread(&four, 3), [&0, &1, &2]);
    assert_eq!(spread(&ten, 3), [&0, &3, &6]);
    assert_eq!(spread(&four[..2], 3), [&0, &1]);
    assert!(spread(&four, 0).is_empty());
    assert!(spread::<usize>(&[], 3).is_empty());
}

fn song(id: &str, album_id: Option<&str>) -> SubsonicSong {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "title": "Song",
        "album": "Album",
        "albumId": album_id,
        "artist": "Ada",
        "coverArt": "al-1_5f3a",
    }))
    .expect("valid Subsonic song")
}

#[test]
fn a_mix_is_sonic_if_any_seed_was_else_metadata_else_none() {
    let (sonic, meta) = (Some(MixBasis::Sonic), Some(MixBasis::Metadata));
    assert_eq!(strongest([meta, sonic, None]), sonic);
    assert_eq!(strongest([None, meta]), meta);
    assert_eq!(strongest([None, None]), None);
    assert_eq!(strongest([]), None);
}

#[test]
fn seeds_spread_over_the_whole_list() {
    let items: Vec<u32> = (0..10).collect();
    assert_eq!(spread(&items, 3), [&0, &3, &6]);
    assert_eq!(spread(&items[..2], 3), [&0, &1]);
}

#[test]
fn a_blend_leaves_out_its_seeds_and_repeats() {
    let seeds: HashSet<String> = ["a".to_string()].into();
    let lists = vec![
        vec![song("a", None), song("b", None), song("c", None)],
        vec![song("b", None), song("d", None)],
    ];
    let ids: Vec<String> = blend(&seeds, lists, 10).into_iter().map(|s| s.id).collect();
    assert_eq!(ids, ["b", "d", "c"]);
}

#[test]
fn a_biography_loses_its_markup_and_read_more_anchor() {
    let html = "Ada &amp; Co play <b>jazz</b>. <a target=\"_blank\" href=\"https://www.last.fm/music/Ada\" rel=\"nofollow\">Read more on Last.fm</a>";
    assert_eq!(plain_biography(html), "Ada & Co play jazz.");
    assert_eq!(plain_biography("<abbr>x</abbr> 1 < 2"), "x 1 < 2");
}

#[test]
fn a_biography_keeps_block_and_line_breaks_apart() {
    assert_eq!(
        plain_biography("<p>First.</p><p>Second.</p>"),
        "First.\nSecond."
    );
    assert_eq!(plain_biography("a<br>b<br/>c"), "a\nb\nc");
    assert_eq!(plain_biography("<p>One</p><br><p>Two</p>"), "One\nTwo");
    assert_eq!(plain_biography("<b>bo</b>ld"), "bold");
}

#[test]
fn a_biography_keeps_the_label_of_other_links() {
    let html = "Formed in <a href=\"/places/Paris\">Paris</a>.";
    assert_eq!(plain_biography(html), "Formed in Paris.");
}

#[test]
fn blend_interleaves_seeds_by_rank() {
    let ids = |songs: Vec<SubsonicSong>| songs.into_iter().map(|s| s.id).collect::<Vec<_>>();
    let lists = vec![
        vec![song("a1", None), song("a2", None)],
        vec![song("b1", None), song("b2", None)],
    ];

    assert_eq!(
        ids(blend(&HashSet::new(), lists, 10)),
        ["a1", "b1", "a2", "b2"]
    );
}

#[test]
fn an_album_keeps_one_id_and_its_cover_stays_an_unsigned_ref() {
    let first = song_to_track(MusicService::Custom, song("s1", Some("al-1")), None);
    let again = song_to_track(MusicService::Custom, song("s1", Some("al-1")), None);
    let sibling = song_to_track(MusicService::Custom, song("s2", Some("al-1")), None);
    assert_eq!(first.album_id, "custom:al-1");
    assert_eq!(first.album_id, again.album_id);
    assert_eq!(first.album_id, sibling.album_id);
    assert_eq!(first.cover, again.cover);
    assert_eq!(first.cover.as_deref(), Some("custom:al-1_5f3a"));
    assert_eq!(album_item_id(&first.album_id), "al-1");
}

#[test]
fn a_song_without_an_album_is_filed_under_no_album() {
    let track = song_to_track(MusicService::Subsonic, song("s1", None), None);
    assert_eq!(track.album_id, "");
}

#[test]
fn stored_album_refs_are_reduced_to_provider_ids() {
    assert_eq!(album_item_id("subsonic:album-42:urlhex_00"), "album-42");
    assert_eq!(album_item_id("custom:album-7"), "album-7");
    assert_eq!(album_item_id("already-raw"), "already-raw");
}

#[test]
fn playlist_cover_art_is_kept_as_an_id() {
    let playlist: SubsonicPlaylist = serde_json::from_value(serde_json::json!({
        "id": "playlist-1",
        "name": "Mix",
        "songCount": 3,
        "coverArt": "playlist-cover-1"
    }))
    .expect("valid Subsonic playlist");
    let meta = playlist_meta(MusicService::Subsonic, playlist);
    assert_eq!(meta.image_tag.as_deref(), Some("subsonic:playlist-cover-1"));

    let bare = playlist_meta(
        MusicService::Subsonic,
        SubsonicPlaylist {
            id: "playlist-2".into(),
            name: "Mix".into(),
            cover_art: None,
        },
    );
    assert!(bare.image_tag.is_none());
}

#[test]
fn open_subsonic_artists_credit_each_collaborator() {
    let song: SubsonicSong = serde_json::from_value(serde_json::json!({
        "id": "song-1",
        "title": "Collab",
        "artist": "Ada feat. Boris",
        "artistId": "joined",
        "artists": [{ "id": "ar-1", "name": "Ada" }, { "id": "ar-2", "name": "Boris" }]
    }))
    .expect("valid OpenSubsonic song");

    let credits = credits_of(&song, "Ada feat. Boris");
    let named: Vec<_> = credits
        .iter()
        .map(|credit| (credit.name.as_str(), credit.id.as_deref()))
        .collect();
    assert_eq!(named, [("Ada", Some("ar-1")), ("Boris", Some("ar-2"))]);
}

#[test]
fn plain_subsonic_song_keeps_its_one_credit() {
    let song: SubsonicSong = serde_json::from_value(serde_json::json!({
        "id": "song-1",
        "title": "Collab",
        "artist": "Ada feat. Boris",
        "artistId": "ar-9"
    }))
    .expect("valid Subsonic song");

    let credits = credits_of(&song, "Ada feat. Boris");
    assert_eq!(credits.len(), 1);
    assert_eq!(credits[0].name, "Ada feat. Boris");
    assert_eq!(credits[0].id.as_deref(), Some("ar-9"));
}

#[test]
fn an_open_subsonic_song_carries_its_sample_rate_and_bitrate() {
    let song: SubsonicSong = serde_json::from_value(serde_json::json!({
        "id": "song-1",
        "title": "Hi-res",
        "bitRate": 2_304,
        "samplingRate": 96_000,
        "bitDepth": 24,
        "playCount": 9
    }))
    .expect("valid OpenSubsonic song");
    assert_eq!(song.bit_depth, Some(24));

    let track = song_to_track(MusicService::Subsonic, song, None);
    assert_eq!(track.khz, 96_000);
    assert_eq!(track.bitrate, 2_304);
    assert_eq!(track.bit_depth, 24);
    assert_eq!(track.plays.as_deref(), Some("9"));
}

#[test]
fn release_types_map_to_release_kind() {
    assert_eq!(release_kind(&["Single".into()]), Some(ReleaseKind::Single));
    assert_eq!(release_kind(&["EP".into()]), Some(ReleaseKind::Ep));
    assert_eq!(release_kind(&["Album".into()]), Some(ReleaseKind::Album));
    assert_eq!(release_kind(&[]), None);
}

#[tokio::test]
async fn bandcamp_fills_missing_album_fields_only_for_unlisted_albums() {
    let (url, _) = fake_subsonic(HashMap::from([
            ("/rest/getAlbumList2.view", subsonic_ok(serde_json::json!({
                "albumList2": {"album": [{"id": "a", "name": "Listed"}]}
            }))),
            ("/rest/search3.view", subsonic_ok(serde_json::json!({
                "searchResult3": {"song": [
                    {"id": "1", "title": "First", "albumId": "b"},
                    {"id": "2", "title": "Second", "albumId": "b", "album": "Found"},
                    {"id": "3", "title": "Third", "albumId": "b", "album": "Other", "artist": "Ada", "artistId": "ar"},
                    {"id": "4", "title": "Fourth", "albumId": "a", "album": "Other", "artist": "Guest"}
                ]}
            }))),
        ])).await;
    let mut source = source_for(&url).await;
    source.client.bandcamp = true;
    let albums = source.fetch_library().await.unwrap().albums;
    assert_eq!(albums.len(), 2);
    assert_eq!(albums[0].title, "Listed");
    assert!(albums[0].artist.is_empty());
    assert_eq!(albums[1].title, "Found");
    assert_eq!(albums[1].artist, "Ada");
    assert_eq!(albums[1].artist_id.as_deref(), Some("ar"));
    assert_eq!(albums[1].artist_key, albums[1].artist_id);
}

#[tokio::test]
async fn bandcamp_sync_survives_an_album_list_error_and_keeps_playlist_entries() {
    let song = serde_json::json!({
        "id": "s-1", "title": "Track", "albumId": "al-1", "album": "One",
        "artist": "Ada", "artistId": "ar-1", "coverArt": "art"
    });
    let (url, seen) = fake_subsonic(HashMap::from([
            ("/api/subsonic/rest/ping.view", subsonic_ok(serde_json::json!({}))),
            ("/api/subsonic/rest/getAlbumList2.view", (500, String::new())),
            ("/api/subsonic/rest/search3.view", subsonic_ok(serde_json::json!({
                "searchResult3": { "song": [song, { "id": "s-2", "title": "Two", "albumId": "al-1" }] }
            }))),
            ("/api/subsonic/rest/getPlaylists.view", subsonic_ok(serde_json::json!({
                "playlists": { "playlist": [{"id": "pl-1", "name": "Mix"}] }
            }))),
            ("/api/subsonic/rest/getPlaylist.view", subsonic_ok(serde_json::json!({
                "playlist": { "entry": [song] }
            }))),
        ])).await;
    let mut source = source_for(&format!("{url}/api/subsonic")).await;
    source.client.bandcamp = true;
    assert!(matches!(source.validate().await, AuthOutcome::Valid));
    let snapshot = source.fetch_library().await.unwrap();
    assert_eq!(snapshot.tracks.len(), 2);
    assert_eq!(snapshot.albums.len(), 1);
    assert_eq!(snapshot.albums[0].title, "One");
    assert_eq!(snapshot.tracks[0].album_id, snapshot.albums[0].id);
    let playlists = source.fetch_playlists().await.unwrap();
    let entries = source
        .fetch_playlist_entries(&playlists[0].id)
        .await
        .unwrap();
    assert_eq!(entries[0].id, snapshot.tracks[0].id);
    let requests = seen.lock().unwrap();
    let (_, search, _) = requests
        .iter()
        .find(|(_, path, _)| path.contains("/search3.view?"))
        .unwrap();
    let url = reqwest::Url::parse(&format!("{url}{search}")).unwrap();
    let params: HashMap<_, _> = url.query_pairs().collect();
    assert_eq!(params["query"], "");
    assert_eq!(params["artistOffset"], "0");
    assert_eq!(params["albumOffset"], "0");
    assert_eq!(params["songOffset"], "0");
    assert_eq!(params["f"], "json");
}

#[tokio::test]
async fn an_empty_search_cannot_erase_the_collection_after_a_failed_album_listing() {
    let (url, _) = fake_subsonic(HashMap::from([
        ("/rest/getAlbumList2.view", (500, String::new())),
        (
            "/rest/search3.view",
            subsonic_ok(serde_json::json!({"searchResult3": {}})),
        ),
    ]))
    .await;
    let mut source = source_for(&url).await;
    source.client.bandcamp = true;
    assert!(matches!(
        source.fetch_library().await,
        Err(SourceError::Backend(_))
    ));
}

#[tokio::test]
async fn fast_sync_uses_search3_and_skips_per_album_requests() {
    let (url, seen) = fake_subsonic(HashMap::from([
        (
            "/rest/getArtists.view",
            subsonic_ok(serde_json::json!({ "artists": { "index": [] } })),
        ),
        (
            "/rest/getAlbumList2.view",
            subsonic_ok(serde_json::json!({
                "albumList2": { "album": [{ "id": "al-1", "name": "One", "artist": "Ada" }] }
            })),
        ),
        (
            "/rest/search3.view",
            subsonic_ok(serde_json::json!({
                "searchResult3": {
                    "song": [{ "id": "s-1", "title": "Track", "albumId": "al-1" }]
                }
            })),
        ),
    ]))
    .await;
    let source = source_for(&url).await;

    let snapshot = source.fetch_library().await.expect("library");
    assert_eq!(snapshot.albums.len(), 1);
    assert_eq!(snapshot.tracks.len(), 1);
    assert_eq!(snapshot.tracks[0].artist, "Ada");
    assert_eq!(snapshot.tracks[0].album, "One");

    let requests = seen.lock().unwrap().clone();
    assert!(
        requests
            .iter()
            .any(|(_, path, _)| path.starts_with("/rest/search3.view"))
    );
    assert!(
        !requests
            .iter()
            .any(|(_, path, _)| path.starts_with("/rest/getAlbum.view")),
        "search3 avoided per-album getAlbum calls"
    );
}

#[tokio::test]
async fn form_post_and_index_queue_extensions_are_honored() {
    let (url, seen) = fake_subsonic(HashMap::from([
        (
            "/rest/getOpenSubsonicExtensions.view",
            subsonic_ok(serde_json::json!({
                "openSubsonicExtensions": [
                    { "name": "formPost", "versions": [1] },
                    { "name": "indexBasedQueue", "versions": [1] }
                ]
            })),
        ),
        (
            "/rest/savePlayQueueByIndex.view",
            subsonic_ok(serde_json::json!({})),
        ),
        (
            "/rest/getPlayQueueByIndex.view",
            subsonic_ok(serde_json::json!({
                "playQueueByIndex": {
                    "currentIndex": 1,
                    "position": 4200,
                    "entry": [
                        { "id": "s-1", "title": "First" },
                        { "id": "s-2", "title": "Second" }
                    ]
                }
            })),
        ),
        (
            "/rest/updatePlaylist.view",
            subsonic_ok(serde_json::json!({})),
        ),
        ("/rest/ping.view", subsonic_ok(serde_json::json!({}))),
    ]))
    .await;
    let source = source_for(&url).await;

    let tracks = vec![
        song_to_track(MusicService::Subsonic, song("s-1", None), None),
        song_to_track(MusicService::Subsonic, song("s-2", None), None),
    ];
    let saved = source
        .save_play_queue(&tracks, 1, 4200)
        .await
        .expect("save queue");
    assert!(saved);

    let loaded = source
        .get_play_queue()
        .await
        .expect("get queue")
        .expect("queue present");
    assert_eq!(loaded.current_id.as_deref(), Some("s-2"));
    assert_eq!(loaded.position_ms, 4200);

    source
        .edit_playlist(
            "pl-1",
            &PlaylistDetails {
                name: Some("Fresh".into()),
                description: Some("Desc".into()),
                privacy: Some(Privacy::Public),
            },
        )
        .await
        .expect("edit playlist");

    let checks = source.diagnose().await;
    assert_eq!(checks[0].detail, "navidrome 0.55.0 (OpenSubsonic)");

    let requests = seen.lock().unwrap().clone();
    assert!(requests.iter().any(|(method, path, body)| {
        method == "POST"
            && path == "/rest/savePlayQueueByIndex.view"
            && body.contains("currentIndex=1")
    }));
    assert!(requests.iter().any(|(method, path, body)| {
        method == "POST"
            && path == "/rest/updatePlaylist.view"
            && body.contains("name=Fresh")
            && body.contains("comment=Desc")
    }));
}

#[test]
fn an_open_subsonic_song_reports_its_bpm_unless_it_is_zero_or_missing() {
    let bpm_of = |song: serde_json::Value| {
        let song: SubsonicSong = serde_json::from_value(song).expect("valid song");
        crate::subsonic::tagged_bpm(&song)
    };
    assert_eq!(
        bpm_of(serde_json::json!({ "id": "a", "title": "A", "bpm": 128 })),
        Some(128.0)
    );
    assert_eq!(
        bpm_of(serde_json::json!({ "id": "b", "title": "B", "bpm": 0 })),
        None
    );
    assert_eq!(bpm_of(serde_json::json!({ "id": "c", "title": "C" })), None);
}

#[tokio::test]
async fn sync_extracts_play_history_and_push_play_scrobbles_with_timestamp() {
    let (url, seen) = fake_subsonic(HashMap::from([
        (
            "/rest/getArtists.view",
            subsonic_ok(serde_json::json!({ "artists": { "index": [] } })),
        ),
        (
            "/rest/getAlbumList2.view",
            subsonic_ok(serde_json::json!({
                "albumList2": { "album": [{ "id": "al-1", "name": "One", "artist": "Ada" }] }
            })),
        ),
        (
            "/rest/search3.view",
            subsonic_ok(serde_json::json!({
                "searchResult3": {
                    "song": [{
                        "id": "s-1",
                        "title": "Track",
                        "albumId": "al-1",
                        "playCount": 4,
                        "played": "2025-03-14T15:09:26Z"
                    }]
                }
            })),
        ),
        ("/rest/scrobble.view", subsonic_ok(serde_json::json!({}))),
    ]))
    .await;
    let source = source_for(&url).await;

    let snapshot = source.fetch_library().await.expect("library");
    assert_eq!(snapshot.play_history.len(), 1);
    assert_eq!(snapshot.play_history[0].track_key, "s-1");
    assert_eq!(snapshot.play_history[0].count, 4);
    assert_eq!(snapshot.play_history[0].last_played_at, Some(1_741_964_966));

    let pushed = source
        .push_play("s-1", Some(1_741_964_966))
        .await
        .expect("push play");
    assert!(pushed);

    let requests = seen.lock().unwrap().clone();
    assert!(requests.iter().any(|(method, target, _)| {
        method == "GET"
            && target.starts_with("/rest/scrobble.view?")
            && target.contains("id=s-1")
            && target.contains("submission=true")
            && target.contains("time=1741964966000")
    }));
}
