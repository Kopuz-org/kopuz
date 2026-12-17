use super::*;

#[tokio::test]
async fn cli_playback_and_search_work_over_each_transport() {
    let pair = spawn_pair().await;
    for api in [&pair.local as &dyn KopuzApi, &pair.wire, &pair.tcp] {
        let tracks = ctl::execute(
            api,
            ctl::Command::Search {
                query: "seed".into(),
                page: ctl::PageArgs {
                    offset: 1,
                    limit: 1,
                },
            },
            None,
        )
        .await
        .expect("search");
        assert_eq!(tracks.as_array().unwrap().len(), 1);
        let key = tracks[0]["key"].as_str().unwrap().to_string();
        ctl::execute(
            api,
            ctl::Command::Play {
                keys: vec![key.clone()],
                next: false,
                append: false,
            },
            None,
        )
        .await
        .expect("play");
        wait_state(api, "playing", |state| state.phase == Phase::Playing).await;
        ctl::execute(api, ctl::Command::Pause, None)
            .await
            .expect("pause");
        wait_state(api, "paused", |state| state.phase == Phase::Paused).await;
        ctl::execute(api, ctl::Command::Volume { percent: 36 }, None)
            .await
            .expect("volume");
        wait_state(api, "volume applied", |state| {
            (state.volume - 0.36).abs() < f32::EPSILON
        })
        .await;
        let status = ctl::execute(api, ctl::Command::Status, None)
            .await
            .expect("status");
        assert_eq!(status["queue_length"], 1);
        assert_eq!(status["volume_percent"], 36.0);
        let queue = ctl::execute(
            api,
            ctl::Command::Queue(ctl::PageArgs {
                offset: 0,
                limit: 1,
            }),
            None,
        )
        .await
        .expect("queue");
        assert_eq!(queue[0]["key"], key);
        ctl::execute(
            api,
            ctl::Command::Play {
                keys: vec![key.clone()],
                next: true,
                append: false,
            },
            None,
        )
        .await
        .expect("play next");
        let status = ctl::execute(api, ctl::Command::Status, None)
            .await
            .expect("status after play next");
        assert_eq!(status["queue_length"], 2, "queued behind, not replacing");
        assert_eq!(status["phase"], "paused", "what plays now is left alone");
        ctl::execute(api, ctl::Command::Stop, None)
            .await
            .expect("stop");
        let overflow = ctl::execute(api, ctl::Command::Seek { seconds: u64::MAX }, None)
            .await
            .expect_err("reject overflowing milliseconds");
        assert_eq!(overflow.code, ErrorCode::InvalidInput);
    }
}

#[tokio::test]
async fn cli_source_credentials_are_write_only_over_each_transport() {
    let pair = spawn_pair().await;
    for api in [&pair.local as &dyn KopuzApi, &pair.wire, &pair.tcp] {
        let added = ctl::execute(
            api,
            ctl::Command::Source {
                command: ctl::SourceCommand::Add {
                    service: "jellyfin".into(),
                    name: "CLI server".into(),
                    url: Some("https://jelly.example".into()),
                    fields: Vec::new(),
                    secret_stdin: None,
                    activate: false,
                },
            },
            None,
        )
        .await
        .expect("add source");
        let id = added["id"].as_str().unwrap().to_string();
        let signed_in = ctl::execute(
            api,
            ctl::Command::Source {
                command: ctl::SourceCommand::Token {
                    id: id.clone(),
                    user_id: Some("alice".into()),
                    secret_stdin: true,
                },
            },
            Some("cli-secret-never-printed".into()),
        )
        .await
        .expect("provision token");
        assert_eq!(signed_in["authenticated"], true);
        assert!(!signed_in.to_string().contains("cli-secret-never-printed"));
        let listed = ctl::execute(
            api,
            ctl::Command::Source {
                command: ctl::SourceCommand::List,
            },
            None,
        )
        .await
        .expect("list sources");
        assert!(!listed.to_string().contains("cli-secret-never-printed"));
        assert!(
            listed
                .as_array()
                .unwrap()
                .iter()
                .any(|source| source["id"] == id)
        );
        ctl::execute(
            api,
            ctl::Command::Source {
                command: ctl::SourceCommand::Logout { id: id.clone() },
            },
            None,
        )
        .await
        .expect("logout");
        assert!(
            !api.sources()
                .await
                .unwrap()
                .iter()
                .find(|source| source.id == id)
                .unwrap()
                .authenticated
        );
        ctl::execute(
            api,
            ctl::Command::Source {
                command: ctl::SourceCommand::Remove { id: id.clone() },
            },
            None,
        )
        .await
        .expect("remove source");
        assert!(
            !api.sources()
                .await
                .unwrap()
                .iter()
                .any(|source| source.id == id)
        );
    }
}

