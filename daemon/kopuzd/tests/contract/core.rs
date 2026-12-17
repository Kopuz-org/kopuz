use super::*;

#[tokio::test]
async fn clippsly_quota_and_large_uploads_agree_across_transports() {
    let (pair, id, server) = clippsly_pair().await;
    for api in [&pair.local as &dyn KopuzApi, &pair.wire, &pair.tcp] {
        let source = api
            .sources()
            .await
            .unwrap()
            .into_iter()
            .find(|row| row.id == id)
            .unwrap();
        assert!(source.capabilities.uploads && source.capabilities.storage_quota);
        assert!(source.authenticated);
        assert!(!format!("{source:?}").contains("mock-password"));
        let quota = api.storage_quota(id.clone()).await.unwrap();
        assert_eq!(quota.used_bytes, 10);
        assert_eq!(quota.remaining_bytes, 9_999_990);
        api.upload_track(api::TrackUpload {
            source_id: id.clone(),
            filename: "song.flac".into(),
            content: vec![b'a'; 5 * 1024 * 1024],
            album: None,
        })
        .await
        .unwrap();
        assert_eq!(
            api.upload_targets(id.clone()).await.unwrap(),
            api::UploadTargets {
                albums: vec![api::UploadAlbum {
                    id: "7".into(),
                    title: "Hits".into(),
                    artist: Some("Ada".into()),
                }],
                new_albums: true,
            }
        );
        let file = |filename: &str| api::UploadFile {
            filename: filename.into(),
            content: vec![b'a'; 1024 * 1024 + 7],
        };
        api.upload_album(api::AlbumUpload {
            source_id: id.clone(),
            title: " New album ".into(),
            artist: Some("Ada".into()),
            files: vec![file("one.flac"), file("two.flac")],
        })
        .await
        .unwrap();
        let error = api
            .upload_album(api::AlbumUpload {
                source_id: id.clone(),
                title: "New album".into(),
                artist: None,
                files: Vec::new(),
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        let added = CLIPPSLY_ALBUM_ADDS.load(std::sync::atomic::Ordering::SeqCst);
        api.upload_track(api::TrackUpload {
            source_id: id.clone(),
            filename: "song.flac".into(),
            content: vec![b'a'; 5 * 1024 * 1024],
            album: Some("7".into()),
        })
        .await
        .unwrap();
        assert_eq!(
            CLIPPSLY_ALBUM_ADDS.load(std::sync::atomic::Ordering::SeqCst),
            added + 1
        );
        let error = api
            .upload_track(api::TrackUpload {
                source_id: id.clone(),
                filename: "song.flac".into(),
                content: vec![],
                album: None,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert_eq!(
            api.storage_quota(config::DEFAULT_LOCAL_ID.into())
                .await
                .unwrap_err()
                .code,
            ErrorCode::Unsupported
        );
    }
    assert!(!server.is_finished(), "the mock server failed");
    server.abort();
}

#[tokio::test]
async fn clippsly_wire_rejects_truncated_oversized_and_changed_upload_metadata() {
    let (pair, id, server) = clippsly_pair().await;
    let mut client =
        proto::kopuz_client::KopuzClient::connect(format!("http://{}", pair.tcp_address))
            .await
            .unwrap();
    let header = proto::TrackUploadChunk {
        source_id: id.clone(),
        filename: "song.flac".into(),
        total_bytes: 4,
        content: Vec::new(),
        album: None,
    };
    for chunks in [
        vec![],
        vec![header.clone()],
        vec![proto::TrackUploadChunk {
            total_bytes: api::MAX_MUSIC_UPLOAD_BYTES as u64 + 1,
            ..header.clone()
        }],
        vec![
            header.clone(),
            proto::TrackUploadChunk {
                content: vec![0; 5],
                ..Default::default()
            },
        ],
        vec![
            header.clone(),
            proto::TrackUploadChunk {
                source_id: id.clone(),
                content: vec![0; 4],
                ..Default::default()
            },
        ],
        vec![
            header.clone(),
            proto::TrackUploadChunk {
                album: Some("7".into()),
                content: vec![0; 4],
                ..Default::default()
            },
        ],
        vec![proto::TrackUploadChunk {
            album: Some(String::new()),
            ..header.clone()
        }],
    ] {
        let request = tonic::Request::new(tokio_stream::iter(chunks));
        let error = client.upload_track(request).await.unwrap_err();
        assert_eq!(error.code(), tonic::Code::InvalidArgument);
    }
    let album = proto::AlbumUploadChunk {
        source_id: id.clone(),
        title: "New album".into(),
        total_bytes: 4,
        ..Default::default()
    };
    let opening = proto::AlbumUploadChunk {
        filename: "one.flac".into(),
        total_bytes: 4,
        ..Default::default()
    };
    let content = |bytes: usize| proto::AlbumUploadChunk {
        content: vec![0; bytes],
        ..Default::default()
    };
    for chunks in [
        vec![],
        vec![album.clone()],
        vec![proto::AlbumUploadChunk {
            title: String::new(),
            ..album.clone()
        }],
        // Content before any file is named.
        vec![album.clone(), content(4)],
        // A file that stops short of its size, then one that runs over it.
        vec![album.clone(), opening.clone(), content(3)],
        vec![album.clone(), opening.clone(), content(5)],
        // A second file opened before the first is whole.
        vec![album.clone(), opening.clone(), content(2), opening.clone()],
        // Files that add up to more than the album declared.
        vec![album.clone(), opening.clone(), content(4), opening.clone()],
        vec![
            album.clone(),
            proto::AlbumUploadChunk {
                filename: "a".repeat(1025),
                ..opening.clone()
            },
            content(4),
        ],
        vec![
            album.clone(),
            opening.clone(),
            content(4),
            proto::AlbumUploadChunk {
                total_bytes: u64::MAX,
                ..opening.clone()
            },
        ],
    ] {
        let request = tonic::Request::new(tokio_stream::iter(chunks));
        let error = client.upload_album(request).await.unwrap_err();
        assert_eq!(error.code(), tonic::Code::InvalidArgument);
    }
    server.abort();
}

#[test]
fn cli_default_address_matches_the_daemon() {
    assert_eq!(client::default_socket_path(), kopuzd::default_socket_path());
}

#[tokio::test]
async fn cli_rejects_secret_and_unknown_setup_fields_before_saving() {
    let pair = spawn_pair().await;
    let ids = |sources: Vec<api::SourceInfo>| {
        sources
            .into_iter()
            .map(|source| source.id)
            .collect::<Vec<_>>()
    };
    let before = ids(pair.wire.sources().await.unwrap());
    for (service, key) in [("applemusic", "token"), ("jellyfin", "unknown")] {
        let error = ctl::execute(
            &pair.wire,
            ctl::Command::Source {
                command: ctl::SourceCommand::Add {
                    service: service.into(),
                    name: "Invalid".into(),
                    url: None,
                    fields: vec![api::FieldValue::new(key, "not-for-command-lines")],
                    secret_stdin: None,
                    activate: false,
                },
            },
            None,
        )
        .await
        .expect_err("invalid setup field");
        assert_eq!(error.code, ErrorCode::InvalidInput);
        assert!(!error.to_string().contains("not-for-command-lines"));
    }
    assert_eq!(ids(pair.wire.sources().await.unwrap()), before);
}

#[tokio::test]
async fn panicked_jobs_finish_as_failed_and_emit_an_event() {
    let pair = spawn_pair().await;
    let mut events = pair.session.subscribe();
    let job = pair
        .jobs
        .start(api::JobKind::Download, |_| panicking_job())
        .expect("job starts");

    let status = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(status) = pair
                .jobs
                .list()
                .into_iter()
                .find(|status| status.id == job.job_id)
                && status.state != api::JobState::Running
            {
                break status;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("job completion");
    assert_eq!(status.state, api::JobState::Failed);
    assert!(status.error.is_some());

    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(ApiEvent::JobFinished { id, ok, error, .. }) = events.recv().await
                && id == job.job_id
            {
                assert!(!ok);
                assert!(error.is_some());
                break;
            }
        }
    })
    .await
    .expect("job-finished event");
}

#[tokio::test]
async fn a_job_says_whether_the_daemons_schedule_started_it_on_every_transport() {
    use futures_util::StreamExt;
    let pair = spawn_pair().await;
    let mut wire_events = pair.wire.events();

    let user = pair
        .wire
        .start_job(api::JobKind::Scan)
        .await
        .expect("a user's scan starts");
    let scheduled = pair
        .jobs
        .start_as(
            api::JobKind::Download,
            daemon::jobs::Trigger::Schedule,
            |_| async { Ok(()) },
        )
        .expect("a scheduled job starts");
    all_jobs_settled(&pair.local).await;

    let local = pair.local.jobs().await.expect("local jobs");
    assert_eq!(local, pair.wire.jobs().await.expect("wire jobs"));
    assert_eq!(local, pair.tcp.jobs().await.expect("tcp jobs"));
    let flag = |id: &str| {
        local
            .iter()
            .find(|job| job.id == id)
            .map(|job| job.automatic)
    };
    assert_eq!(flag(&user.job_id), Some(false));
    assert_eq!(flag(&scheduled.job_id), Some(true));

    // The stream joins at the live position, so keep starting jobs until its events flow.
    let (mut manual_seen, mut scheduled_seen) = (false, false);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !(manual_seen && scheduled_seen) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for JobFinished events"
        );
        let _ = pair.wire.start_job(api::JobKind::Scan).await;
        let _ = pair.jobs.start_as(
            api::JobKind::Download,
            daemon::jobs::Trigger::Schedule,
            |_| async { Ok(()) },
        );
        while let Ok(Some(event)) =
            tokio::time::timeout(Duration::from_millis(300), wire_events.next()).await
        {
            match event {
                ApiEvent::JobFinished {
                    kind: api::JobKind::Scan,
                    automatic,
                    ..
                } => {
                    assert!(!automatic, "a scan the user asked for");
                    manual_seen = true;
                }
                ApiEvent::JobFinished {
                    kind: api::JobKind::Download,
                    automatic,
                    ..
                } => {
                    assert!(automatic, "a job the schedule started");
                    scheduled_seen = true;
                }
                ApiEvent::JobProgress(progress) => {
                    assert_eq!(progress.automatic, progress.kind == api::JobKind::Download);
                }
                _ => {}
            }
        }
    }
}

