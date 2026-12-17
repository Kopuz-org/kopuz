use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

fn item(json: serde_json::Value) -> Item {
    serde_json::from_value(json).expect("valid Jellyfin item")
}

async fn fake_jellyfin(
    routes: HashMap<&'static str, (u16, String)>,
) -> (String, Arc<Mutex<Vec<(String, String)>>>) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("bind");
    let address = listener.local_addr().expect("address");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let requests = Arc::clone(&seen);
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buffer = vec![0u8; 16 * 1024];
            let read = stream.read(&mut buffer).await.unwrap_or(0);
            let raw = String::from_utf8_lossy(&buffer[..read]).into_owned();
            let mut words = raw.split_whitespace();
            let method = words.next().unwrap_or_default().to_string();
            let target = words.next().unwrap_or_default().to_string();
            requests.lock().unwrap().push((method, target.clone()));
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

async fn source_for(url: &str) -> JellyfinSource {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = db::init(&dir.path().join("test.db")).await.expect("db");
    std::mem::forget(dir);
    JellyfinSource::new(
        db,
        Source::Server("jf-1".into()),
        &ServerConn {
            service: MusicService::Jellyfin,
            url: url.to_string(),
            token: "tok".into(),
            user_id: "u1".into(),
            device_id: "dev1".into(),
            apple_music_storefront: String::new(),
            apple_music_language: String::new(),
            account: None,
            folders: Vec::new(),
            plugin_service: None,
        },
    )
}

#[test]
fn a_library_track_takes_its_album_artist_and_filed_album() {
    let track = library_track(item(serde_json::json!({
        "Name": "One",
        "Id": "t1",
        "Type": "Audio",
        "AlbumId": "a1",
        "AlbumArtist": "Ada",
        "Artists": ["Ada", "Boris"],
        "ArtistItems": [{ "Name": "Ada", "Id": "ar1" }, { "Name": "", "Id": "ar2" }],
        "RunTimeTicks": 1_230_000_000u64,
        "Bitrate": 320_000,
        "ImageTags": { "Primary": "tag1" },
        "UserData": { "PlayCount": 14 }
    })));
    assert_eq!(track.album_id, "jellyfin:a1");
    assert_eq!(track.artist, "Ada");
    assert_eq!(track.artists, ["Ada", "Boris"]);
    assert_eq!(track.duration, 123);
    assert_eq!(track.bitrate, 320);
    assert_eq!(track.cover.as_deref(), Some("tag1"));
    assert_eq!(track.plays.as_deref(), Some("14"));
    assert_eq!(track.credits, [ArtistCredit::linked("Ada", "ar1")]);
}

#[test]
fn a_library_track_reads_its_quality_off_the_audio_stream() {
    let hi_res = item(serde_json::json!({
        "Name": "One",
        "Id": "t1",
        "Type": "Audio",
        "MediaSources": [{
            "Bitrate": 2_304_000,
            "MediaStreams": [
                { "Type": "EmbeddedImage", "BitDepth": 8 },
                { "Type": "Audio", "SampleRate": 96_000, "BitDepth": 24 }
            ]
        }]
    }));
    assert_eq!(hi_res.audio_bit_depth(), Some(24));
    let track = library_track(hi_res);
    assert_eq!(track.khz, 96_000);
    assert_eq!(track.bitrate, 2_304);
    assert_eq!(track.bit_depth, 24);

    let lossy = item(serde_json::json!({
        "Name": "Two",
        "Id": "t2",
        "Type": "Audio",
        "MediaSources": [{ "MediaStreams": [{ "Type": "Audio", "SampleRate": 44_100 }] }]
    }));
    assert_eq!(lossy.audio_bit_depth(), None);
    assert_eq!(lossy.audio_sample_rate(), Some(44_100));
}

#[test]
fn a_track_without_listed_artists_falls_back_to_the_album_artist_only_in_the_library() {
    let json =
        serde_json::json!({ "Name": "One", "Id": "t1", "Type": "Audio", "AlbumArtist": "Ada" });
    assert_eq!(library_track(item(json.clone())).artists, ["Ada"]);
    assert!(playlist_track(item(json)).artists.is_empty());
}

#[test]
fn an_artist_photo_url_is_signed_with_the_token() {
    assert_eq!(
        jellyfin_item_url("https://jf.test", "ar1", Some("t"), Some("tok"), 512, 90),
        "https://jf.test/Items/ar1/Images/Primary?maxWidth=512&quality=90&tag=t&api_key=tok"
    );
}