#[tokio::test]
async fn a_zero_sync_interval_still_syncs_a_source_never_synced() {
    let pair = spawn_pair().await;
    activate_jellyfin(&pair, 0).await;
    spawn_auto_sync(&pair);

    for kind in [
        api::JobKind::LibrarySync,
        api::JobKind::PlaylistSync,
        api::JobKind::FavoritesSync,
    ] {
        assert!(wait_job(&pair.wire, kind).await.automatic, "{kind:?}");
    }
}

#[tokio::test]
async fn a_zero_sync_interval_starts_no_syncs_of_a_synced_source() {
    let pair = spawn_pair().await;
    let source = config::Source::Server("srv-1".into());
    // Synced long ago, so only the interval keeps the syncs from being due.
    for kind in [
        api::JobKind::LibrarySync,
        api::JobKind::PlaylistSync,
        api::JobKind::FavoritesSync,
    ] {
        let key = daemon::auto_sync::stamp_key(kind).expect("a sync kind");
        pair.database
            .meta_put(key, source.as_str(), "0")
            .await
            .expect("stamped");
    }
    activate_jellyfin(&pair, 0).await;
    spawn_auto_sync(&pair);

    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(pair.local.jobs().await.expect("jobs").is_empty());

    // Raising it from 0 is a change the running schedule must notice.
    let report = pair
        .local
        .edit_config(vec![config::SettingsEdit::Library(
            config::LibraryEdit::SyncIntervalMinutes(60),
        )])
        .await
        .expect("interval set");
    assert_eq!(report.outcomes, vec![api::EditOutcome::Applied]);
    assert!(
        wait_job(&pair.wire, api::JobKind::LibrarySync)
            .await
            .automatic,
        "the schedule re-armed"
    );
}

#[tokio::test]
async fn the_daemons_own_folder_scan_is_automatic_and_a_users_is_not() {
    let pair = spawn_pair().await;
    let music = tempfile::tempdir().expect("tempdir");
    pair.config_service
        .mutate_state(
            &[config::SettingKey::Library(
                config::LibraryKey::LocalSources,
            )],
            |config| {
                config.library.local_sources =
                    vec![config::SavedLocalSource::default_library(vec![
                        music.path().to_path_buf(),
                    ])];
            },
        )
        .await
        .expect("config saved");
    daemon::folder_scan::spawn(
        pair.jobs.clone(),
        pair.library.clone(),
        pair.session.settings_watch(),
        pair.session.subscribe(),
        true,
    );
    let scheduled = wait_job(&pair.local, api::JobKind::Scan).await;
    assert!(scheduled.automatic);
    all_jobs_settled(&pair.local).await;

    let user = pair
        .wire
        .start_job(api::JobKind::Scan)
        .await
        .expect("a user's scan starts");
    let jobs = pair.wire.jobs().await.expect("wire jobs");
    let started = jobs
        .iter()
        .find(|job| job.id == user.job_id)
        .expect("the user's scan is listed");
    assert!(!started.automatic);
}

/// The connection dot reads the daemon's probe off the source row, the same on both transports.
#[tokio::test]
async fn the_active_sources_status_is_the_daemons_probe() {
    let pair = spawn_pair().await;
    wait_probed(&pair).await;
    let local = active_state(pair.local.sources().await.expect("local sources"));
    let wire = active_state(pair.wire.sources().await.expect("wire sources"));
    assert_eq!(
        local,
        Some(api::SourceState::Online),
        "a folder source is always reachable"
    );
    assert_eq!(wire, local, "the wire reports what the daemon holds");
}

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