#[tokio::test]
async fn starting_a_running_kind_joins_the_job_on_every_transport() {
    let pair = spawn_pair().await;
    let (finish, finished) = tokio::sync::oneshot::channel::<()>();
    let running = pair
        .jobs
        .start_as(
            api::JobKind::Scan,
            daemon::jobs::Trigger::Schedule,
            |_| async move {
                let _ = finished.await;
                Ok(())
            },
        )
        .expect("the first scan starts");

    let local = pair.local.start_job(api::JobKind::Scan).await;
    let wire = pair.wire.start_job(api::JobKind::Scan).await;
    let tcp = pair.tcp.start_job(api::JobKind::Scan).await;
    assert_eq!(local.expect("joined locally"), running);
    assert_eq!(wire.expect("joined on the wire"), running);
    assert_eq!(tcp.expect("joined over tcp"), running);
    let scans = pair
        .local
        .jobs()
        .await
        .expect("jobs")
        .into_iter()
        .filter(|job| job.kind == api::JobKind::Scan)
        .count();
    assert_eq!(scans, 1, "no second scan");

    let _ = finish.send(());
    all_jobs_settled(&pair.local).await;
}

#[tokio::test]
async fn the_daemons_own_syncs_are_automatic_on_every_transport() {
    let pair = spawn_pair().await;
    activate_jellyfin(&pair, 60).await;
    spawn_auto_sync(&pair);

    for kind in [
        api::JobKind::LibrarySync,
        api::JobKind::PlaylistSync,
        api::JobKind::FavoritesSync,
    ] {
        assert!(wait_job(&pair.local, kind).await.automatic, "{kind:?}");
        assert!(
            wait_job(&pair.wire, kind).await.automatic,
            "{kind:?} on the wire"
        );
    }
}

#[tokio::test]
async fn plugins_are_not_installed_or_removed_over_tcp() {
    let pair = spawn_pair().await;
    let refused = |error: ApiError| {
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(
            error.message.contains("only from this computer"),
            "{error:?}"
        );
    };
    refused(
        pair.tcp
            .install_plugin("internet-archive".into(), vec!["archive.org".into()])
            .await
            .expect_err("install over tcp"),
    );
    refused(
        pair.tcp
            .uninstall_plugin("internet-archive".into())
            .await
            .expect_err("uninstall over tcp"),
    );
}