#[tokio::test]
async fn instant_mix_and_playlist_mutations_hit_jellyfin_endpoints() {
    let (url, seen) = fake_jellyfin(HashMap::from([
        (
            "/Items/t1/InstantMix",
            (
                200,
                serde_json::json!({
                    "Items": [
                        { "Id": "t2", "Name": "Next", "AlbumArtist": "Ada" },
                        { "Id": "t3", "Name": "Later", "AlbumArtist": "Boris" }
                    ]
                })
                .to_string(),
            ),
        ),
        (
            "/Users/u1/Items/t1",
            (
                200,
                serde_json::json!({ "Id": "t1", "Name": "Seed", "AlbumArtist": "Ada" }).to_string(),
            ),
        ),
        ("/Items/pl-1", (204, String::new())),
        ("/Playlists/pl-1", (204, String::new())),
        ("/Playlists/pl-1/Items", (204, String::new())),
    ]))
    .await;
    let source = source_for(&url).await;

    let mix = source.start_radio("t1").await.expect("instant mix");
    let keys: Vec<_> = mix
        .tracks
        .iter()
        .map(|track| track.id.key().into_owned())
        .collect();
    assert_eq!(keys, ["t1", "t2", "t3"]);

    source
        .edit_playlist(
            "pl-1",
            &PlaylistDetails {
                name: Some("Renamed".into()),
                description: Some("Notes".into()),
                privacy: Some(Privacy::Public),
            },
        )
        .await
        .expect("edit playlist");

    let added = source
        .add_to_playlist("pl-1", &["t1".into(), "t2".into()])
        .await
        .expect("batch add");
    assert_eq!(added, ["t1", "t2"]);

    source
        .delete_remote_playlist("pl-1")
        .await
        .expect("delete playlist");

    let requests = seen.lock().unwrap().clone();
    assert!(
        requests
            .iter()
            .any(|(m, p)| m == "POST" && p.starts_with("/Playlists/pl-1/Items?Ids=t1%2Ct2"))
    );
    assert!(
        requests
            .iter()
            .any(|(m, p)| m == "POST" && p == "/Playlists/pl-1")
    );
    assert!(
        requests
            .iter()
            .any(|(m, p)| m == "DELETE" && p == "/Items/pl-1")
    );
}

#[tokio::test]
async fn diagnose_and_avatar_read_server_info_and_user_profile() {
    let (url, _) = fake_jellyfin(HashMap::from([
        (
            "/System/Info/Public",
            (
                200,
                serde_json::json!({ "ServerName": "Home Media", "Version": "10.10.3" }).to_string(),
            ),
        ),
        (
            "/Users/Me",
            (
                200,
                serde_json::json!({
                    "Id": "u1",
                    "Name": "Ada",
                    "PrimaryImageTag": "img-9"
                })
                .to_string(),
            ),
        ),
    ]))
    .await;
    let source = source_for(&url).await;

    let checks = source.diagnose().await;
    assert_eq!(checks.len(), 2);
    assert_eq!(checks[0].detail, "Home Media (10.10.3)");
    assert_eq!(checks[1].detail, "signed in as Ada");

    let avatar = source.account_avatar().await.expect("avatar");
    assert_eq!(
        avatar.as_deref(),
        Some(
            format!("{url}/Users/u1/Images/Primary?maxWidth=256&quality=90&tag=img-9&api_key=tok")
                .as_str()
        )
    );
}

#[tokio::test]
async fn sync_extracts_play_history_and_push_play_marks_item_played() {
    let (url, seen) = fake_jellyfin(HashMap::from([
        (
            "/Users/u1/Views",
            (
                200,
                serde_json::json!({
                    "Items": [{ "Id": "lib-1", "Name": "Music", "CollectionType": "music" }]
                })
                .to_string(),
            ),
        ),
        (
            "/Users/u1/Items",
            (
                200,
                serde_json::json!({
                    "Items": [{
                        "Id": "tr-1",
                        "Name": "Track One",
                        "Album": "Album One",
                        "AlbumId": "al-1",
                        "Artists": ["Ada"],
                        "RunTimeTicks": 1_800_000_000u64,
                        "UserData": {
                            "PlayCount": 7,
                            "LastPlayedDate": "2025-03-14T15:09:26.0000000Z"
                        }
                    }]
                })
                .to_string(),
            ),
        ),
        (
            "/Artists",
            (200, serde_json::json!({ "Items": [] }).to_string()),
        ),
        ("/Users/u1/PlayedItems/tr-1", (200, "{}".to_string())),
    ]))
    .await;
    let source = source_for(&url).await;

    let snapshot = source.fetch_library().await.expect("library");
    assert_eq!(snapshot.play_history.len(), 1);
    assert_eq!(snapshot.play_history[0].track_key, "tr-1");
    assert_eq!(snapshot.play_history[0].count, 7);
    assert_eq!(snapshot.play_history[0].last_played_at, Some(1_741_964_966));

    let pushed = source
        .push_play("tr-1", Some(1_741_964_966))
        .await
        .expect("push play");
    assert!(pushed);

    let requests = seen.lock().unwrap().clone();
    assert!(requests.iter().any(|(method, target)| {
        method == "POST" && target == "/Users/u1/PlayedItems/tr-1?datePlayed=20250314150926"
    }));
}
