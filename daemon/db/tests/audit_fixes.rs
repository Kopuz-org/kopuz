//! Regression tests for DB migration, offline source scoping, playlist rename,
//! listen counts, album grouping, queue BPM, and artwork reference checks.

use std::collections::HashMap;
use std::path::PathBuf;

use db::{CachedTrackRow, Page, QueueSnapshot, Source, TrackFilter, TrackSort};
use reader::{Album, Track, TrackId};

fn server_track(
    service: config::MusicService,
    id: &str,
    title: &str,
    album_id: &str,
    album: &str,
) -> Track {
    Track {
        id: TrackId::Server {
            service,
            item_id: id.to_string(),
        },
        cover: None,
        album_id: album_id.to_string(),
        title: title.to_string(),
        artist: "Artist".to_string(),
        artists: vec!["Artist".to_string()],
        credits: Vec::new(),
        album: album.to_string(),
        duration: 180,
        khz: 44_100,
        bitrate: 320,
        bit_depth: 16,
        bpm: Some(128.5),
        track_number: Some(1),
        disc_number: Some(1),
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    }
}

#[tokio::test]
async fn offline_tracks_and_cache_are_scoped_by_source_and_purged_with_source() {
    let dir = tempfile::tempdir().unwrap();
    let db = db::init(&dir.path().join("scoped.db")).await.unwrap();
    let srv_a = Source::Server("srv-a".into());
    let srv_b = Source::Server("srv-b".into());

    let track_a = server_track(
        config::MusicService::Subsonic,
        "42",
        "Song A",
        "alb-a",
        "Album A",
    );
    let track_b = server_track(
        config::MusicService::Subsonic,
        "42",
        "Song B",
        "alb-b",
        "Album B",
    );
    db.upsert_tracks(&srv_a, &[track_a]).await.unwrap();
    db.upsert_tracks(&srv_b, &[track_b]).await.unwrap();

    db.set_offline_track_for(&srv_a, "42", Some("/dl/a-42.flac"))
        .await
        .unwrap();
    db.put_offline_cache(&CachedTrackRow {
        track_key: "42".into(),
        source: "srv-a".into(),
        path: "/cache/a-42.flac".into(),
        size: 1024,
        content_type: "audio/flac".into(),
        cached_at: 100,
        last_played_at: 100,
    })
    .await
    .unwrap();

    // Server A sees track "42" as offline and downloaded; Server B does not.
    let filter_a = TrackFilter {
        source: srv_a.clone(),
        offline: Some(true),
        ..Default::default()
    };
    let filter_b = TrackFilter {
        source: srv_b.clone(),
        offline: Some(true),
        ..Default::default()
    };
    assert_eq!(db.tracks_count(&filter_a).await.unwrap(), 1);
    assert_eq!(db.tracks_count(&filter_b).await.unwrap(), 0);

    // Server B can store its own cache entry for key "42" without overwriting Server A.
    db.put_offline_cache(&CachedTrackRow {
        track_key: "42".into(),
        source: "srv-b".into(),
        path: "/cache/b-42.flac".into(),
        size: 2048,
        content_type: "audio/flac".into(),
        cached_at: 200,
        last_played_at: 200,
    })
    .await
    .unwrap();
    assert_eq!(db.offline_cache().await.unwrap().len(), 2);

    // Purging Server A removes its offline_cache and offline_tracks rows while keeping Server B.
    db.purge_source(&srv_a).await.unwrap();
    let remaining_cache = db.offline_cache().await.unwrap();
    assert_eq!(remaining_cache.len(), 1);
    assert_eq!(remaining_cache[0].source, "srv-b");
    assert!(db.offline_tracks_scoped().await.unwrap().is_empty());
}

#[tokio::test]
async fn rename_playlist_preserves_custom_cover_and_image_tag() {
    let dir = tempfile::tempdir().unwrap();
    let db = db::init(&dir.path().join("pl.db")).await.unwrap();
    let src = Source::Server("jf".into());

    db.upsert_playlist_meta(
        &src,
        "pl-1",
        "Original",
        Some("/uploads/cover.jpg"),
        Some("tag-99"),
    )
    .await
    .unwrap();
    db.rename_playlist(&src, "pl-1", "Renamed").await.unwrap();

    let store = db.load_playlists(&src).await.unwrap();
    assert_eq!(store.playlists.len(), 1);
    assert_eq!(store.playlists[0].name, "Renamed");
    assert_eq!(
        store.playlists[0].cover_path,
        Some(PathBuf::from("/uploads/cover.jpg"))
    );
    assert_eq!(store.playlists[0].image_tag.as_deref(), Some("tag-99"));
}

#[tokio::test]
async fn listen_counts_for_isolates_sources_and_uses_cdda_prefix_for_audio_cd() {
    let dir = tempfile::tempdir().unwrap();
    let db = db::init(&dir.path().join("counts.db")).await.unwrap();
    let local = Source::default();
    let srv_a = Source::Server("sub-a".into());
    let srv_b = Source::Server("sub-b".into());
    let cd = Source::Server("cd-1".into());

    for (id, service) in [
        ("sub-a", config::MusicService::Subsonic),
        ("sub-b", config::MusicService::Subsonic),
        ("cd-1", config::MusicService::AudioCd),
    ] {
        let mut server = config::SavedServer::new(
            id.to_string(),
            "https://example.invalid".to_string(),
            service,
        );
        server.id = id.to_string();
        db.save_server(&server).await.unwrap();
    }

    db.bump_listen_count(&local, "/music/a.flac").await.unwrap();
    db.bump_listen_count(&srv_a, "1").await.unwrap();
    db.bump_listen_count(&srv_a, "1").await.unwrap();
    db.bump_listen_count(&srv_b, "1").await.unwrap();
    db.bump_listen_count(&cd, "track-01").await.unwrap();

    assert_eq!(
        db.listen_counts_for(&local).await.unwrap(),
        HashMap::from([("/music/a.flac".to_string(), 1)])
    );
    assert_eq!(
        db.listen_counts_for(&srv_a).await.unwrap(),
        HashMap::from([("subsonic:1".to_string(), 2)])
    );
    assert_eq!(
        db.listen_counts_for(&srv_b).await.unwrap(),
        HashMap::from([("subsonic:1".to_string(), 1)])
    );
    assert_eq!(
        db.listen_counts_for(&cd).await.unwrap(),
        HashMap::from([("cdda:track-01".to_string(), 1)])
    );
}