#[tokio::test]
async fn a_mix_reports_how_it_was_picked_on_both_transports() {
    let pair = spawn_pair().await;
    let request = SetQueueRequest {
        mode: QueueMode::Replace,
        context: QueueContext::MixRadio {
            keys: vec!["/a.wav".into(), "/b.wav".into()],
        },
        start_index: None,
        shuffle: None,
    };

    let local = pair.local.set_queue(request.clone()).await.expect("local");
    let wire = pair.wire.set_queue(request).await.expect("wire");

    assert_eq!(local.basis, Some(api::MixBasis::Metadata));
    assert_eq!(wire.basis, Some(api::MixBasis::Metadata));
    let plain = pair
        .wire
        .set_queue(replace(&["/a.wav"]))
        .await
        .expect("plain queue");
    assert_eq!(plain.basis, None);
}

#[tokio::test]
async fn reads_agree_between_local_and_wire() {
    let pair = spawn_pair().await;
    let ack = pair
        .wire
        .set_queue(replace(&["/a.wav", "/b.wav", "/c.wav"]))
        .await
        .expect("set queue over http");
    assert!(ack.rev > 0);
    wait_state(&pair.local, "committed", |state| {
        state.phase == Phase::Playing && matches!(state.intent, Intent::Committed { .. })
    })
    .await;

    let local_state = normalized(pair.local.player_state().await.expect("local state"));
    let wire_state = normalized(pair.wire.player_state().await.expect("wire state"));
    assert_eq!(local_state, wire_state);

    let local_window = pair
        .local
        .queue_window(Page::default())
        .await
        .expect("local window");
    let wire_window = pair
        .wire
        .queue_window(Page::default())
        .await
        .expect("wire window");
    assert_eq!(local_window, wire_window);
    assert_eq!(wire_window.total, 3);
}

#[tokio::test]
async fn commands_and_errors_map_identically() {
    let pair = spawn_pair().await;
    pair.wire
        .set_queue(replace(&["/a.wav", "/b.wav"]))
        .await
        .expect("set queue");
    wait_state(&pair.local, "committed", |state| {
        matches!(state.intent, Intent::Committed { .. })
    })
    .await;

    pair.wire
        .player_command(PlayerCommand::SetMode {
            shuffle: None,
            loop_mode: Some(LoopMode::Queue),
        })
        .await
        .expect("set mode over the wire");
    let state = pair.local.player_state().await.expect("state");
    assert_eq!(state.queue.loop_mode, LoopMode::Queue);

    let local_err = pair
        .local
        .queue_edit(QueueEdit::Remove { index: 0 })
        .await
        .expect_err("guarded locally");
    let wire_err = pair
        .wire
        .queue_edit(QueueEdit::Remove { index: 0 })
        .await
        .expect_err("guarded over http");
    assert_eq!(local_err.code, ErrorCode::InvalidInput);
    assert_eq!(wire_err.code, local_err.code);
    assert_eq!(wire_err.message, local_err.message);

    let local_page = pair
        .local
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("tracks locally");
    let wire_page = pair
        .wire
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("tracks over the wire");
    assert_eq!(local_page, wire_page);
    assert_eq!(wire_page.total, 2);
}

#[tokio::test]
async fn mute_round_trips_across_transports_and_keeps_the_volume() {
    let pair = spawn_pair().await;
    pair.wire
        .player_command(PlayerCommand::SetVolume { volume: 0.6 })
        .await
        .expect("set volume over the wire");
    pair.wire
        .player_command(PlayerCommand::SetMuted { muted: true })
        .await
        .expect("mute over the wire");
    let local = normalized(pair.local.player_state().await.expect("local state"));
    let wire = normalized(pair.wire.player_state().await.expect("wire state"));
    assert!(wire.muted);
    assert_eq!(wire.volume, 0.6);
    assert_eq!(local, wire);

    pair.local
        .player_command(PlayerCommand::SetMuted { muted: false })
        .await
        .expect("unmute locally");
    let wire = pair.wire.player_state().await.expect("wire state");
    assert!(!wire.muted);
    assert_eq!(wire.volume, 0.6);
}

#[tokio::test]
async fn subscribe_stream_delivers_typed_events() {
    use futures_util::StreamExt;
    let pair = spawn_pair().await;
    let mut events = pair.wire.events();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut saw_queue_changed = false;
    let mut saw_player_state = false;
    while !(saw_queue_changed && saw_player_state) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for Subscribe events"
        );
        pair.wire
            .player_command(PlayerCommand::SetMode {
                shuffle: Some(true),
                loop_mode: None,
            })
            .await
            .expect("set mode");
        while let Ok(Some(event)) =
            tokio::time::timeout(Duration::from_millis(500), events.next()).await
        {
            match event {
                ApiEvent::QueueChanged { .. } => saw_queue_changed = true,
                ApiEvent::PlayerState(state) if state.queue.shuffle => saw_player_state = true,
                _ => {}
            }
            if saw_queue_changed && saw_player_state {
                break;
            }
        }
    }
}

