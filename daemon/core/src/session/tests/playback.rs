use super::*;

#[test]
fn smb_now_playing_artwork_resolves_cached_files_and_missing_covers() {
    let mut track = test_track(&"smb:Album/song.flac".to_string());
    track.cover = Some("/cache/album cover.jpg".into());
    assert_eq!(
        load::now_playing_artwork(None, &track).as_deref(),
        Some("/cache/album cover.jpg")
    );
    track.cover = Some(reader::CoverRef::NO_COVER.into());
    assert_eq!(load::now_playing_artwork(None, &track), None);
    track.cover = Some("https://example.com/cover.jpg".into());
    assert_eq!(
        load::now_playing_artwork(None, &track).as_deref(),
        Some("https://example.com/cover.jpg")
    );
}

#[tokio::test]
async fn replay_gain_settings_reach_playing_audio_through_config_api() {
    let mut harness = harness(|_| {});
    let dir = tempfile::tempdir().unwrap();
    let database = db::init(&dir.path().join("test.db")).await.unwrap();
    let config = harness.api.session.settings_rx.borrow().clone();
    let service = Arc::new(crate::config_service::ConfigService::new(
        database,
        dir.path().join("settings.toml"),
        config,
    ));
    service.attach_session(harness.api.session.clone());
    harness.api = harness.api.with_config(service);
    harness.api.set_queue(replace(&["untagged"])).await.unwrap();
    wait_committed(&harness.api).await;
    wait_replay_gain(&harness, 0.0).await;

    for (mode, preamp, expected) in [
        (config::ReplayGainMode::Track, -12.0, -12.0),
        (config::ReplayGainMode::Album, -6.0, -6.0),
        (config::ReplayGainMode::Off, -12.0, 0.0),
        (config::ReplayGainMode::Auto, -12.0, -12.0),
    ] {
        let mut next = harness
            .api
            .config()
            .await
            .unwrap()
            .settings
            .playback
            .replay_gain;
        next.mode = mode;
        next.preamp_db = preamp;
        let report = harness
            .api
            .edit_config(vec![config::SettingsEdit::Playback(
                config::PlaybackEdit::ReplayGain(next),
            )])
            .await
            .unwrap();
        assert_eq!(report.outcomes, vec![api::EditOutcome::Applied]);
        wait_replay_gain(&harness, expected).await;
    }
}

#[tokio::test]
async fn replay_gain_auto_refreshes_while_the_decoder_is_probing() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let provider_gate = gate.clone();
    let harness = replay_gain_harness(Arc::new(move |_| {
        Some(gated_factory(6, provider_gate.clone()))
    }));
    harness.api.set_queue(replace(&["a", "b"])).await.unwrap();
    harness
        .api
        .player_command(PlayerCommand::SetMode {
            shuffle: Some(true),
            loop_mode: None,
        })
        .await
        .unwrap();
    *gate.0.lock().unwrap() = false;
    gate.1.notify_all();
    wait_committed(&harness.api).await;
    wait_replay_gain(&harness, -6.0).await;
}