#[tokio::test]
async fn queue_round_trip_preserves_bpm_and_listening_separates_same_titled_albums() {
    let dir = tempfile::tempdir().unwrap();
    let db = db::init(&dir.path().join("queue_listen.db")).await.unwrap();
    let src = Source::Server("srv".into());

    let t1 = server_track(
        config::MusicService::Jellyfin,
        "t1",
        "Intro",
        "alb-1",
        "Greatest Hits",
    );
    let t2 = server_track(
        config::MusicService::Jellyfin,
        "t2",
        "Outro",
        "alb-2",
        "Greatest Hits",
    );
    db.upsert_tracks(&src, &[t1.clone(), t2.clone()])
        .await
        .unwrap();

    // Queue save/restore preserves BPM even when the track is not refreshed from library.
    let mut transient = t1.clone();
    transient.id = TrackId::Server {
        service: config::MusicService::Jellyfin,
        item_id: "transient-bpm".into(),
    };
    transient.bpm = Some(142.0);
    db.save_queue(
        &src,
        &QueueSnapshot {
            version: 1,
            queue: vec![transient],
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let restored = db.load_queue(&src).await.unwrap();
    assert_eq!(restored.queue[0].bpm, Some(142.0));

    // Distinct albums with identical titles are not collapsed into one row in listening stats.
    db.bump_listen_count(&src, "t1").await.unwrap();
    db.bump_listen_count(&src, "t2").await.unwrap();
    let stats = db.listening(&src, None).await.unwrap();
    assert_eq!(stats.albums.len(), 2);
}

#[tokio::test]
async fn artwork_path_in_use_tracks_albums_artists_and_playlists() {
    let dir = tempfile::tempdir().unwrap();
    let db = db::init(&dir.path().join("art.db")).await.unwrap();
    let src = Source::default();
    let shared = "/uploads/deadbeef.png";

    assert!(!db.artwork_path_in_use(shared).await.unwrap());
    db.upsert_albums(
        &src,
        &[Album {
            id: "alb-1".into(),
            title: "One".into(),
            artist: "Ada".into(),
            genre: String::new(),
            year: 2024,
            cover_path: Some(PathBuf::from(shared)),
            manual_cover: true,
            artist_id: None,
            artist_key: None,
        }],
    )
    .await
    .unwrap();
    db.upsert_playlist_meta(&src, "pl-1", "Mix", Some(shared), None)
        .await
        .unwrap();
    assert!(db.artwork_path_in_use(shared).await.unwrap());

    db.update_album_cover(&src, "alb-1", None, false)
        .await
        .unwrap();
    // Still referenced by the playlist.
    assert!(db.artwork_path_in_use(shared).await.unwrap());

    db.upsert_playlist_meta(&src, "pl-1", "Mix", None, None)
        .await
        .unwrap();
    assert!(!db.artwork_path_in_use(shared).await.unwrap());

    // Track-level cover overrides must also keep uploaded artwork alive.
    let mut track = server_track(
        config::MusicService::Subsonic,
        "trk-cover",
        "Covered",
        "alb-1",
        "One",
    );
    track.cover = Some(shared.to_string());
    db.upsert_tracks(&src, &[track]).await.unwrap();
    assert!(db.artwork_path_in_use(shared).await.unwrap());
}

#[tokio::test]
async fn liked_sort_uses_favorites_join_and_artist_sample_tracks_respects_offset() {
    let dir = tempfile::tempdir().unwrap();
    let db = db::init(&dir.path().join("sort.db")).await.unwrap();
    let src = Source::Server("srv".into());

    let mut tracks = Vec::new();
    for (idx, artist) in ["Ada", "Boris", "Cleo"].iter().enumerate() {
        let mut t = server_track(
            config::MusicService::Subsonic,
            &format!("t{idx}"),
            &format!("Track {idx}"),
            &format!("a{idx}"),
            &format!("Album {idx}"),
        );
        t.artist = (*artist).to_string();
        t.artists = vec![(*artist).to_string()];
        tracks.push(t);
    }
    db.upsert_tracks(&src, &tracks).await.unwrap();
    db.set_favorite("srv", "t0", true).await.unwrap();
    db.set_favorite("srv", "t2", true).await.unwrap();

    let liked = db
        .tracks_page(
            &TrackFilter {
                source: src.clone(),
                sort: TrackSort::Liked,
                favorite: Some(true),
                ..Default::default()
            },
            Page {
                offset: 0,
                limit: 10,
            },
        )
        .await
        .unwrap();
    let keys: Vec<String> = liked.iter().map(|t| t.id.key().into_owned()).collect();
    assert_eq!(keys, vec!["t2", "t0"]);

    let page = db
        .artist_sample_tracks_page(
            &src,
            Page {
                offset: 1,
                limit: 1,
            },
        )
        .await
        .unwrap();
    assert_eq!(page.total, 3);
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].artist, "Boris");
}