#[tokio::test]
async fn frontend_prefs_are_namespaced_and_agree_across_transports() {
    let pair = spawn_pair().await;
    let mut events = pair.session.subscribe();
    assert!(
        pair.wire
            .frontend_prefs("gpui".into())
            .await
            .unwrap()
            .is_empty()
    );

    pair.wire
        .set_frontend_prefs(
            "gpui".into(),
            vec![
                pref("skin", Some("dark")),
                pref("layout", Some("{\"cols\": [1, 2]}")),
                pref("blank", Some("")),
            ],
        )
        .await
        .expect("wire write");
    assert_eq!(
        next_prefs_event(&mut events).await,
        (
            "gpui".to_string(),
            vec![
                "skin".to_string(),
                "layout".to_string(),
                "blank".to_string()
            ]
        )
    );

    pair.local
        .set_frontend_prefs("dioxus".into(), vec![pref("skin", Some("light"))])
        .await
        .expect("local write");
    assert_eq!(
        next_prefs_event(&mut events).await,
        ("dioxus".to_string(), vec!["skin".to_string()])
    );

    let expected = vec![
        stored("blank", ""),
        stored("layout", "{\"cols\": [1, 2]}"),
        stored("skin", "dark"),
    ];
    assert_eq!(
        pair.local.frontend_prefs("gpui".into()).await.unwrap(),
        expected
    );
    assert_eq!(
        pair.wire.frontend_prefs("gpui".into()).await.unwrap(),
        expected
    );
    assert_eq!(
        pair.tcp.frontend_prefs("gpui".into()).await.unwrap(),
        expected
    );
    assert_eq!(
        pair.wire.frontend_prefs("dioxus".into()).await.unwrap(),
        vec![stored("skin", "light")]
    );

    // A delete and a rewrite of an unchanged value: only the delete changed anything.
    pair.wire
        .set_frontend_prefs(
            "gpui".into(),
            vec![
                pref("blank", None),
                pref("skin", Some("dark")),
                pref("never", None),
            ],
        )
        .await
        .expect("delete over the wire");
    assert_eq!(
        next_prefs_event(&mut events).await,
        ("gpui".to_string(), vec!["blank".to_string()])
    );
    assert_eq!(
        pair.local.frontend_prefs("gpui".into()).await.unwrap(),
        vec![
            stored("layout", "{\"cols\": [1, 2]}"),
            stored("skin", "dark")
        ]
    );

    // A write that changes nothing emits nothing.
    pair.local
        .set_frontend_prefs("gpui".into(), vec![pref("skin", Some("dark"))])
        .await
        .expect("no-op write");
    pair.local
        .set_frontend_prefs("gpui".into(), vec![pref("skin", Some("darker"))])
        .await
        .expect("real write");
    assert_eq!(
        next_prefs_event(&mut events).await,
        ("gpui".to_string(), vec!["skin".to_string()]),
        "the no-op write was silent"
    );
}

#[tokio::test]
async fn frontend_prefs_refuse_bad_input_identically_and_store_nothing() {
    let pair = spawn_pair().await;
    let mut events = pair.session.subscribe();
    let too_long = "k".repeat(api::MAX_PREF_KEY_BYTES + 1);
    let huge = "v".repeat(api::MAX_PREF_VALUE_BYTES + 1);
    let cases: Vec<(String, Vec<api::PrefEntry>)> = vec![
        (String::new(), vec![pref("k", Some("v"))]),
        ("f".repeat(api::MAX_PREF_FRONTEND_BYTES + 1), vec![]),
        ("gpui".into(), vec![pref("", Some("v"))]),
        ("gpui".into(), vec![pref(&too_long, Some("v"))]),
        ("gpui".into(), vec![pref("big", Some(&huge))]),
        ("gpui".into(), vec![pref("k", Some("1")), pref("k", None)]),
        // One bad entry refuses the good one before it.
        (
            "gpui".into(),
            vec![pref("good", Some("v")), pref("", Some("v"))],
        ),
    ];
    for (frontend, entries) in cases {
        let local = pair
            .local
            .set_frontend_prefs(frontend.clone(), entries.clone())
            .await
            .expect_err("local refuses");
        let wire = pair
            .wire
            .set_frontend_prefs(frontend, entries)
            .await
            .expect_err("wire refuses");
        assert_eq!(local.code, ErrorCode::InvalidInput);
        assert_eq!(wire.code, local.code);
    }
    for api in [&pair.local as &dyn KopuzApi, &pair.wire] {
        assert_eq!(
            api.frontend_prefs(String::new()).await.unwrap_err().code,
            ErrorCode::InvalidInput
        );
        assert!(api.frontend_prefs("gpui".into()).await.unwrap().is_empty());
    }

    // Nothing was announced for any refused write.
    pair.local
        .set_frontend_prefs("gpui".into(), vec![pref("after", Some("v"))])
        .await
        .expect("a valid write");
    assert_eq!(
        next_prefs_event(&mut events).await,
        ("gpui".to_string(), vec!["after".to_string()])
    );
}