/// A local library has no recommender to signal, so the capability is off and
/// the op refuses. The refusal is the contract: it has to arrive as
/// `Unsupported` over the wire too, not as a transport failure, because that
/// is what tells a client the button should never have been drawn.
#[tokio::test]
async fn dont_recommend_is_refused_by_a_source_without_it() {
    let pair = spawn_pair().await;
    let local = pair
        .local
        .dont_recommend("/lib/seed-0.flac".into())
        .await
        .expect_err("local source has no recommender");
    let wire = pair
        .wire
        .dont_recommend("/lib/seed-0.flac".into())
        .await
        .expect_err("same over the wire");
    assert_eq!(local.code, ErrorCode::Unsupported);
    assert_eq!(wire.code, ErrorCode::Unsupported);

    let caps = pair
        .wire
        .sources()
        .await
        .expect("sources")
        .into_iter()
        .find(|source| source.active)
        .expect("an active source")
        .capabilities;
    assert!(!caps.dont_recommend);
}

/// Both calls answer `Unsupported` on both transports, not a transport error.
#[tokio::test]
async fn accounts_are_refused_by_a_source_without_them() {
    let pair = spawn_pair().await;
    let draft = api::SourceDraft {
        name: "Home".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", "https://jelly.example")],
        ..Default::default()
    };
    let server = pair.wire.upsert_source(draft).await.expect("add server");
    let local_id = pair
        .wire
        .sources()
        .await
        .expect("sources")
        .into_iter()
        .find(|source| source.active)
        .expect("an active source")
        .id;

    for id in [local_id, server.id.clone()] {
        let listed = [
            pair.local.accounts(id.clone()).await.expect_err("local"),
            pair.wire.accounts(id.clone()).await.expect_err("wire"),
        ];
        let switched = [
            pair.local
                .switch_account(id.clone(), Some("brand".into()))
                .await
                .expect_err("local"),
            pair.wire
                .switch_account(id.clone(), None)
                .await
                .expect_err("wire"),
        ];
        for error in listed.iter().chain(&switched) {
            assert_eq!(error.code, ErrorCode::Unsupported, "{id}: {error:?}");
        }
    }

    let sources = pair.wire.sources().await.expect("sources");
    assert!(sources.iter().all(|source| !source.capabilities.accounts));
    assert_eq!(sources, pair.local.sources().await.expect("local sources"));

    let missing = [
        pair.local.accounts("nope".into()).await.expect_err("local"),
        pair.wire.accounts("nope".into()).await.expect_err("wire"),
    ];
    assert_eq!(missing[0].code, missing[1].code);
}

/// Switching an inactive source touches no network and no playback.
#[tokio::test]
async fn an_account_choice_is_kept_with_its_source() {
    let pair = spawn_pair().await;
    let draft = api::SourceDraft {
        name: "Music".into(),
        service: "ytmusic".into(),
        values: vec![api::FieldValue::new("auth_method", "browser")],
        ..Default::default()
    };
    let added = pair.wire.upsert_source(draft).await.expect("add source");
    assert!(!added.capabilities.accounts, "no sign-in, no accounts");
    pair.local
        .provision_credentials(api::CredentialProvision {
            server_id: added.id.clone(),
            secret: "SAPISID=not-a-real-cookie".into(),
            user_id: Some("yt-test".into()),
            browser: None,
        })
        .await
        .expect("provision");

    let switched = pair
        .wire
        .switch_account(added.id.clone(), Some("brand-1".into()))
        .await
        .expect("switch over the wire");
    assert!(switched.capabilities.accounts);
    assert!(
        !switched.active,
        "switching an account does not switch sources"
    );
    let stored = |pair: &Pair, id: String| {
        let database = pair.database.clone();
        async move { database.load_server(&id).await.unwrap().unwrap().account }
    };
    assert_eq!(
        stored(&pair, added.id.clone()).await.as_deref(),
        Some("brand-1")
    );

    let back = pair
        .local
        .switch_account(added.id.clone(), None)
        .await
        .expect("switch back locally");
    assert_eq!(back, switched, "the row a client renders does not change");
    assert_eq!(stored(&pair, added.id.clone()).await, None);
}

