//! Library reads, scans, artwork, playlists and mutations on both transports.

use super::*;

#[tokio::test]
async fn favorites_round_trip_across_transports() {
    let pair = spawn_pair().await;
    pair.wire
        .set_favorite("/lib/seed-0.flac".into(), true)
        .await
        .expect("set over the wire");
    let local_view = pair.local.favorites().await.expect("local list");
    let wire_view = pair.wire.favorites().await.expect("wire list");
    assert_eq!(local_view.refs, wire_view.refs);
    assert!(local_view.refs.contains(&"/lib/seed-0.flac".to_string()));

    pair.local
        .set_favorite("/lib/seed-0.flac".into(), false)
        .await
        .expect("unset locally");
    let wire_view = pair.wire.favorites().await.expect("wire list");
    assert!(wire_view.refs.is_empty());

    let err = pair
        .wire
        .set_favorite("/nope.flac".into(), true)
        .await
        .expect_err("unknown key");
    assert_eq!(err.code, ErrorCode::NotFound);
}

/// Scan the library and wait for the job to finish.
async fn run_scan(pair: &Pair) {
    let job = pair
        .wire
        .start_job(api::JobKind::Scan)
        .await
        .expect("start scan");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        let jobs = pair.local.jobs().await.expect("jobs");
        let status = jobs
            .iter()
            .find(|status| status.id == job.job_id)
            .expect("job listed");
        match status.state {
            api::JobState::Running => {
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "scan timed out: {status:?}"
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            api::JobState::Finished => return,
            other => panic!("scan ended as {other:?}: {status:?}"),
        }
    }
}

/// The library's artist names and album titles, sorted.
async fn shelves(api: &dyn KopuzApi) -> (Vec<String>, Vec<String>) {
    let mut artists: Vec<String> = api
        .artists(api::ArtistQuery::default(), Page::default())
        .await
        .expect("artists")
        .artists
        .into_iter()
        .map(|artist| artist.name)
        .collect();
    let mut albums: Vec<String> = api
        .albums(api::AlbumQuery::default(), Page::default())
        .await
        .expect("albums")
        .albums
        .into_iter()
        .map(|album| album.title)
        .collect();
    artists.sort();
    albums.sort();
    (artists, albums)
}

/// A tag edit files what a rescan of the file would, splits no names, and leaves no emptied album or artist behind.
#[tokio::test]
async fn a_tag_edit_files_what_a_rescan_would() {
    let pair = spawn_pair().await;
    let music = pair._dir.path().join("music");
    std::fs::create_dir_all(&music).expect("music dir");
    std::fs::write(music.join("one.wav"), wav_bytes(1)).expect("write wav");
    pair.wire
        .set_source_settings(
            "local".into(),
            vec![api::FieldValue::new(
                "directories",
                api::encode_directories(&[music.to_string_lossy().into_owned()]),
            )],
        )
        .await
        .expect("point the library at the temp dir");
    run_scan(&pair).await;
    let key = pair
        .wire
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("tracks")
        .items
        .into_iter()
        .find(|track| track.title.contains("one"))
        .expect("the scanned file")
        .key;

    pair.wire
        .update_track_metadata(api::TrackMetadataPatch {
            key,
            artist: Some("Ada, Bob".into()),
            album: Some("Edited".into()),
            ..Default::default()
        })
        .await
        .expect("edit the tags");

    let edited = shelves(&pair.local).await;
    assert_eq!(
        edited,
        (vec!["Ada, Bob".to_string()], vec!["Edited".to_string()]),
        "one artist, no split, and the emptied album and its artist are gone"
    );
    assert_eq!(shelves(&pair.wire).await, edited);
    run_scan(&pair).await;
    assert_eq!(
        shelves(&pair.local).await,
        edited,
        "a rescan of the edited file files the same"
    );
}