#[tokio::test]
async fn next_and_previous_load_the_selected_track() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["track-0", "track-1", "track-2"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");
    let state = wait_state(&harness.api, "second track", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("track-1")
    );

    harness
        .api
        .player_command(PlayerCommand::Previous)
        .await
        .expect("previous");
    let state = wait_state(&harness.api, "first track", |state| {
        state.queue.index == Some(0) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("track-0")
    );
}

#[tokio::test]
async fn set_mode_and_events_flow_through() {
    let harness = harness(|_| {});
    let mut events = harness.api.events();

    assert!(matches!(events.next().await, Some(ApiEvent::Resync)));

    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    assert!(matches!(
        events.next().await,
        Some(ApiEvent::QueueChanged { length: 2, .. })
    ));

    harness
        .api
        .player_command(PlayerCommand::SetMode {
            shuffle: Some(true),
            loop_mode: Some(LoopMode::Queue),
        })
        .await
        .expect("set mode");
    let state = harness.api.player_state().await.expect("state");
    assert!(state.queue.shuffle);
    assert_eq!(state.queue.loop_mode, LoopMode::Queue);
}

#[tokio::test]
async fn transport_commands_drive_the_engine_and_position_anchors() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["track-0"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    harness
        .api
        .player_command(PlayerCommand::Pause)
        .await
        .expect("pause");
    let paused = wait_state(&harness.api, "paused engine", |state| {
        state.phase == ApiPhase::Paused
    })
    .await;
    assert_eq!(paused.position.map(|anchor| anchor.playing), Some(false));

    harness
        .api
        .player_command(PlayerCommand::Play)
        .await
        .expect("play");
    let playing = wait_state(&harness.api, "resumed engine", |state| {
        state.phase == ApiPhase::Playing
    })
    .await;
    assert_eq!(playing.position.map(|anchor| anchor.playing), Some(true));

    harness
        .api
        .player_command(PlayerCommand::Toggle)
        .await
        .expect("toggle");
    wait_state(&harness.api, "toggle paused", |state| {
        state.phase == ApiPhase::Paused
    })
    .await;

    harness
        .api
        .player_command(PlayerCommand::Stop)
        .await
        .expect("stop");
    let stopped = harness.api.player_state().await.expect("state");
    assert_eq!(stopped.intent, Intent::Stopped);
    assert_eq!(stopped.phase, ApiPhase::Idle);
    assert_eq!(stopped.position.map(|anchor| anchor.ms), Some(0));
}

#[tokio::test]
async fn engine_position_ticks_do_not_become_one_hz_api_events() {
    let harness = harness(|_| {});
    let mut events = harness.api.session.subscribe();
    harness
        .api
        .set_queue(replace(&["track-0"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    for _ in 0..25 {
        harness.sink.pull(8192);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(150)).await;

    let mut anchors = Vec::new();
    loop {
        match events.try_recv() {
            Ok(ApiEvent::PlayerPosition { playing, .. }) => anchors.push(playing),
            Ok(_) | Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
            Err(broadcast::error::TryRecvError::Empty | broadcast::error::TryRecvError::Closed) => {
                break;
            }
        }
    }
    // A slow runner can starve the decoder under these pulls; the stall and
    // its resume each re-anchor, which is not a position tick.
    let mut ticks = Vec::new();
    let mut flags = anchors.iter().copied();
    while let Some(playing) = flags.next() {
        if playing {
            ticks.push(playing);
        } else {
            // The last pull may stall with nothing after it to resume on.
            assert!(
                matches!(flags.next(), Some(true) | None),
                "a stall anchor is followed by its resume: {anchors:?}"
            );
        }
    }
    assert_eq!(
        ticks,
        [true],
        "only the initial play anchor is emitted: {anchors:?}"
    );
}

#[tokio::test]
async fn pause_mid_load_cannot_restart_a_cancelled_session() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let provider_gate = gate.clone();
    let provider: FactoryOverride = Arc::new(move |track| {
        Some(if track.title == "slow" {
            gated_factory(6, provider_gate.clone())
        } else {
            wav_factory(6)
        })
    });
    let harness = harness_with_provider(|_| {}, provider);
    harness
        .api
        .set_queue(replace(&["slow"]))
        .await
        .expect("set queue");
    wait_state(&harness.api, "loading intent", |state| {
        matches!(state.intent, Intent::Loading { .. })
    })
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    harness
        .api
        .player_command(PlayerCommand::Pause)
        .await
        .expect("pause");
    {
        *gate.0.lock().expect("gate lock") = false;
        gate.1.notify_all();
    }
    tokio::time::sleep(Duration::from_millis(250)).await;
    let state = harness.api.player_state().await.expect("state");
    assert_eq!(state.intent, Intent::Stopped);
    assert_ne!(state.phase, ApiPhase::Playing);
}

#[tokio::test]
async fn resume_re_adopts_the_live_engine_token_after_mid_load_pause() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let provider_gate = gate.clone();
    let provider: FactoryOverride = Arc::new(move |track| {
        Some(if track.title == "long-slow" {
            gated_factory(6, provider_gate.clone())
        } else {
            wav_factory(6)
        })
    });
    let harness = harness_with_provider(|_| {}, provider);
    harness
        .api
        .set_queue(replace(&["long-fast", "long-slow"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");
    wait_state(&harness.api, "second load resolving", |state| {
        matches!(state.intent, Intent::Loading { token: 2, .. })
    })
    .await;

    harness
        .api
        .player_command(PlayerCommand::Pause)
        .await
        .expect("pause");
    harness
        .api
        .player_command(PlayerCommand::Play)
        .await
        .expect("resume");
    let state = wait_state(&harness.api, "live token re-adopted", |state| {
        state.phase == ApiPhase::Playing && matches!(state.intent, Intent::Committed { token: 1 })
    })
    .await;
    assert_eq!(state.queue.index, Some(1));

    {
        *gate.0.lock().expect("gate lock") = false;
        gate.1.notify_all();
    }
}

#[tokio::test]
async fn newer_load_wins_when_a_cancelled_decode_finishes_late() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let provider_gate = gate.clone();
    let provider: FactoryOverride = Arc::new(move |track| {
        Some(if track.title == "slow" {
            gated_factory(6, provider_gate.clone())
        } else {
            wav_factory(6)
        })
    });
    let harness = harness_with_provider(|_| {}, provider);
    harness
        .api
        .set_queue(replace(&["slow", "fast"]))
        .await
        .expect("set queue");
    tokio::time::sleep(Duration::from_millis(50)).await;
    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");
    let state = wait_state(&harness.api, "newer load committed", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { token: 2 })
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("fast")
    );

    {
        *gate.0.lock().expect("gate lock") = false;
        gate.1.notify_all();
    }
    tokio::time::sleep(Duration::from_millis(250)).await;
    let state = harness.api.player_state().await.expect("state");
    assert!(matches!(state.intent, Intent::Committed { token: 2 }));
    assert_eq!(state.queue.index, Some(1));
}

/// A rebuffering stream stops the audio, so a client counting on would run ahead of it.
#[tokio::test]
async fn a_stream_that_runs_dry_holds_the_anchor_until_audio_flows_again() {
    let (harness, arrived) = trickle_harness();
    harness
        .api
        .set_queue(replace(&["track-0"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    let held = drive_until(&harness, "the stream runs dry", |state| {
        state
            .position
            .is_some_and(|anchor| !anchor.playing && anchor.ms >= 500)
    })
    .await;
    assert_eq!(held.phase, ApiPhase::Playing, "a stall is not a pause");
    let stopped_at = held.position.expect("anchor").ms;
    assert!(stopped_at <= 1_000, "{stopped_at}");

    arrive_all(&arrived);
    let running = drive_until(&harness, "the audio flows again", |state| {
        state.position.is_some_and(|anchor| anchor.playing)
    })
    .await;
    assert!(running.position.expect("anchor").ms >= stopped_at);
}

#[test]
fn an_unknown_duration_goes_out_as_none() {
    let track = Track {
        duration: 0,
        ..test_track(&"a-0".to_string())
    };
    let now = track_info(&track, &crate::offline::OfflineIndex::default());
    assert_eq!(now.duration_ms, None);
    assert_eq!(now.duration_secs(), None);
}

/// A server track's key and uid are different strings, and a consumer that
/// matches the wrong one silently works on local tracks (where they are
/// equal) while missing every server track.
#[test]
fn the_playing_row_carries_both_the_library_ref_and_the_source_qualified_id() {
    let server = Track {
        id: reader::models::TrackId::Server {
            service: config::MusicService::YtMusic,
            item_id: "abc123".to_string(),
        },
        ..test_track(&"abc123".to_string())
    };
    let now = track_info(&server, &crate::offline::OfflineIndex::default());
    assert_eq!(now.key, "abc123", "key is the bare library ref");
    assert_eq!(now.uid, "ytmusic:abc123", "uid is source-qualified");
    assert_ne!(now.key, now.uid, "the two must not be conflated");

    let local = test_track(&"/music/a.flac".to_string());
    let now = track_info(&local, &crate::offline::OfflineIndex::default());
    assert_eq!(now.key, now.uid);
}

#[tokio::test]
async fn a_track_whose_media_cannot_be_reached_says_so() {
    for (kind, code) in [
        (std::io::ErrorKind::NotFound, api::ErrorCode::NotFound),
        (
            std::io::ErrorKind::NotConnected,
            api::ErrorCode::SourceUnreachable,
        ),
    ] {
        let provider: FactoryOverride = Arc::new(move |_| {
            Some(Box::new(move || Err(std::io::Error::new(kind, "shut"))) as SourceFactory)
        });
        let harness = harness_with_provider(|_| {}, provider);
        harness
            .api
            .set_queue(replace(&["track-0"]))
            .await
            .expect("set queue");
        let state = wait_state(&harness.api, "load failed", |state| state.error.is_some()).await;
        assert_eq!(state.error.map(|error| error.code), Some(code), "{kind:?}");
    }
}

/// Entering a source with nothing queued must not keep the position of the one left.
#[tokio::test]
async fn switching_to_an_empty_source_drops_the_position_left_behind() {
    let store = Arc::new(MemoryStore::default());
    let sink = FakeSinkHandle::default();
    let player =
        Player::try_with_sink(Box::new(FakeSink(sink.clone()))).expect("headless player starts");
    let mut config = config::Settings::default();
    config.library.local_sources.push(config::SavedLocalSource {
        id: "local:b".into(),
        name: "B".into(),
        directories: Vec::new(),
    });
    let on_b = config::Source::LocalLibrary("local:b".into());
    let services = PlaybackServices {
        settings: config,
        sources: active_on(config::Source::default()),
        queue_store: Some(store.clone()),
        ..Default::default()
    };
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    let api = LocalApi::new(session.clone());
    session
        .restore_queue(db::QueueSnapshot {
            version: 1,
            queue: vec![test_track(&"a-0".to_string())],
            current_queue_index: 0,
            progress_secs: 4,
            ..Default::default()
        })
        .await
        .expect("restore");
    let paused = api.player_state().await.expect("state");
    assert_eq!(paused.position.map(|anchor| anchor.ms), Some(4000));

    session.set_sources(active_on(on_b.clone()));
    session.persist_now().await;

    let state = api.player_state().await.expect("state");
    assert!(state.track.is_none(), "{:?}", state.track);
    assert_eq!(state.queue.length, 0);
    assert_eq!(state.position, None);
    let saved = store.saved.lock().expect("store lock");
    let (_, last) = saved
        .iter()
        .rev()
        .find(|(at, _)| *at == on_b)
        .expect("B was saved");
    assert_eq!(last.progress_secs, 0);
}

/// A deleted source is not parked: its queue would outlive it.
#[tokio::test]
async fn leaving_a_deleted_source_parks_nothing() {
    let store = Arc::new(MemoryStore::default());
    let sink = FakeSinkHandle::default();
    let player =
        Player::try_with_sink(Box::new(FakeSink(sink.clone()))).expect("headless player starts");
    let mut on_b = config::Settings::default();
    on_b.library.local_sources.push(config::SavedLocalSource {
        id: "local:b".into(),
        name: "B".into(),
        directories: Vec::new(),
    });
    let services = PlaybackServices {
        settings: on_b.clone(),
        sources: active_on(config::Source::LocalLibrary("local:b".into())),
        queue_store: Some(store.clone()),
        ..Default::default()
    };
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    let api = LocalApi::new(session.clone());
    api.set_queue(replace(&["b-0"])).await.expect("set queue");
    wait_committed(&api).await;
    let saves_of_b = || {
        store
            .saved
            .lock()
            .expect("store lock")
            .iter()
            .filter(|(at, _)| *at == config::Source::LocalLibrary("local:b".into()))
            .count()
    };
    session.persist_now().await;
    assert!(saves_of_b() > 0, "the queue was stored while B was active");

    // The order SourceService sends them in: the folder list first, then the active source.
    let mut deleted = on_b.clone();
    deleted.library.remove_local_source("local:b");
    session.set_settings(
        deleted,
        vec![config::SettingKey::Library(
            config::LibraryKey::LocalSources,
        )],
        0,
    );
    session.set_sources(active_on(config::Source::default()));
    session.persist_now().await;

    assert_eq!(
        saves_of_b(),
        0,
        "a deleted source's queue is dropped, not parked"
    );
    assert!(queue_titles(&api).await.is_empty());
}

#[tokio::test]
async fn transport_commands_reach_the_integration_that_owns_playback() {
    let harness = harness(|_| {});
    let stub = Arc::new(StubExternal::default());
    harness.api.session.attach_external(stub.clone());
    harness.api.session.report_external(crate::ExternalReport {
        track: Some(external_track("remote")),
        position_ms: 1000,
        playing: true,
        ..Default::default()
    });

    let state = wait_state(&harness.api, "external track shown", |state| {
        state.track.as_ref().is_some_and(|t| t.title == "remote")
    })
    .await;
    assert_eq!(
        state.external.as_ref().map(|e| e.kind.as_str()),
        Some("stub"),
        "clients are told playback is external"
    );
    assert_eq!(state.phase, ApiPhase::Playing);

    for command in [
        PlayerCommand::Next,
        PlayerCommand::Previous,
        PlayerCommand::Seek { position_ms: 4200 },
        PlayerCommand::Toggle,
    ] {
        harness
            .api
            .player_command(command)
            .await
            .expect("command accepted");
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        transport_calls(&stub),
        vec!["seek:4200", "pause"],
        "next and previous drive the queue, not the integration"
    );
}

/// Switching source replaces what is playing, an integration's device included, so commands stop reaching it.
#[tokio::test]
async fn switching_source_releases_the_integration_that_owned_playback() {
    let harness = harness(|_| {});
    let stub = Arc::new(StubExternal::default());
    harness.api.session.attach_external(stub.clone());
    harness.api.session.report_external(crate::ExternalReport {
        track: Some(external_track("remote")),
        position_ms: 1000,
        playing: true,
        ..Default::default()
    });
    wait_state(&harness.api, "external track shown", |state| {
        state.external.is_some()
    })
    .await;

    let mut elsewhere = config::Settings::default();
    elsewhere
        .library
        .local_sources
        .push(config::SavedLocalSource {
            id: "local:b".into(),
            name: "B".into(),
            directories: Vec::new(),
        });
    harness.api.session.set_settings(
        elsewhere,
        vec![config::SettingKey::Library(
            config::LibraryKey::LocalSources,
        )],
        0,
    );
    harness
        .api
        .session
        .set_sources(active_on(config::Source::LocalLibrary("local:b".into())));
    let state = wait_state(&harness.api, "playback handed back", |state| {
        state.external.is_none()
    })
    .await;
    assert_ne!(state.phase, ApiPhase::Playing);
    harness
        .api
        .player_command(PlayerCommand::Toggle)
        .await
        .expect("toggle accepted");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        transport_calls(&stub),
        vec!["stop"],
        "the device is stopped once and hears nothing after"
    );
}

/// An equalizer preview reaches the engine without becoming the session's settings.
#[tokio::test]
async fn an_equalizer_preview_leaves_the_settings_alone() {
    let harness = harness(|_| {});
    let before = harness.api.session.settings_watch().borrow().clone();
    let mut preview = before.playback.equalizer.clone();
    preview.enabled = !preview.enabled;
    harness.api.session.preview_equalizer(preview);
    harness.api.session.persist_now().await;
    assert_eq!(*harness.api.session.settings_watch().borrow(), before);
}

#[tokio::test]
async fn a_replay_gain_preview_leaves_the_settings_alone() {
    let harness = harness(|_| {});
    let before = harness.api.session.settings_watch().borrow().clone();
    let mut preview = before.playback.replay_gain;
    preview.preamp_db += 3.0;
    harness.api.session.preview_replay_gain(preview);
    harness.api.session.persist_now().await;
    assert_eq!(*harness.api.session.settings_watch().borrow(), before);
}

#[tokio::test]
async fn detaching_an_integration_returns_the_session_to_the_engine() {
    let harness = harness(|_| {});
    let stub = Arc::new(StubExternal::default());
    harness.api.session.attach_external(stub.clone());
    harness.api.session.report_external(crate::ExternalReport {
        track: Some(external_track("remote")),
        playing: true,
        ..Default::default()
    });
    wait_state(&harness.api, "external active", |state| {
        state.external.is_some()
    })
    .await;

    harness.api.session.detach_external();
    let state = wait_state(&harness.api, "external cleared", |state| {
        state.external.is_none()
    })
    .await;
    assert_eq!(state.phase, ApiPhase::Idle);
    assert!(state.track.is_none());

    harness
        .api
        .set_queue(replace(&["a"]))
        .await
        .expect("queue replaced");
    let state = wait_state(&harness.api, "engine plays again", |state| {
        state.track.as_ref().is_some_and(|t| t.title == "a")
    })
    .await;
    assert!(state.external.is_none());
    assert!(
        stub.calls().iter().all(|call| call != "next"),
        "the detached integration hears nothing further"
    );
}

/// A local playlist has no remote listing, so refreshing one must not reach
/// the epoch sweep that drops whatever the remote no longer lists -- for
/// Local that is every entry it has. Reachable from any client: the gRPC
/// surface exposes the call with no capability guard of its own.
#[tokio::test]
async fn refreshing_a_local_playlist_keeps_its_entries() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("playlists.db"))
        .await
        .expect("db");
    let sink = FakeSinkHandle::default();
    let player =
        Player::try_with_sink(Box::new(FakeSink(sink.clone()))).expect("headless player starts");
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        PlaybackServices::default(),
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    let playlists = crate::PlaylistService::new(database, session);
    let keys = vec!["song-a".to_string(), "song-b".to_string()];
    let id = playlists.create("mix", &keys).await.expect("create");

    playlists.refresh(&id).await.expect("refresh");

    let catalog = playlists.catalog().await.expect("catalog");
    let playlist = catalog
        .playlists
        .iter()
        .find(|playlist| playlist.id == id)
        .expect("the playlist survives its own refresh");
    assert_eq!(playlist.track_keys, keys);
}

/// A close inside the 750 ms debounce leaves the newest volume and mute held only by the engine, so the shutdown flush carries them, the level to return to included, to the next start.
#[tokio::test]
async fn volume_and_mute_survive_a_restart_through_the_shutdown_flush() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("volume.db")).await.expect("db");
    database
        .set_playback_state(0.8, false)
        .await
        .expect("seed the database");

    let session = session_from_database(&database).await;
    let state = session.state();
    assert_eq!((state.volume, state.muted), (0.8, false));
    let local = LocalApi::new(session.clone());
    local
        .player_command(PlayerCommand::SetVolume { volume: 0.2 })
        .await
        .expect("set volume");
    local
        .player_command(PlayerCommand::SetMuted { muted: true })
        .await
        .expect("mute");
    wait_state(&local, "muted at the new level", |state| {
        state.muted && state.volume == 0.2
    })
    .await;

    session.persist_now().await;
    assert_eq!(
        database.playback_state().await.expect("load"),
        (0.8, false),
        "the queue flush alone leaves the debounced playback state behind"
    );

    crate::boot::flush_playback_state(&session, &database).await;
    assert_eq!(database.playback_state().await.expect("load"), (0.2, true));

    let restarted = session_from_database(&database).await;
    let state = restarted.state();
    assert_eq!(
        (state.volume, state.muted),
        (0.2, true),
        "the next session seeds from what was flushed"
    );
}

/// Concurrent writers each save then hand the session a config; the session must end on the one saved last, and every save moves the revision.
#[tokio::test]
async fn config_changes_reach_the_session_in_the_order_they_were_saved() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("order.db")).await.expect("db");
    let service = Arc::new(crate::ConfigService::new(
        database,
        dir.path().join("settings.toml"),
        config::Settings::default(),
    ));
    let player = Player::try_with_sink(Box::new(FakeSink(FakeSinkHandle::default())))
        .expect("headless player starts");
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        PlaybackServices::default(),
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    service.attach_session(session.clone());
    let first = service.view().await.expect("view").revision;

    let writers: Vec<_> = (1..=20u8)
        .map(|crossfade| {
            let service = service.clone();
            tokio::spawn(async move {
                service
                    .mutate_state(
                        &[config::SettingKey::Playback(
                            config::PlaybackKey::CrossfadeSeconds,
                        )],
                        move |config| {
                            config.playback.crossfade_seconds = crossfade;
                        },
                    )
                    .await
            })
        })
        .collect();
    for writer in writers {
        writer.await.expect("writer").expect("saved");
    }
    session.persist_now().await;

    let saved = service.snapshot().await.playback.crossfade_seconds;
    assert_eq!(
        session.settings_watch().borrow().playback.crossfade_seconds,
        saved,
        "the session holds what was saved last"
    );
    assert_eq!(service.view().await.expect("view").revision, first + 20);
}