#[tokio::test]
async fn library_actions_are_refused_by_a_source_without_them() {
    let pair = spawn_pair().await;
    for side in [&pair.local as &dyn KopuzApi, &pair.wire] {
        let refusals = [
            side.rate("/lib/seed-0.flac".into(), api::Rating::Dislike)
                .await
                .expect_err("no rating"),
            side.follow("artist".into(), true)
                .await
                .expect_err("no following"),
            side.save("/lib/seed-0.flac".into(), true)
                .await
                .expect_err("no saving"),
            side.remove_from_history("token".into())
                .await
                .expect_err("no history"),
        ];
        for refusal in refusals {
            assert_eq!(refusal.code, ErrorCode::Unsupported, "{refusal:?}");
        }
    }

    let caps = pair
        .wire
        .sources()
        .await
        .expect("sources")
        .into_iter()
        .find(|source| source.active)
        .expect("an active source")
        .capabilities;
    assert!(!caps.rate && !caps.follow && !caps.save);
    assert!(!caps.remove_from_history && !caps.playlist_details);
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
async fn album_letters_agree_across_transports() {
    let pair = spawn_pair().await;
    let by_title = api::AlbumQuery {
        sort: vec![config::SortCriterion::new(
            config::AlbumSortField::Title,
            config::SortDirection::Asc,
        )],
        ..api::AlbumQuery::default()
    };
    let by_name = api::ArtistQuery {
        sort: vec![config::SortCriterion::new(
            config::ArtistSortField::Name,
            config::SortDirection::Asc,
        )],
        ..api::ArtistQuery::default()
    };
    assert_eq!(
        pair.local
            .album_letters(by_title.clone())
            .await
            .expect("local"),
        pair.wire.album_letters(by_title).await.expect("wire"),
    );
    assert_eq!(
        pair.local
            .artist_letters(by_name.clone())
            .await
            .expect("local"),
        pair.wire.artist_letters(by_name).await.expect("wire"),
    );
    assert!(
        pair.wire
            .album_letters(api::AlbumQuery::default())
            .await
            .expect("wire")
            .is_empty(),
        "no title order, no rail"
    );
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

/// Neither service is configured in this harness, so both transports must
/// agree on saying so rather than one erroring and the other answering
/// empty -- the failure mode a second implementation would inherit.
#[tokio::test]
async fn catalog_and_radio_report_absence_identically() {
    let pair = spawn_pair().await;

    assert_eq!(
        pair.local.catalog(None).await.err().map(|e| e.code),
        pair.wire.catalog(None).await.err().map(|e| e.code),
    );

    let request = api::CatalogDetailRequest::new(api::CatalogItemKind::Album, "MPRE1");
    assert_eq!(
        pair.local
            .catalog_detail(request.clone())
            .await
            .err()
            .map(|e| e.code),
        pair.wire
            .catalog_detail(request)
            .await
            .err()
            .map(|e| e.code),
    );

    assert_eq!(
        pair.local.radio_stations().await.err().map(|e| e.code),
        pair.wire.radio_stations().await.err().map(|e| e.code),
    );
    assert_eq!(
        pair.local
            .pin_radio_station("st-1".into(), true)
            .await
            .err()
            .map(|e| e.code),
        pair.wire
            .pin_radio_station("st-1".into(), true)
            .await
            .err()
            .map(|e| e.code),
    );

    let url = "file:///nonexistent/registry.json".to_string();
    assert_eq!(
        pair.local
            .validate_radio_registry(url.clone())
            .await
            .err()
            .map(|e| e.code),
        pair.wire
            .validate_radio_registry(url)
            .await
            .err()
            .map(|e| e.code),
    );
}

/// A folder library starts no radio, so "For you" is unavailable rather than an error, on both transports.
#[tokio::test]
async fn for_you_without_track_radio_hides_the_row_on_both_transports() {
    let pair = spawn_pair().await;
    pair.local
        .set_favorite("/lib/seed-0.flac".into(), true)
        .await
        .expect("a like to seed from");
    let hidden = api::ForYou::Unavailable(api::ForYouUnavailable::NoTrackRadio);

    assert_eq!(pair.local.for_you().await, Ok(hidden.clone()));
    assert_eq!(pair.wire.for_you().await, Ok(hidden.clone()));
    assert_eq!(pair.local.refresh_for_you().await, Ok(hidden.clone()));
    assert_eq!(pair.wire.refresh_for_you().await, Ok(hidden));
}

/// A folder library's Discover rows agree on both transports and hold until a refresh, even past a play.
#[tokio::test]
async fn discover_rows_agree_across_transports_and_hold_until_refreshed() {
    let pair = spawn_pair().await;
    let local = config::Source::default();
    let names: Vec<String> = (0..30).map(|n| format!("al-{n}")).collect();
    let tracks: Vec<Track> = names
        .iter()
        .map(|name| Track {
            album_id: name.clone(),
            ..track(&format!("/lib/{name}.flac"))
        })
        .collect();
    pair.database.upsert_tracks(&local, &tracks).await.unwrap();
    let albums: Vec<reader::Album> = names
        .iter()
        .map(|name| reader::Album {
            id: name.clone(),
            title: name.clone(),
            artist: "Ada".into(),
            genre: String::new(),
            year: 0,
            cover_path: None,
            manual_cover: false,
            artist_id: None,
            artist_key: None,
        })
        .collect();
    pair.database.upsert_albums(&local, &albums).await.unwrap();
    let active = pair
        .wire
        .sources()
        .await
        .unwrap()
        .into_iter()
        .find(|source| source.active)
        .expect("an active source");
    assert!(active.capabilities.complete_play_history);

    let first = pair.local.discover_rows().await.unwrap();
    assert_eq!(pair.wire.discover_rows().await, Ok(first.clone()));
    assert!(first.mixes.is_empty());
    assert!(!first.never_played.is_empty());
    let picked = first.never_played[0].id.clone();
    pair.database
        .bump_listen_count(&local, &format!("/lib/{picked}.flac"))
        .await
        .unwrap();

    assert_eq!(
        pair.wire.discover_rows().await,
        Ok(first),
        "held until refreshed"
    );
    let refreshed = pair.wire.refresh_discover_rows().await.unwrap();
    assert!(
        refreshed
            .never_played
            .iter()
            .all(|album| album.id != picked),
        "a played album leaves the row once it is picked again"
    );
    assert_eq!(pair.local.discover_rows().await, Ok(refreshed));
}

/// Opening a page the source does not have fails the same way on both transports.
#[tokio::test]
async fn catalog_pages_agree_across_transports() {
    let pair = spawn_pair().await;

    let active = |sources: Vec<api::SourceInfo>| {
        sources
            .into_iter()
            .find(|source| source.active)
            .expect("an active source")
            .capabilities
    };
    let local = active(pair.local.sources().await.expect("local sources"));
    let wire = active(pair.wire.sources().await.expect("wire sources"));
    assert_eq!(local, wire);
    assert!(local.pages.is_empty(), "a local library declares no pages");

    let request = api::CatalogDetailRequest::page("FEmusic_home");
    let local = pair.local.catalog_detail(request.clone()).await;
    let wire = pair.wire.catalog_detail(request).await;
    assert_eq!(
        local.as_ref().err().map(|e| e.code),
        Some(ErrorCode::Unsupported)
    );
    assert_eq!(local.err().map(|e| e.code), wire.err().map(|e| e.code));
}

/// An unknown filter fails the same way on both transports, not empty on one.
#[tokio::test]
async fn search_filters_agree_across_transports() {
    let pair = spawn_pair().await;

    let plain = api::SearchRequest::new("seed");
    let local = pair
        .local
        .search(plain.clone())
        .await
        .expect("local search");
    let wire = pair.wire.search(plain).await.expect("wire search");
    assert_eq!(local, wire);
    assert!(
        !local.tracks.is_empty(),
        "the plain search still finds rows"
    );
    assert!(local.shelves.is_empty() && local.continuation.is_none());

    let caps = pair
        .wire
        .sources()
        .await
        .expect("sources")
        .into_iter()
        .find(|source| source.active)
        .expect("an active source")
        .capabilities;
    assert!(caps.search_filters.is_empty());

    let filtered = api::SearchRequest::filtered("seed", "songs");
    assert_eq!(
        pair.local
            .search(filtered.clone())
            .await
            .err()
            .map(|e| e.code),
        pair.wire.search(filtered).await.err().map(|e| e.code),
    );
    let local = pair.local.search_suggestions("se".into()).await;
    let wire = pair.wire.search_suggestions("se".into()).await;
    assert_eq!(local.map_err(|e| e.code), wire.map_err(|e| e.code));
}

/// A source row is what a settings page renders. Both transports must agree
/// on it, and neither may carry a credential back out.
#[tokio::test]
async fn sources_agree_across_transports_and_carry_no_secret() {
    let pair = spawn_pair().await;
    wait_probed(&pair).await;

    let local = pair.local.sources().await.expect("local sources");
    let wire = pair.wire.sources().await.expect("wire sources");
    assert_eq!(local, wire);
    assert_eq!(local.len(), 1, "just the default local library: {local:?}");
    assert!(local[0].active, "the default library is active");
    assert!(local[0].authenticated, "a local library needs no sign-in");
    assert_eq!(local[0].service.id, "folders");
    assert!(!local[0].needs_network);
    assert_eq!(local[0].sign_in, api::SignInKind::None);
    assert!(
        local[0]
            .settings
            .iter()
            .any(|field| matches!(field.kind, api::FieldKind::Directories)),
        "its folders are a settings row: {:?}",
        local[0].settings
    );

    let draft = api::SourceDraft {
        name: "Home".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", "https://jelly.example")],
        ..Default::default()
    };
    let added = pair.wire.upsert_source(draft).await.expect("add server");
    assert!(!added.authenticated, "a new server has no credentials yet");
    assert_eq!(added.detail.as_deref(), Some("https://jelly.example"));
    assert_eq!(
        added.sign_in,
        api::SignInKind::Password,
        "a Jellyfin server signs in with a username and a password"
    );

    pair.local
        .provision_credentials(api::CredentialProvision {
            server_id: added.id.clone(),
            secret: "a-token-nobody-should-see".into(),
            user_id: Some("alice".into()),
            browser: None,
        })
        .await
        .expect("provision");

    let sources = pair.wire.sources().await.expect("wire sources");
    let server = sources
        .iter()
        .find(|source| source.id == added.id)
        .expect("the server is listed");
    assert!(server.authenticated, "it is signed in now");
    assert_eq!(server.sign_in, api::SignInKind::None, "nothing left to do");
    let rendered = format!("{sources:?}");
    assert!(
        !rendered.contains("a-token-nobody-should-see"),
        "no response may carry the secret: {rendered}"
    );

    let bad = api::SourceDraft {
        name: "No URL".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", "not-a-url")],
        ..Default::default()
    };
    assert_eq!(
        pair.local
            .upsert_source(bad.clone())
            .await
            .err()
            .map(|error| error.code),
        pair.wire.upsert_source(bad).await.err().map(|e| e.code),
    );

    pair.wire
        .delete_source(added.id.clone())
        .await
        .expect("delete");
    assert_eq!(pair.local.sources().await.expect("sources").len(), 1);
}

/// A folder source is created, edited and deleted through the same calls as a
/// server, with its folders carried as one field value.
#[tokio::test]
async fn a_folder_source_is_managed_through_the_generic_source_calls() {
    let pair = spawn_pair().await;
    let music = tempfile::tempdir().expect("tempdir");
    let more = tempfile::tempdir().expect("tempdir");
    let path = |dir: &tempfile::TempDir| dir.path().display().to_string();
    let folders =
        |paths: &[String]| api::FieldValue::new("directories", api::encode_directories(paths));

    let services = pair.wire.services().await.expect("services");
    let offered = services
        .iter()
        .find(|service| service.id == "folders")
        .expect("folders are offered like any service");
    assert!(
        offered
            .fields
            .iter()
            .any(|field| field.key == "directories"
                && matches!(field.kind, api::FieldKind::Directories)),
        "{offered:?}"
    );

    let empty = api::SourceDraft {
        name: "Jazz".into(),
        service: "folders".into(),
        values: vec![folders(&[])],
        ..Default::default()
    };
    let check = pair
        .wire
        .check_source_draft(empty.clone())
        .await
        .expect("check");
    assert_eq!(
        check,
        pair.local
            .check_source_draft(empty.clone())
            .await
            .expect("check")
    );
    assert!(
        check
            .problems
            .iter()
            .any(|problem| problem.field.as_deref() == Some("directories")),
        "a folder source needs a folder: {check:?}"
    );
    assert_eq!(
        pair.wire.upsert_source(empty).await.err().map(|e| e.code),
        Some(ErrorCode::InvalidInput)
    );

    let created = pair
        .wire
        .upsert_source(api::SourceDraft {
            name: "Jazz".into(),
            service: "folders".into(),
            values: vec![folders(&[path(&music)])],
            ..Default::default()
        })
        .await
        .expect("create");
    assert_eq!(created.name, "Jazz");
    assert_eq!(created.service.id, "folders");
    assert!(created.authenticated && !created.needs_network);
    assert_eq!(
        api::spec_value(&created.settings, "directories").map(api::decode_directories),
        Some(vec![path(&music)])
    );
    wait_probed(&pair).await;
    let listed = pair.local.sources().await.expect("sources");
    assert_eq!(listed, pair.wire.sources().await.expect("sources"));
    assert_eq!(listed.len(), 2, "{listed:?}");

    let renamed = pair
        .local
        .upsert_source(api::SourceDraft {
            id: Some(created.id.clone()),
            name: "Bebop".into(),
            service: "folders".into(),
            values: vec![folders(&[path(&music), path(&more)])],
            ..Default::default()
        })
        .await
        .expect("edit");
    assert_eq!(renamed.id, created.id);
    assert_eq!(renamed.name, "Bebop");
    assert_eq!(
        api::spec_value(&renamed.settings, "directories").map(api::decode_directories),
        Some(vec![path(&music), path(&more)])
    );

    let narrowed = pair
        .wire
        .set_source_settings(created.id.clone(), vec![folders(&[path(&more)])])
        .await
        .expect("set folders");
    assert_eq!(
        api::spec_value(&narrowed.settings, "directories").map(api::decode_directories),
        Some(vec![path(&more)])
    );
    assert_eq!(narrowed.name, "Bebop", "the name is left alone");

    assert_eq!(
        pair.wire
            .validate_source(created.id.clone())
            .await
            .expect("validate"),
        api::SourceState::Online
    );

    let filed = config::Source::from_column(&created.id);
    pair.database
        .upsert_tracks(&filed, &[track("/jazz/a.flac"), track("/jazz/b.flac")])
        .await
        .expect("seed the folder source");
    let library_before = pair
        .database
        .tracks_count(&db::TrackFilter::new(config::Source::default()))
        .await
        .expect("count");

    pair.wire
        .delete_source(created.id.clone())
        .await
        .expect("delete");
    let left = pair.local.sources().await.expect("sources");
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(
        pair.database
            .tracks_count(&db::TrackFilter::new(filed.clone()))
            .await
            .expect("count"),
        0,
        "a deleted folder source leaves no tracks behind"
    );
    assert!(
        pair.database
            .artists(&filed)
            .await
            .expect("artists")
            .is_empty(),
        "nor artists"
    );
    assert_eq!(
        pair.database
            .tracks_count(&db::TrackFilter::new(config::Source::default()))
            .await
            .expect("count"),
        library_before,
        "the other library is untouched"
    );
    assert_eq!(
        pair.local
            .delete_source(created.id)
            .await
            .err()
            .map(|e| e.code),
        Some(ErrorCode::NotFound)
    );
}

/// A source's own options round-trip, and answering one key leaves the others
/// alone.
#[tokio::test]
async fn source_settings_round_trip_without_touching_what_was_not_answered() {
    let pair = spawn_pair().await;

    let added = pair
        .wire
        .upsert_source(api::SourceDraft {
            name: "Music".into(),
            service: "applemusic".into(),
            values: vec![
                api::FieldValue::new("storefront", "gb"),
                api::FieldValue::new("language", "en"),
                api::FieldValue::new("browser", "chrome"),
            ],
            ..Default::default()
        })
        .await
        .expect("add server");
    assert_eq!(
        api::spec_value(&added.settings, "storefront"),
        Some("gb"),
        "the form's answers come back as its settings: {:?}",
        added.settings
    );

    let updated = pair
        .local
        .set_source_settings(
            added.id.clone(),
            vec![api::FieldValue::new("storefront", "jp")],
        )
        .await
        .expect("set settings");
    assert_eq!(api::spec_value(&updated.settings, "storefront"), Some("jp"));
    assert_eq!(
        api::spec_value(&updated.settings, "language"),
        Some("en"),
        "a key nobody answered is left alone: {:?}",
        updated.settings
    );
    assert_eq!(
        pair.wire.sources().await.expect("wire sources"),
        pair.local.sources().await.expect("local sources"),
    );
}