#[tokio::test]
async fn scan_job_indexes_local_files_over_the_wire() {
    let pair = spawn_pair().await;
    let music = pair._dir.path().join("music");
    std::fs::create_dir_all(&music).expect("music dir");
    std::fs::write(music.join("one.wav"), wav_bytes(1)).expect("write wav");
    std::fs::write(music.join("two.wav"), wav_bytes(1)).expect("write wav");

    pair.wire
        .set_source_settings(
            "local".into(),
            vec![api::FieldValue::new(
                "directories",
                api::encode_directories(&[music.to_string_lossy().into_owned()]),
            )],
        )
        .await
        .expect("point the library at the temp dir");
    run_scan(&pair).await;

    let page = pair
        .wire
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("tracks over the wire");
    assert!(
        page.items
            .iter()
            .filter(|track| track.title.contains("one") || track.title.contains("two"))
            .count()
            >= 2,
        "scanned tracks visible: {:?}",
        page.items
            .iter()
            .map(|t| t.title.clone())
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn folders_and_stats_agree_across_transports() {
    let pair = spawn_pair().await;
    let local_page = pair
        .local
        .folder_tracks("/lib/".into(), Page::default())
        .await
        .expect("folders locally");
    let wire_page = pair
        .wire
        .folder_tracks("/lib/".into(), Page::default())
        .await
        .expect("folders over the wire");
    assert_eq!(local_page, wire_page);
    assert_eq!(wire_page.total, 2);
    let row = &wire_page.items[0];
    assert_eq!(row.key, "/lib/seed-0.flac");
    assert!(!row.offline);

    let local_stats = pair.local.stats().await.expect("stats locally");
    let wire_stats = pair.wire.stats().await.expect("stats over the wire");
    assert_eq!(local_stats, wire_stats);
}

#[tokio::test]
async fn artwork_agrees_across_transports() {
    let pair = spawn_pair().await;

    let missing = api::ArtworkRequest {
        target: api::ArtworkTarget::Track("/lib/seed-0.flac".into()),
        hq: false,
    };
    let local = pair.local.artwork(missing.clone()).await;
    let wire = pair.wire.artwork(missing).await;
    assert_eq!(
        local.as_ref().err().map(|error| error.code),
        wire.as_ref().err().map(|error| error.code),
        "local {local:?} vs wire {wire:?}"
    );
    assert!(local.is_err(), "a track with no cover has no artwork");

    let unknown = api::ArtworkRequest {
        target: api::ArtworkTarget::Album("no-such-album".into()),
        hq: true,
    };
    assert_eq!(
        pair.local
            .artwork(unknown.clone())
            .await
            .err()
            .map(|e| e.code),
        pair.wire.artwork(unknown).await.err().map(|e| e.code),
    );
}

#[tokio::test]
async fn artists_are_keyed_by_identity_on_both_transports() {
    let pair = spawn_pair().await;
    let all = Page {
        offset: 0,
        limit: 100,
    };
    let credited = |key: &str, id: Option<&str>| Track {
        artist: "Ada".into(),
        artists: vec!["Ada".into()],
        credits: vec![match id {
            Some(id) => reader::ArtistCredit::linked("Ada", id),
            None => reader::ArtistCredit::unlinked("Ada"),
        }],
        ..track(key)
    };
    let tracks = [
        credited("/lib/ada-1a.flac", Some("ar-1")),
        credited("/lib/ada-1b.flac", Some("ar-1")),
        credited("/lib/ada-2.flac", Some("ar-2")),
        credited("/lib/ada-bare.flac", None),
    ];
    pair.database
        .upsert_tracks(&config::Source::default(), &tracks)
        .await
        .expect("seed credited tracks");

    let query = api::ArtistQuery::default();
    let artists = pair.local.artists(query.clone(), all).await.expect("local");
    assert_eq!(artists, pair.wire.artists(query, all).await.expect("wire"));
    let adas: Vec<&api::ArtistInfo> = artists
        .artists
        .iter()
        .filter(|artist| artist.name == "Ada")
        .collect();
    let mut counts: Vec<u32> = adas.iter().map(|artist| artist.track_count).collect();
    counts.sort();
    assert_eq!(
        counts,
        [1, 1, 2],
        "two ids and an unlinked name are three artists"
    );

    for ada in &adas {
        let local = pair.local.artist_tracks(ada.key.clone(), all).await;
        let wire = pair.wire.artist_tracks(ada.key.clone(), all).await;
        let local = local.expect("local");
        assert_eq!(local, wire.expect("wire"), "{}", ada.key);
        assert_eq!(
            local.total, ada.track_count,
            "a tile opens the tracks it counts"
        );
        let detail = pair.local.artist(ada.key.clone()).await.expect("local");
        assert_eq!(
            detail,
            pair.wire.artist(ada.key.clone()).await.expect("wire")
        );
        assert_eq!(
            detail.info, **ada,
            "the page names the artist the grid does"
        );
        assert_eq!(
            pair.local
                .artist_info(ada.key.clone())
                .await
                .expect("local"),
            pair.wire.artist_info(ada.key.clone()).await.expect("wire"),
            "a source without artist info answers none the same way over the wire"
        );
    }
    let linked = adas
        .iter()
        .find(|artist| artist.track_count == 2)
        .expect("ar-1");
    let one = pair
        .wire
        .artist_tracks(linked.key.clone(), all)
        .await
        .expect("wire");
    let mut keys: Vec<&str> = one.items.iter().map(|t| t.key.as_str()).collect();
    keys.sort();
    assert_eq!(keys, ["/lib/ada-1a.flac", "/lib/ada-1b.flac"]);
    assert!(
        one.items
            .iter()
            .all(|row| row.credits[0].key.as_ref() == Some(&linked.key)),
        "a row opens the artist the grid lists"
    );
}

#[tokio::test]
async fn an_artist_key_the_library_files_nothing_under_opens_nothing_on_both_transports() {
    let pair = spawn_pair().await;
    let all = Page {
        offset: 0,
        limit: 100,
    };
    for (key, code) in [
        ("", api::ErrorCode::NotFound),
        ("ar-1-of-another-server", api::ErrorCode::NotFound),
        ("0123456789abcdef", api::ErrorCode::NotFound),
    ] {
        let key = String::from(key);
        let local = pair.local.artist_tracks(key.clone(), all).await;
        let wire = pair.wire.artist_tracks(key.clone(), all).await;
        assert_eq!(local.err().map(|e| e.code), Some(code), "{key}");
        assert_eq!(wire.err().map(|e| e.code), Some(code), "{key}");
    }
}

#[tokio::test]
async fn library_reads_agree_across_transports() {
    let pair = spawn_pair().await;
    let all = Page {
        offset: 0,
        limit: 100,
    };

    let keys = vec![
        "/lib/seed-0.flac".to_string(),
        "/lib/seed-1.flac".to_string(),
    ];
    assert_eq!(
        pair.local
            .tracks_by_keys(keys.clone())
            .await
            .expect("local"),
        pair.wire.tracks_by_keys(keys).await.expect("wire"),
    );
    assert_eq!(
        pair.local
            .albums(api::AlbumQuery::default(), all)
            .await
            .expect("local"),
        pair.wire
            .albums(api::AlbumQuery::default(), all)
            .await
            .expect("wire"),
    );
    assert_eq!(
        pair.local
            .artists(api::ArtistQuery::default(), all)
            .await
            .expect("local"),
        pair.wire
            .artists(api::ArtistQuery::default(), all)
            .await
            .expect("wire"),
    );
    assert_eq!(
        pair.local.genres().await.expect("local"),
        pair.wire.genres().await.expect("wire"),
    );
    assert_eq!(
        pair.local.top_genre().await.expect("local"),
        pair.wire.top_genre().await.expect("wire"),
    );
    assert_eq!(
        pair.local.recent_tracks(all).await.expect("local"),
        pair.wire.recent_tracks(all).await.expect("wire"),
    );
    assert_eq!(
        pair.local.artist_sample_tracks(all).await.expect("local"),
        pair.wire.artist_sample_tracks(all).await.expect("wire"),
    );
    assert_eq!(
        pair.local
            .album_tracks("no-such-album".into(), all)
            .await
            .expect("local"),
        pair.wire
            .album_tracks("no-such-album".into(), all)
            .await
            .expect("wire"),
    );
    assert_eq!(
        pair.local
            .genre_tracks("rock".into(), all)
            .await
            .expect("local"),
        pair.wire
            .genre_tracks("rock".into(), all)
            .await
            .expect("wire"),
    );
    assert_eq!(
        pair.local
            .album("no-such-album".into())
            .await
            .expect("local"),
        pair.wire.album("no-such-album".into()).await.expect("wire"),
    );

    let local_tracks = pair
        .local
        .tracks_by_keys(vec![])
        .await
        .expect("local empty");
    assert!(local_tracks.is_empty());
}

/// Filters, orders and windows travel the wire intact: whatever the daemon answers in process, the socket answers the same.
#[tokio::test]
async fn listing_queries_filter_sort_and_page_the_same_on_both_transports() {
    use api::{AlbumQuery, ArtistQuery};
    use config::{AlbumSortField, ArtistSortField, SortCriterion, SortDirection};
    fn crit<F>(field: F, descending: bool) -> SortCriterion<F> {
        let direction = if descending {
            SortDirection::Desc
        } else {
            SortDirection::Asc
        };
        SortCriterion::new(field, direction)
    }

    let pair = spawn_pair().await;
    let source = config::Source::default();
    let on = |key: &str, title: &str, artist: &str, album_id: &str| Track {
        title: title.into(),
        artist: artist.into(),
        artists: vec![artist.into()],
        album_id: album_id.into(),
        ..track(key)
    };
    let album = |id: &str, title: &str, artist: &str, genre: &str, year: u16| reader::Album {
        id: id.into(),
        title: title.into(),
        artist: artist.into(),
        genre: genre.into(),
        year,
        cover_path: None,
        manual_cover: false,
        artist_id: None,
        artist_key: None,
    };
    pair.database
        .upsert_tracks(
            &source,
            &[
                on("/q/a1.flac", "Charlie", "Ada", "q-alpha"),
                on("/q/a2.flac", "Bravo", "Ada", "q-alpha"),
                on("/q/b1.flac", "Echo", "Boris", "q-beta"),
                on("/q/c1.flac", "Delta", "Cyd", "q-gamma"),
            ],
        )
        .await
        .expect("seed tracks");
    pair.database
        .upsert_albums(
            &source,
            &[
                album("q-alpha", "Alpha", "Ada", "Rock", 1991),
                album("q-beta", "beta", "Boris", "Jazz", 2005),
                album("q-gamma", "Gamma", "Cyd", "Rock", 2020),
            ],
        )
        .await
        .expect("seed albums");
    pair.database
        .set_offline_track("/q/b1.flac", Some("/offline/b1"))
        .await
        .expect("mark a download");

    let window = Page {
        offset: 1,
        limit: 2,
    };
    let everything = Page {
        offset: 0,
        limit: 100,
    };
    let sorted = |field, descending| vec![crit(field, descending)];
    let queries = [
        AlbumQuery::default(),
        AlbumQuery {
            search: Some("ALP".into()),
            ..Default::default()
        },
        AlbumQuery {
            genre: Some("Rock".into()),
            sort: sorted(AlbumSortField::Year, true),
            ..Default::default()
        },
        AlbumQuery {
            year_from: Some(2000),
            year_to: Some(2010),
            ..Default::default()
        },
        AlbumQuery {
            sort: vec![
                crit(AlbumSortField::TrackCount, true),
                crit(AlbumSortField::Title, false),
            ],
            ..Default::default()
        },
        AlbumQuery {
            sort: sorted(AlbumSortField::RecentlyAdded, true),
            ..Default::default()
        },
    ];
    for query in queries {
        for page in [everything, window] {
            let local = pair.local.albums(query.clone(), page).await.expect("local");
            let wire = pair.wire.albums(query.clone(), page).await.expect("wire");
            assert_eq!(local, wire, "{query:?} {page:?}");
        }
    }

    let by_year = AlbumQuery {
        sort: sorted(AlbumSortField::Year, true),
        ..Default::default()
    };
    let listed = pair.wire.albums(by_year, window).await.expect("wire");
    assert_eq!(
        listed.total, 3,
        "the total is the filtered set, not the window"
    );
    let titles: Vec<&str> = listed.albums.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(titles, ["beta", "Alpha"], "year descending, then cut");
    let rock = AlbumQuery {
        genre: Some("Rock".into()),
        ..Default::default()
    };
    assert_eq!(
        pair.wire
            .albums(rock, everything)
            .await
            .expect("wire")
            .total,
        2
    );

    let ada = pair
        .wire
        .artists(
            ArtistQuery {
                search: Some("ada".into()),
                ..Default::default()
            },
            everything,
        )
        .await
        .expect("wire")
        .artists
        .remove(0);
    assert_eq!((ada.track_count, ada.album_count), (2, 1));
    let billed = AlbumQuery {
        artist_key: Some(ada.key),
        ..Default::default()
    };
    let local = pair
        .local
        .albums(billed.clone(), everything)
        .await
        .expect("local");
    assert_eq!(
        local,
        pair.wire.albums(billed, everything).await.expect("wire")
    );
    assert_eq!(local.albums.len(), 1);

    let artist_queries = [
        ArtistQuery::default(),
        ArtistQuery {
            search: Some("o".into()),
            ..Default::default()
        },
        ArtistQuery {
            sort: vec![crit(ArtistSortField::Tracks, true)],
            ..Default::default()
        },
        ArtistQuery {
            sort: vec![crit(ArtistSortField::Albums, false)],
            ..Default::default()
        },
        ArtistQuery {
            sort: vec![crit(ArtistSortField::Name, true)],
            ..Default::default()
        },
    ];
    for query in artist_queries {
        for page in [everything, window] {
            let local = pair
                .local
                .artists(query.clone(), page)
                .await
                .expect("local");
            let wire = pair.wire.artists(query.clone(), page).await.expect("wire");
            assert_eq!(local, wire, "{query:?} {page:?}");
        }
    }
    let by_tracks = ArtistQuery {
        sort: vec![crit(ArtistSortField::Tracks, true)],
        ..Default::default()
    };
    let top = pair
        .wire
        .artists(by_tracks, everything)
        .await
        .expect("wire");
    assert_eq!(top.artists[0].name, "Ada");

    let filters = [
        TrackFilter {
            downloaded: Some(true),
            ..Default::default()
        },
        TrackFilter {
            downloaded: Some(false),
            ..Default::default()
        },
        TrackFilter {
            year_from: Some(1990),
            year_to: Some(1999),
            ..Default::default()
        },
        TrackFilter {
            sort: api::TrackSort::Title,
            reverse: true,
            ..Default::default()
        },
        TrackFilter {
            genre: Some("Rock".into()),
            year_from: Some(2000),
            reverse: true,
            ..Default::default()
        },
    ];
    for filter in filters {
        for page in [everything, window] {
            let local = pair
                .local
                .tracks(filter.clone(), page)
                .await
                .expect("local");
            let wire = pair.wire.tracks(filter.clone(), page).await.expect("wire");
            assert_eq!(local, wire, "{filter:?} {page:?}");
        }
    }
    let downloaded = pair
        .wire
        .tracks(
            TrackFilter {
                downloaded: Some(true),
                ..Default::default()
            },
            everything,
        )
        .await
        .expect("wire");
    let keys: Vec<&str> = downloaded.items.iter().map(|t| t.key.as_str()).collect();
    assert_eq!(keys, ["/q/b1.flac"]);
    let nineties = pair
        .wire
        .tracks(
            TrackFilter {
                year_to: Some(1999),
                ..Default::default()
            },
            everything,
        )
        .await
        .expect("wire");
    assert_eq!(nineties.total, 2, "the two tracks of the 1991 album");
    let rock_since_2000 = pair
        .wire
        .tracks(
            TrackFilter {
                genre: Some("Rock".into()),
                year_from: Some(2000),
                ..Default::default()
            },
            everything,
        )
        .await
        .expect("wire");
    let keys: Vec<&str> = rock_since_2000
        .items
        .iter()
        .map(|t| t.key.as_str())
        .collect();
    assert_eq!(
        keys,
        ["/q/c1.flac"],
        "a genre listing honours the year bounds too"
    );
    let reversed = pair
        .wire
        .tracks(
            TrackFilter {
                sort: api::TrackSort::Title,
                reverse: true,
                ..Default::default()
            },
            Page {
                offset: 0,
                limit: 1,
            },
        )
        .await
        .expect("wire");
    assert_eq!(
        reversed.items[0].title, "Echo",
        "a reversed title order starts at the last title"
    );
}

#[tokio::test]
async fn an_m3u_import_over_the_wire_keeps_the_songs_the_library_has() {
    let pair = spawn_pair().await;
    let import = pair
        .wire
        .import_playlist(
            "Imported".into(),
            "#EXTM3U\nseed-1.flac\n/old/music/seed-0.flac\n/old/gone.flac\n".into(),
            Some("/lib".into()),
        )
        .await
        .expect("import over the wire");
    assert_eq!(import.matched, 2);
    assert_eq!(import.missing, vec!["/old/gone.flac".to_string()]);
    let catalog = pair.local.playlists().await.expect("catalog");
    let playlist = catalog
        .playlists
        .iter()
        .find(|playlist| playlist.id == import.id)
        .expect("the imported playlist is in the catalog");
    assert_eq!(
        playlist.track_keys,
        vec![
            "/lib/seed-1.flac".to_string(),
            "/lib/seed-0.flac".to_string()
        ]
    );
}

#[tokio::test]
async fn playlists_round_trip_across_transports() {
    let pair = spawn_pair().await;

    let id = pair
        .wire
        .create_playlist("Over the wire".into(), vec!["/lib/seed-0.flac".into()])
        .await
        .expect("create over the wire");

    let local = pair.local.playlists().await.expect("local catalog");
    let wire = pair.wire.playlists().await.expect("wire catalog");
    assert_eq!(local, wire);
    let created = local
        .playlists
        .iter()
        .find(|playlist| playlist.id == id)
        .expect("the created playlist is in the catalog");
    assert_eq!(created.name, "Over the wire");
    assert_eq!(created.track_keys, vec!["/lib/seed-0.flac".to_string()]);

    pair.wire
        .add_playlist_tracks(id.clone(), vec!["/lib/seed-1.flac".into()])
        .await
        .expect("add over the wire");
    pair.local
        .rename_playlist(id.clone(), "Renamed locally".into())
        .await
        .expect("rename locally");

    let catalog = pair.wire.playlists().await.expect("catalog");
    let playlist = catalog
        .playlists
        .iter()
        .find(|playlist| playlist.id == id)
        .expect("still there");
    assert_eq!(playlist.name, "Renamed locally");
    assert_eq!(playlist.track_keys.len(), 2);

    pair.wire
        .remove_playlist_track(id.clone(), 0)
        .await
        .expect("remove over the wire");
    let catalog = pair.local.playlists().await.expect("catalog");
    let playlist = catalog
        .playlists
        .iter()
        .find(|playlist| playlist.id == id)
        .expect("still there");
    assert_eq!(
        playlist.track_keys,
        vec!["/lib/seed-1.flac".to_string()],
        "position-addressed removal took the first entry"
    );

    let folder = pair
        .wire
        .create_playlist_folder("Shelf".into())
        .await
        .expect("create folder");
    pair.wire
        .move_playlist(id.clone(), Some(folder.clone()))
        .await
        .expect("move in");
    let catalog = pair.local.playlists().await.expect("catalog");
    assert!(
        catalog
            .folders
            .iter()
            .any(|entry| entry.id == folder && entry.playlist_ids.contains(&id)),
        "the folder holds the playlist: {:?}",
        catalog.folders
    );

    pair.local
        .delete_playlist(id.clone())
        .await
        .expect("delete locally");
    let catalog = pair.wire.playlists().await.expect("catalog");
    assert!(!catalog.playlists.iter().any(|playlist| playlist.id == id));
}

/// A row's artwork ref is the client's whole decision: absent means there is
/// no picture, so a grid draws its placeholder without a request. Both
/// transports must agree on that, and on the version that keys the cache.
#[tokio::test]
async fn artwork_refs_agree_across_transports() {
    let pair = spawn_pair().await;

    let local = pair
        .local
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("local tracks");
    let wire = pair
        .wire
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("wire tracks");
    assert_eq!(local.items, wire.items, "rows agree across transports");
    assert!(
        local.items.iter().all(|track| track.artwork.is_none()),
        "a track with no cover advertises none: {:?}",
        local.items
    );

    let request = api::ArtworkRequest {
        target: api::ArtworkTarget::Track("/lib/seed-0.flac".into()),
        hq: false,
    };
    assert_eq!(
        pair.local
            .artwork(request.clone())
            .await
            .err()
            .map(|error| error.code),
        pair.wire
            .artwork(request)
            .await
            .err()
            .map(|error| error.code),
    );

    let cover = pair._dir.path().join("cover.png");
    std::fs::write(&cover, b"\x89PNG\r\n\x1a\nnot-really-an-image").expect("write cover");
    let mut with_art = track("/lib/seed-0.flac");
    with_art.cover = Some(cover.to_string_lossy().into_owned());
    pair.database
        .upsert_tracks(&config::Source::default(), &[with_art])
        .await
        .expect("re-seed with a cover");

    let local = pair
        .local
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("local tracks");
    let wire = pair
        .wire
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("wire tracks");
    let art = local
        .items
        .iter()
        .find(|track| track.key == "/lib/seed-0.flac")
        .and_then(|track| track.artwork.clone())
        .expect("the row now advertises artwork");
    assert_eq!(
        art.target,
        api::ArtworkTarget::Track("/lib/seed-0.flac".into())
    );
    assert_eq!(local.items, wire.items, "the version crosses the wire");

    let request = api::ArtworkRequest {
        target: art.target.clone(),
        hq: false,
    };
    let bytes = pair
        .wire
        .artwork(request.clone())
        .await
        .expect("artwork over the wire");
    assert!(!bytes.bytes.is_empty());
    assert_eq!(
        bytes.content_type,
        pair.local
            .artwork(request)
            .await
            .expect("artwork locally")
            .content_type
    );
}

/// Deleting from disk is the one API call that destroys something outside
/// the database, so its guard has to hold identically on both transports.
#[tokio::test]
async fn mutations_agree_across_transports() {
    let pair = spawn_pair().await;

    let keys = vec!["/lib/seed-0.flac".to_string()];
    let local = pair.local.delete_tracks(keys.clone(), true).await;
    let wire = pair.wire.delete_tracks(keys.clone(), true).await;
    assert!(local.is_err(), "outside the library roots: {local:?}");
    assert_eq!(
        local.err().map(|error| error.code),
        wire.err().map(|error| error.code),
    );
    assert_eq!(
        pair.local
            .tracks(TrackFilter::default(), Page::default())
            .await
            .expect("tracks")
            .total,
        2,
        "a refused delete changed nothing"
    );

    let patch = api::TrackMetadataPatch {
        key: "/lib/seed-0.flac".into(),
        title: Some("renamed".into()),
        ..Default::default()
    };
    assert_eq!(
        pair.local
            .update_track_metadata(patch.clone())
            .await
            .err()
            .map(|error| error.code),
        pair.wire
            .update_track_metadata(patch)
            .await
            .err()
            .map(|error| error.code),
    );

    let upload = api::ArtworkUpload {
        target: api::ArtworkTarget::Album("album-1".into()),
        content_type: "image/png".into(),
        bytes: b"\x89PNG\r\n\x1a\nnot an image".to_vec(),
    };
    let local = pair.local.upload_artwork(upload.clone()).await;
    assert_eq!(
        local.as_ref().err().map(|error| error.code),
        Some(ErrorCode::InvalidInput),
        "got {local:?}"
    );
    assert_eq!(
        local.err().map(|error| error.code),
        pair.wire
            .upload_artwork(upload)
            .await
            .err()
            .map(|error| error.code),
    );
}