#[tokio::test]
async fn a_track_with_no_other_version_refuses_the_switch() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["track-0"]))
        .await
        .expect("queue");
    wait_committed(&harness.api).await;
    let error = harness
        .api
        .player_command(PlayerCommand::SetVersion {
            version: api::TrackVersion::Video,
        })
        .await
        .expect_err("no video to switch to");
    assert_eq!(error.code, ErrorCode::InvalidInput);
    assert_eq!(
        harness.api.player_state().await.unwrap().track.unwrap().key,
        "track-0"
    );
}

#[tokio::test]
async fn a_counterpart_the_source_finds_later_reaches_the_playing_row() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["ytm-bare:b", "track-1"]))
        .await
        .expect("queue");
    let state = wait_committed(&harness.api).await;
    let track = state.track.expect("playing");
    assert_eq!(track.counterpart, None);

    let _ = harness
        .api
        .session
        .cmd_tx
        .send(SessionCmd::CounterpartFound {
            uid: track.uid.clone(),
            counterpart: Box::new(music_video_of("ytm-bare:b")),
        });
    let state = wait_state(&harness.api, "the counterpart on the row", |state| {
        state
            .track
            .as_ref()
            .is_some_and(|t| t.counterpart.is_some())
    })
    .await;
    assert_eq!(
        state.track.unwrap().version(),
        Some(api::TrackVersion::Song)
    );
    let snapshot = harness.api.queue_snapshot().await.expect("snapshot");
    assert_eq!(
        snapshot.items[0]
            .counterpart
            .as_ref()
            .map(|c| c.key.as_str()),
        Some("ytm-bare:b-video")
    );
    assert_eq!(snapshot.items[1].counterpart, None);
}