#[tokio::test]
async fn playback_settings_and_their_capabilities_agree_across_transports() {
    let pair = spawn_pair().await;

    let before = pair.wire.config().await.expect("wire view").settings;
    assert_eq!(before.playback.stream_quality, config::StreamQuality::High);
    assert!(
        !before.playback.autoplay_radio
            && !before.playback.skip_explicit
            && !before.playback.pause_watch_history
    );
    let report = pair
        .wire
        .edit_config(vec![
            config::SettingsEdit::Playback(config::PlaybackEdit::StreamQuality(
                config::StreamQuality::Low,
            )),
            config::SettingsEdit::Playback(config::PlaybackEdit::AutoplayRadio(true)),
            config::SettingsEdit::Playback(config::PlaybackEdit::SkipExplicit(true)),
            config::SettingsEdit::Playback(config::PlaybackEdit::PauseWatchHistory(true)),
        ])
        .await
        .expect("edit over the wire");
    assert!(
        report
            .outcomes
            .iter()
            .all(|outcome| *outcome == api::EditOutcome::Applied)
    );
    let written = report.view;
    assert_eq!(
        written.settings.playback.stream_quality,
        config::StreamQuality::Low
    );
    assert!(written.settings.playback.autoplay_radio && written.settings.playback.skip_explicit);
    assert!(written.settings.playback.pause_watch_history);
    let local = pair.local.config().await.expect("local view after set");
    assert_eq!(local.settings, written.settings);

    let active = |rows: Vec<api::SourceInfo>| {
        rows.into_iter()
            .find(|source| source.active)
            .expect("an active source")
            .capabilities
    };
    let local = active(pair.local.sources().await.expect("local sources"));
    let wire = active(pair.wire.sources().await.expect("wire sources"));
    assert_eq!(local, wire);
    assert!(!wire.stream_quality && !wire.explicit_flags && !wire.watch_history);
    assert!(
        !wire.track_radio,
        "a folder library has no radio to autoplay"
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

/// The TCP transport is the same API with no credentials: a client that
/// presents nothing is served, and reads agree with the socket.
#[tokio::test]
async fn the_tcp_transport_serves_a_client_without_a_token() {
    let pair = spawn_pair().await;

    let over_socket = pair.wire.player_state().await.expect("socket");
    let over_tcp = pair.tcp.player_state().await.expect("tcp without a token");
    assert_eq!(over_socket, over_tcp);
}

/// The other half of the UNAVAILABLE split: tonic raises that code itself
/// when it cannot reach the socket, and the daemon sends it for a media
/// server that did not answer. A frontend has to tell those apart to know
/// whether to show "kopuzd is not running" or "your server is down".
#[tokio::test]
async fn a_missing_daemon_is_not_reported_as_a_dead_media_server() {
    let dir = tempfile::tempdir().expect("tempdir");
    let never_bound = dir.path().join("kopuzd.sock");
    let api = client::GrpcApi::new(&never_bound).expect("client builds");

    let error = api.player_state().await.expect_err("nothing is listening");
    assert_eq!(
        error.code,
        ErrorCode::DaemonGone,
        "a socket with no daemon behind it is DaemonGone, not SourceUnreachable"
    );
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

/// A local library has no account to picture.
#[tokio::test]
async fn an_account_picture_is_absent_identically_without_an_account() {
    let pair = spawn_pair().await;

    let local = pair.local.sources().await.expect("local sources");
    let wire = pair.wire.sources().await.expect("wire sources");
    assert!(local.iter().all(|source| source.avatar.is_none()));
    assert_eq!(
        local.iter().map(|s| &s.avatar).collect::<Vec<_>>(),
        wire.iter().map(|s| &s.avatar).collect::<Vec<_>>()
    );

    let active = local.iter().find(|s| s.active).expect("an active source");
    let request = api::ArtworkRequest {
        target: api::ArtworkTarget::Account(active.id.clone()),
        hq: false,
    };
    let local = pair.local.artwork(request.clone()).await.err();
    let wire = pair.wire.artwork(request).await.err();
    assert_eq!(local.as_ref().map(|e| e.code), Some(ErrorCode::NotFound));
    assert_eq!(local.map(|e| e.code), wire.map(|e| e.code));
}

/// A source across the internet going quiet while the checks fail too is the internet down, on both transports, and a switch back to it is refused.
#[tokio::test]
async fn the_internet_going_down_reaches_both_transports_and_refuses_a_switch() {
    use futures_util::StreamExt;
    let pair = spawn_pair().await;
    for api in [&pair.local as &dyn KopuzApi, &pair.wire] {
        assert_eq!(
            api.network_status().await,
            Ok(api::NetworkStatus::default())
        );
    }
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        format!("http://{}/", listener.local_addr().expect("address"))
    };
    let report = pair
        .wire
        .edit_config(vec![config::SettingsEdit::System(
            config::SystemEdit::ConnectivityCheckUrls(vec![closed]),
        )])
        .await
        .expect("edit");
    assert_eq!(report.outcomes, [api::EditOutcome::Applied]);
    let far = pair
        .wire
        .upsert_source(api::SourceDraft {
            name: "Far away".into(),
            service: "jellyfin".into(),
            values: vec![api::FieldValue::new("url", "https://jellyfin.invalid")],
            ..Default::default()
        })
        .await
        .expect("add");
    pair.wire
        .provision_credentials(api::CredentialProvision {
            server_id: far.id.clone(),
            secret: "token".into(),
            user_id: Some("ada".into()),
            browser: None,
        })
        .await
        .expect("sign in");
    let mut events = pair.wire.events();

    assert_eq!(
        pair.wire.validate_source(far.id.clone()).await,
        Ok(api::SourceState::Offline)
    );

    let down = tokio::time::timeout(Duration::from_secs(20), async {
        while let Some(event) = events.next().await {
            if let ApiEvent::NetworkStatus(status) = event {
                return status;
            }
        }
        panic!("the event stream ended");
    })
    .await
    .expect("the check ran");
    assert!(down.internet_down);
    assert_eq!(
        down.left_source, None,
        "the active folder library needs no move"
    );
    assert_eq!(pair.local.network_status().await, Ok(down));
    let refused = pair
        .wire
        .switch_source(far.id)
        .await
        .expect_err("the internet is down");
    assert_eq!(refused.reason, Some(api::ErrorReason::NetworkDown));
}

/// An unsaved draft is probed alike on both transports: folders counted, a server asked once, a streaming service left alone.
#[tokio::test]
async fn a_draft_probe_agrees_across_transports() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let pair = spawn_pair().await;
    let music = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(music.path().join("album")).expect("mkdir");
    std::fs::write(music.path().join("album/one.flac"), b"").expect("write");
    std::fs::write(music.path().join("two.mp3"), b"").expect("write");
    let missing = music.path().join("missing").to_string_lossy().into_owned();
    let folders = api::SourceDraft {
        name: "Mine".into(),
        service: "folders".into(),
        values: vec![api::FieldValue::new(
            "directories",
            api::encode_directories(&[
                music.path().to_string_lossy().into_owned(),
                missing.clone(),
            ]),
        )],
        ..Default::default()
    };
    let expected = api::DraftProbe::Folders(vec![
        api::FolderProbe {
            path: music.path().to_string_lossy().into_owned(),
            exists: true,
            readable: true,
            audio_files: 2,
            at_least: false,
        },
        api::FolderProbe {
            path: missing,
            ..Default::default()
        },
    ]);
    assert_eq!(
        pair.local.probe_source_draft(folders.clone()).await,
        Ok(expected.clone())
    );
    assert_eq!(pair.wire.probe_source_draft(folders).await, Ok(expected));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buffer = [0u8; 1024];
            let _ = socket.read(&mut buffer).await;
            let _ = socket
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
        }
    });
    let server = api::SourceDraft {
        name: "Jelly".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", &address)],
        ..Default::default()
    };
    let answered = api::DraftProbe::Server(api::ServerProbe::Status(404));
    assert_eq!(
        pair.local.probe_source_draft(server.clone()).await,
        Ok(answered.clone())
    );
    assert_eq!(pair.wire.probe_source_draft(server).await, Ok(answered));

    let streaming = api::SourceDraft {
        name: "YT".into(),
        service: "ytmusic".into(),
        ..Default::default()
    };
    assert_eq!(
        pair.wire.probe_source_draft(streaming).await,
        Ok(api::DraftProbe::NotProbeable)
    );
    let bad = api::SourceDraft {
        name: "Jelly".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", "jelly.local")],
        ..Default::default()
    };
    let refused = pair
        .wire
        .probe_source_draft(bad)
        .await
        .expect_err("not an address");
    assert_eq!(refused.reason, Some(api::ErrorReason::InvalidServerUrl));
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