#[tokio::test]
async fn a_replace_that_fails_keeps_the_origin() {
    let provider: FactoryOverride = Arc::new(|track| {
        (!track.title.starts_with("unavailable-server:"))
            .then(|| wav_factory(track.duration.min(6)))
    });
    let harness = harness_with_provider(|_| {}, provider);
    harness
        .api
        .set_queue(from_context(QueueMode::Replace, album("a")))
        .await
        .expect("set queue");

    let error = harness
        .api
        .set_queue(from_context(
            QueueMode::Replace,
            album("unavailable-server:x"),
        ))
        .await
        .expect_err("unavailable replacement is rejected");
    assert_eq!(error.code, ErrorCode::SourceUnreachable);
    assert_eq!(origin_of(&harness.api).await, Some(album("a")));
}

#[tokio::test]
async fn each_source_keeps_its_own_origin_across_a_switch() {
    let store = Arc::new(MemoryStore::default());
    let player = Player::try_with_sink(Box::new(FakeSink(FakeSinkHandle::default())))
        .expect("headless player starts");
    let mut config = config::Settings::default();
    config.library.local_sources.push(config::SavedLocalSource {
        id: "local:b".into(),
        name: "B".into(),
        directories: Vec::new(),
    });
    let on_a = active_on(config::Source::default());
    let on_b = active_on(config::Source::LocalLibrary("local:b".into()));
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        PlaybackServices {
            settings: config,
            sources: on_a.clone(),
            queue_store: Some(store.clone()),
            ..Default::default()
        },
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    let api = LocalApi::new(session.clone());
    let switch = |to: &Arc<server::sources::Sources>| {
        session.set_sources(to.clone());
        session.persist_now()
    };

    api.set_queue(from_context(QueueMode::Replace, album("a")))
        .await
        .expect("set queue");
    switch(&on_b).await;
    assert_eq!(origin_of(&api).await, None, "B was never visited");
    api.set_queue(from_context(QueueMode::Replace, playlist("p")))
        .await
        .expect("set queue");

    switch(&on_a).await;
    assert_eq!(origin_of(&api).await, Some(album("a")));
    switch(&on_b).await;
    assert_eq!(origin_of(&api).await, Some(playlist("p")));
}

/// Touching the level means wanting to hear it, so a `SetVolume` while muted unmutes; starting muted at a stored level does not.
#[tokio::test]
async fn setting_a_level_while_muted_unmutes_and_muting_leaves_the_level() {
    let harness = harness_at_volume(0.5, true);
    let api = &harness.api;
    let mute = |muted| api.player_command(PlayerCommand::SetMuted { muted });

    let state = api.player_state().await.expect("state");
    assert!(state.muted, "a stored mute is kept at spawn");
    assert_eq!(state.volume, 0.5);
    mute(true).await.expect("muting again changes nothing");
    let state = api.player_state().await.expect("state");
    assert!(state.muted);
    assert_eq!(state.volume, 0.5);

    api.player_command(PlayerCommand::SetVolume { volume: 0.3 })
        .await
        .expect("set volume");
    let state = api.player_state().await.expect("state");
    assert!(!state.muted);
    assert_eq!(state.volume, 0.3);

    mute(false).await.expect("unmuting what is not muted");
    assert_eq!(api.player_state().await.unwrap().volume, 0.3);
}

#[tokio::test]
async fn an_integration_taking_over_while_muted_starts_silent() {
    let harness = harness(|_| {});
    harness
        .api
        .player_command(PlayerCommand::SetMuted { muted: true })
        .await
        .expect("mute");
    let stub = Arc::new(StubExternal::default());
    harness.api.session.attach_external(stub.clone());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(stub.calls(), vec!["volume:0"]);
}