/// The services a daemon offers, and the forms that add them, are its answer
/// rather than a list a client keeps in step by hand.
#[tokio::test]
async fn services_and_their_forms_agree_across_transports() {
    let pair = spawn_pair().await;

    let local = pair.local.services().await.expect("local services");
    let wire = pair.wire.services().await.expect("wire services");
    assert_eq!(local, wire);
    assert!(
        local.iter().any(|service| service.id == "jellyfin"),
        "the services are named by their stable ids: {local:?}"
    );
    let youtube = local
        .iter()
        .find(|service| service.id == "ytmusic")
        .expect("youtube music is offered");
    assert!(
        youtube
            .fields
            .iter()
            .any(|field| matches!(field.kind, api::FieldKind::Radio { .. })),
        "its form asks how to sign in: {:?}",
        youtube.fields
    );
    assert!(
        youtube.fields.iter().any(|field| field.show_when.is_some()),
        "and hides the browser picker unless it is signing in"
    );
}

/// Checking a draft is what tells a client whether it may be saved, so both
/// transports must give the same verdict.
#[tokio::test]
async fn a_draft_is_checked_identically_across_transports() {
    let pair = spawn_pair().await;

    let missing = api::SourceDraft {
        name: String::new(),
        service: "spotify".into(),
        ..Default::default()
    };
    let local = pair
        .local
        .check_source_draft(missing.clone())
        .await
        .expect("local check");
    let wire = pair
        .wire
        .check_source_draft(missing)
        .await
        .expect("wire check");
    assert_eq!(local, wire);
    assert_eq!(local.sign_in, api::SignInKind::Browser);
    assert!(
        local
            .problems
            .iter()
            .any(|problem| problem.field.as_deref() == Some("client_id")),
        "a Spotify server needs its client id: {local:?}"
    );

    let good = api::SourceDraft {
        name: "Home".into(),
        service: "jellyfin".into(),
        values: vec![api::FieldValue::new("url", "https://jelly.example")],
        ..Default::default()
    };
    let check = pair.wire.check_source_draft(good).await.expect("check");
    assert!(
        check.problems.is_empty(),
        "nothing wrong with it: {check:?}"
    );
    assert_eq!(check.sign_in, api::SignInKind::Password);

    let unknown = api::SourceDraft {
        name: "Home".into(),
        service: "not-a-service".into(),
        ..Default::default()
    };
    assert_eq!(
        pair.local
            .check_source_draft(unknown.clone())
            .await
            .err()
            .map(|error| error.code),
        pair.wire
            .check_source_draft(unknown)
            .await
            .err()
            .map(|error| error.code),
    );
}

/// The downloader is a subprocess the daemon owns. Whether it is installed is
/// a daemon fact, so both transports report its absence the same way rather
/// than one of them guessing.
#[tokio::test]
async fn the_downloader_reports_its_preconditions_identically() {
    let pair = spawn_pair().await;

    let formats = pair.local.download_formats().await.expect("formats");
    assert_eq!(
        formats,
        pair.wire.download_formats().await.expect("wire formats"),
    );
    let first = formats.first().expect("at least one format").value.clone();

    assert_eq!(
        pair.local
            .download_url(String::new(), first.clone())
            .await
            .err()
            .map(|error| error.code),
        Some(ErrorCode::InvalidInput),
        "a request with no URL is rejected before anything is spawned"
    );
    assert_eq!(
        pair.local
            .download_url(String::new(), first.clone())
            .await
            .err()
            .map(|e| e.code),
        pair.wire
            .download_url(String::new(), first.clone())
            .await
            .err()
            .map(|e| e.code),
    );
    assert_eq!(
        pair.local
            .download_url("https://example.com/watch".into(), "not-a-format".into())
            .await
            .err()
            .map(|error| error.code),
        Some(ErrorCode::InvalidInput),
        "a format the daemon does not offer is refused"
    );

    let local = pair
        .local
        .download_url("https://example.com/watch".into(), first.clone())
        .await;
    let wire = pair
        .wire
        .download_url("https://example.com/watch".into(), first)
        .await;
    assert_eq!(
        local.is_ok(),
        wire.is_ok(),
        "local {local:?} vs wire {wire:?}"
    );
}

/// The downloader's options are published rather than known by a client, so
/// both transports must describe them the same way and a write must stick.
#[tokio::test]
async fn downloader_settings_round_trip_across_transports() {
    let pair = spawn_pair().await;

    let local = pair.local.downloader_settings().await.expect("settings");
    assert_eq!(
        local,
        pair.wire
            .downloader_settings()
            .await
            .expect("wire settings"),
    );
    assert!(
        api::spec_value(&local, "output_dir").is_some(),
        "the download location is one of them: {local:?}"
    );

    let updated = pair
        .wire
        .set_downloader_settings(vec![api::FieldValue::new("embed_thumbnail", "false")])
        .await
        .expect("set settings");
    assert_eq!(api::spec_value(&updated, "embed_thumbnail"), Some("false"));
    assert_eq!(
        api::spec_value(&updated, "embed_metadata"),
        api::spec_value(&local, "embed_metadata"),
        "a key nobody answered is left alone",
    );
    assert_eq!(
        pair.local.downloader_settings().await.expect("settings"),
        updated,
        "and the write is what both sides now read",
    );

    assert_eq!(
        pair.local.downloader_history().await.expect("history"),
        pair.wire.downloader_history().await.expect("wire history"),
    );
    pair.wire
        .clear_downloader_history()
        .await
        .expect("clear history");
}

/// What is configured per account is published the same way a service is, and
/// answering a field never echoes the secret back.
#[tokio::test]
async fn integrations_agree_across_transports_and_carry_no_secret() {
    let pair = spawn_pair().await;

    let local = pair.local.integrations().await.expect("local integrations");
    assert_eq!(local, pair.wire.integrations().await.expect("wire"));
    assert!(local.iter().all(|integration| integration.id != "lastfm"));
    assert!(local.iter().any(|integration| integration.id == "librefm"));
    let listenbrainz = local
        .iter()
        .find(|integration| integration.id == "listenbrainz")
        .expect("ListenBrainz is offered");
    assert!(
        !listenbrainz.configured,
        "nothing is connected in a fresh library"
    );
    assert!(
        listenbrainz
            .fields
            .iter()
            .all(|field| matches!(field.kind, api::FieldKind::Secret) && field.value.is_none()),
        "its fields are secrets, and a secret is never sent out: {:?}",
        listenbrainz.fields
    );

    let updated = pair
        .wire
        .set_integration_settings(
            "listenbrainz".to_string(),
            vec![api::FieldValue::new("token", "a-key-nobody-should-see")],
        )
        .await
        .expect("set settings");
    let rendered = format!("{updated:?}");
    assert!(
        !rendered.contains("a-key-nobody-should-see"),
        "no response may carry the secret: {rendered}"
    );
    let settings = format!("{:?}", pair.wire.config().await.expect("wire view"));
    assert!(
        !settings.contains("a-key-nobody-should-see"),
        "nor may the settings a client reads: {settings}"
    );

    let removed = pair
        .local
        .set_integration_settings("lastfm".to_string(), Vec::new())
        .await
        .err()
        .map(|error| error.code);
    assert_eq!(removed, Some(api::ErrorCode::NotFound));
    assert_eq!(
        removed,
        pair.wire
            .set_integration_settings("lastfm".to_string(), Vec::new())
            .await
            .err()
            .map(|error| error.code),
        "an integration this daemon does not have is refused the same way",
    );
}