#[tokio::test]
async fn offline_mode_refuses_a_chosen_song_without_a_copy_rather_than_play_another() {
    let (harness, offline, _dir) = cached_harness(Arc::new(Unreachable)).await;
    offline
        .cache()
        .store(
            "ytm-kept",
            "yt",
            server::stream::stream_buffer::Captured {
                bytes: b"audio".to_vec(),
                content_type: Some("audio/webm".into()),
            },
        )
        .await
        .expect("cached");
    offline.set_offline_mode(true);
    harness
        .api
        .set_queue(SetQueueRequest {
            start_index: Some(1),
            ..replace(&["/music/first.flac", "ytm-kept"])
        })
        .await
        .expect("a song with a copy plays");
    wait_committed(&harness.api).await;
    let before = harness.api.queue_snapshot().await.expect("snapshot");

    for (keys, start) in [
        (&["ytm-kept", "ytm-gone", "/music/next.flac"][..], 1),
        (&["ytm-gone", "ytm-kept"][..], 0),
        (&["ytm-kept", "ytm-gone"][..], 1),
    ] {
        let refused = harness
            .api
            .set_queue(SetQueueRequest {
                start_index: Some(start),
                ..replace(keys)
            })
            .await
            .expect_err("the chosen song has no copy");
        assert_eq!(
            refused.reason,
            Some(api::ErrorReason::OfflineMode),
            "{keys:?}"
        );
    }

    let after = harness.api.queue_snapshot().await.expect("snapshot");
    let keys = |snapshot: &api::QueueSnapshot| -> Vec<String> {
        snapshot.items.iter().map(|row| row.key.clone()).collect()
    };
    assert_eq!(keys(&after), keys(&before), "the queue is left as it was");
    assert_eq!(after.position, before.position, "nothing else started");
}