/// A built-in integration has no panel, so the list is empty and acting on
/// an integration this daemon does not run is refused the same way.
#[tokio::test]
async fn integration_panels_agree_across_transports() {
    let pair = spawn_pair().await;
    let local = pair.local.integration_panels().await.expect("local");
    assert!(local.is_empty());
    assert_eq!(local, pair.wire.integration_panels().await.expect("wire"));

    let act = |value: f32| {
        (
            "plugin:none".to_string(),
            String::new(),
            "on".to_string(),
            value,
        )
    };
    let (id, section, control, value) = act(1.0);
    let local = pair
        .local
        .act_on_integration(
            id.clone(),
            section.clone(),
            control.clone(),
            value,
            String::new(),
        )
        .await
        .err()
        .map(|error| error.code);
    assert_eq!(local, Some(api::ErrorCode::NotFound));
    let wire = pair
        .wire
        .act_on_integration(id, section, control, value, String::new())
        .await
        .err()
        .map(|error| error.code);
    assert_eq!(local, wire);
}

/// The profile list is read from the daemon's machine, and connecting takes
/// only an id from it, never a path the daemon did not list.
#[tokio::test]
async fn browser_connect_agrees_across_transports() {
    let pair = spawn_pair().await;

    assert_eq!(
        pair.local.browser_profiles().await.expect("local profiles"),
        pair.wire.browser_profiles().await.expect("wire profiles"),
    );
    let listenbrainz = pair
        .wire
        .integrations()
        .await
        .expect("integrations")
        .into_iter()
        .find(|integration| integration.id == "listenbrainz")
        .expect("listenbrainz is offered");
    assert_eq!(listenbrainz.connect, api::ConnectKind::BrowserProfile);

    for (id, code) in [
        ("listenbrainz", api::ErrorCode::NotFound),
        ("librefm", api::ErrorCode::Unsupported),
        ("lastfm", api::ErrorCode::NotFound),
    ] {
        let local = pair
            .local
            .connect_integration_from_browser(id.to_string(), "/not/a/profile".to_string())
            .await
            .err()
            .map(|error| error.code);
        assert_eq!(local, Some(code), "{id}");
        assert_eq!(
            local,
            pair.wire
                .connect_integration_from_browser(id.to_string(), "/not/a/profile".to_string())
                .await
                .err()
                .map(|error| error.code),
            "{id} is refused the same way on the wire",
        );
    }
}

/// The download overlay reads per-item state, so a client on the socket has to
/// see the same list the in-process one does -- including the failures, which
/// is what a batch against unreachable files produces.
#[tokio::test]
async fn download_statuses_agree_across_transports() {
    let pair = spawn_pair().await;

    assert_eq!(
        pair.local
            .download_statuses()
            .await
            .expect("local statuses"),
        pair.wire.download_statuses().await.expect("wire statuses"),
        "an idle daemon reports the same empty list on both transports"
    );

    let keys = vec![
        "/lib/seed-0.flac".to_string(),
        "/lib/seed-1.flac".to_string(),
    ];
    let job = pair.wire.download(keys).await.expect("the batch starts");

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let running =
                pair.jobs.list().into_iter().any(|status| {
                    status.id == job.job_id && status.state == api::JobState::Running
                });
            if !running {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the batch finished");

    let local = pair
        .local
        .download_statuses()
        .await
        .expect("local statuses");
    let wire = pair.wire.download_statuses().await.expect("wire statuses");
    assert_eq!(local, wire, "local {local:?} vs wire {wire:?}");

    assert_eq!(
        pair.local.downloads().await.expect("local downloads"),
        pair.wire.downloads().await.expect("wire downloads"),
        "nothing landed offline, and both say so"
    );
}

#[tokio::test]
async fn both_transports_shake_hands_on_this_revision() {
    let pair = spawn_pair().await;

    for handshake in [pair.local.handshake().await, pair.wire.handshake().await] {
        match handshake.expect("status") {
            api::Handshake::Ready(status) => assert_eq!(status.proto_revision, api::WIRE_REVISION),
            mismatched => panic!("{mismatched:?}"),
        }
    }
}

#[tokio::test]
async fn version_switches_and_their_errors_map_identically() {
    let pair = spawn_pair().await;
    pair.wire
        .set_queue(replace(&["ytm-song:a", "/b.wav"]))
        .await
        .expect("set queue");
    wait_state(&pair.local, "committed", |state| {
        matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    let local = pair.local.player_state().await.expect("local state");
    let wire = pair.wire.player_state().await.expect("wire state");
    let song = local.track.clone().expect("the song plays");
    assert_eq!(song.version(), Some(api::TrackVersion::Song));
    assert_eq!(wire.track, local.track, "the pairing crosses the wire");

    pair.wire
        .player_command(PlayerCommand::SetVersion {
            version: api::TrackVersion::Video,
        })
        .await
        .expect("switch over the wire");
    let state = wait_state(&pair.local, "the video committed", |state| {
        state
            .track
            .as_ref()
            .is_some_and(|t| t.key == "ytm-song:a-video")
            && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    let video = state.track.expect("the video plays");
    assert_eq!(video.version(), Some(api::TrackVersion::Video));
    assert_eq!(
        video.counterpart.as_ref().map(|other| other.key.as_str()),
        Some("ytm-song:a")
    );
    assert_eq!(state.queue.length, 2);
    let queue = pair
        .wire
        .queue_snapshot()
        .await
        .expect("queue over the wire");
    assert_eq!(queue.items[0].key, "ytm-song:a-video");
    assert_eq!(queue.items[1].key, "/b.wav");

    // This pair serves no pictures, and says so the same way on both sides.
    let request = api::VideoRequest {
        key: "ytm-song:a-video".into(),
        start: 0,
        length: Some(1024),
    };
    let local_err = pair
        .local
        .video(request.clone())
        .await
        .expect_err("no video locally");
    let wire_err = pair
        .wire
        .video(request)
        .await
        .expect_err("no video over the wire");
    assert_eq!(local_err.code, ErrorCode::Unsupported);
    assert_eq!(
        (wire_err.code, wire_err.message),
        (local_err.code, local_err.message)
    );

    pair.wire
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");
    wait_state(&pair.local, "the plain track", |state| {
        state.track.as_ref().is_some_and(|t| t.key == "/b.wav")
            && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    let switch = PlayerCommand::SetVersion {
        version: api::TrackVersion::Video,
    };
    let local_err = pair
        .local
        .player_command(switch)
        .await
        .expect_err("no pair locally");
    let wire_err = pair
        .wire
        .player_command(switch)
        .await
        .expect_err("no pair over the wire");
    assert_eq!(local_err.code, ErrorCode::InvalidInput);
    assert_eq!(
        (wire_err.code, wire_err.message),
        (local_err.code, local_err.message)
    );
}

/// Mute is the daemon's: either transport sets it, both read it, and the level to return to is untouched.
#[tokio::test]
async fn mute_is_the_same_on_both_transports() {
    use futures_util::StreamExt;
    let pair = spawn_pair().await;
    let level = pair.local.player_state().await.expect("state").volume;
    assert!(!pair.wire.player_state().await.expect("state").muted);

    pair.wire
        .player_command(PlayerCommand::SetMuted { muted: true })
        .await
        .expect("mute over the wire");
    for state in [
        pair.local.player_state().await.expect("local"),
        pair.wire.player_state().await.expect("wire"),
    ] {
        assert!(state.muted);
        assert_eq!(state.volume, level);
    }
    assert_eq!(
        normalized(pair.local.player_state().await.expect("local")),
        normalized(pair.wire.player_state().await.expect("wire"))
    );

    // Setting a level unmutes, whichever transport asks.
    pair.local
        .player_command(PlayerCommand::SetVolume { volume: 0.25 })
        .await
        .expect("set volume");
    let state = pair.wire.player_state().await.expect("wire");
    assert!((state.muted, state.volume) == (false, 0.25));

    pair.local
        .set_queue(SetQueueRequest {
            mode: QueueMode::Replace,
            context: QueueContext::Album { id: "a".into() },
            start_index: None,
            shuffle: None,
        })
        .await
        .expect("set queue");
    let mut events = pair.wire.events();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut heard = false;
    while !heard {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for a player_state event with the mute and origin"
        );
        pair.wire
            .player_command(PlayerCommand::SetMuted { muted: true })
            .await
            .expect("mute");
        while let Ok(Some(event)) =
            tokio::time::timeout(Duration::from_millis(500), events.next()).await
        {
            if let ApiEvent::PlayerState(state) = event
                && state.muted
                && state.volume == 0.25
                && state.queue.context.is_some()
            {
                heard = true;
                break;
            }
        }
    }
}

/// Offline mode is the same daemon state on both transports: entered and left by either, heard by both.
#[tokio::test]
async fn offline_mode_is_set_and_heard_on_both_transports() {
    use futures_util::StreamExt;
    let pair = spawn_pair().await;
    let mut events = pair.local.events();

    let on = pair.wire.set_offline(true).await.expect("enter");
    assert_eq!(on.offline_mode, api::OfflineMode::Requested);
    for api in [&pair.local as &dyn KopuzApi, &pair.wire] {
        assert_eq!(api.network_status().await, Ok(on.clone()));
    }
    let heard = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(event) = events.next().await {
            if let ApiEvent::NetworkStatus(status) = event {
                return status;
            }
        }
        panic!("the event stream ended");
    })
    .await
    .expect("published");
    assert_eq!(heard, on);

    let off = pair.local.set_offline(false).await.expect("leave");
    assert_eq!(off, api::NetworkStatus::default());
    assert_eq!(pair.wire.network_status().await, Ok(off));
}

/// The offline cache's status and its clearing answer alike on both transports, and neither touches a download.
#[tokio::test]
async fn the_offline_cache_answers_alike_on_both_transports() {
    let pair = spawn_pair().await;
    let local = pair.local.offline_cache_status().await.expect("local");
    assert_eq!(pair.wire.offline_cache_status().await, Ok(local));
    assert_eq!(local.used_bytes, 0);
    assert_eq!(local.max_bytes, config::DEFAULT_OFFLINE_CACHE_MAX_BYTES);

    pair.wire.clear_offline_cache().await.expect("wire clear");
    pair.local.clear_offline_cache().await.expect("local clear");
    assert_eq!(pair.wire.offline_cache_status().await, Ok(local));
}

/// The `offline` filter rides the wire and keeps to rows with a copy, a downloaded one included.
#[tokio::test]
async fn the_offline_filter_agrees_on_both_transports() {
    let pair = spawn_pair().await;
    let copy = pair._dir.path().join("seed-0.flac");
    std::fs::write(&copy, b"audio").expect("a copy");
    pair.database
        .set_offline_track("/lib/seed-0.flac", Some(&copy.to_string_lossy()))
        .await
        .expect("registered");
    let everything = Page {
        offset: 0,
        limit: 100,
    };
    for offline in [Some(true), Some(false)] {
        let filter = TrackFilter {
            offline,
            ..Default::default()
        };
        let local = pair
            .local
            .tracks(filter.clone(), everything)
            .await
            .expect("local");
        let wire = pair.wire.tracks(filter, everything).await.expect("wire");
        assert_eq!(local, wire, "{offline:?}");
        let keys: Vec<&str> = wire.items.iter().map(|row| row.key.as_str()).collect();
        match offline {
            Some(true) => assert_eq!(keys, ["/lib/seed-0.flac"]),
            _ => assert_eq!(keys, ["/lib/seed-1.flac"]),
        }
    }
    let albums = api::AlbumQuery {
        offline: Some(true),
        ..Default::default()
    };
    assert_eq!(
        pair.local.albums(albums.clone(), everything).await,
        pair.wire.albums(albums, everything).await
    );
    let artists = api::ArtistQuery {
        offline: Some(true),
        ..Default::default()
    };
    assert_eq!(
        pair.local.artists(artists.clone(), everything).await,
        pair.wire.artists(artists, everything).await
    );
}