#[tokio::test]
async fn a_failed_incoming_load_drops_the_outgoing_plan() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let harness = planned_harness_gated(gate.clone(), true).await;
    drive_until(&harness, "mix armed", crossfade_armed).await;
    open_gate(&gate);

    // Planned, track-0 would end with the mix at 4.5 s; dropped, it plays 6 s.
    let (_, pulled) = drive_timed(&harness, "track-0 over", |state| {
        state.queue.index != Some(0) || state.phase == ApiPhase::Ended
    })
    .await;
    assert!(
        pulled >= Duration::from_secs_f64(5.5),
        "track-0 ended at {pulled:?}"
    );
}

#[tokio::test]
async fn a_plan_into_an_integration_track_is_not_armed() {
    let stub = Arc::new(StubExternal::default());
    let harness = planned_harness_with(
        PlannedLibrary(stub_plan(PLAN_START)),
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
        Some(stub.clone()),
        "spotify:track-1",
    )
    .await;

    // Past the plan's start, track-0 still plays in the engine.
    let rounds = AtomicUsize::new(0);
    let past_start = (PLAN_START + 0.5) * f64::from(TEST_CONFIG.sample_rate);
    let state = drive_until(&harness, "past the mix start", |_| {
        let pulled = rounds.fetch_add(1, Ordering::Relaxed) as u32 * DRIVE_FRAMES;
        f64::from(pulled) >= past_start
    })
    .await;
    assert_eq!(state.phase, ApiPhase::Playing, "{state:?}");
    assert!(state.external.is_none(), "{state:?}");
}

#[tokio::test]
async fn a_plan_in_time_replaces_one_that_came_too_late() {
    let asked = Arc::new(AtomicUsize::new(0));
    let harness = planned_harness_with(
        Replanning(asked.clone()),
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
        None,
        "track-1",
    )
    .await;
    tokio::time::timeout(Duration::from_secs(10), async {
        while asked.load(Ordering::SeqCst) < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the plugin is asked again");
    tokio::time::sleep(Duration::from_millis(100)).await;

    let (_, pulled) = drive_timed(&harness, "mix armed", crossfade_armed).await;
    assert!(
        pulled < Duration::from_secs(1),
        "armed {pulled:?} in, not in the last second"
    );
}
