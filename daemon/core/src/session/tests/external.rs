use super::*;

#[tokio::test]
async fn unavailable_queue_targets_do_not_replace_the_current_track() {
    let provider: FactoryOverride = Arc::new(|track| {
        (!track.title.starts_with("unavailable-server:"))
            .then(|| wav_factory(track.duration.min(6)))
    });
    let harness = harness_with_provider(|_| {}, provider);
    let mut request = replace(&[
        "unavailable-server:previous",
        "track-0",
        "unavailable-server:next",
    ]);
    request.start_index = Some(1);
    harness
        .api
        .set_queue(request)
        .await
        .expect("set initial queue");
    let before = wait_committed(&harness.api).await;

    for result in [
        harness.api.queue_edit(QueueEdit::Jump { index: 2 }).await,
        harness.api.player_command(PlayerCommand::Next).await,
        harness.api.player_command(PlayerCommand::Previous).await,
    ] {
        let error = result.expect_err("unavailable target is rejected");
        assert_eq!(error.code, ErrorCode::SourceUnreachable);
        let state = harness.api.player_state().await.expect("state");
        assert_eq!(state.queue.index, before.queue.index);
        assert_eq!(state.track, before.track);
        assert_eq!(state.intent, before.intent);
    }

    let error = harness
        .api
        .set_queue(replace(&["unavailable-server:replacement"]))
        .await
        .expect_err("unavailable replacement is rejected");
    assert_eq!(error.code, ErrorCode::SourceUnreachable);
    let state = harness.api.player_state().await.expect("state");
    assert_eq!(state.queue.length, 3);
    assert_eq!(state.queue.index, before.queue.index);
    assert_eq!(state.track, before.track);
    assert_eq!(state.intent, before.intent);
}

/// A seek past what a stream has delivered waits on it, so its anchor holds at the target.
#[tokio::test]
async fn a_seek_into_what_has_not_arrived_holds_the_anchor_at_the_target() {
    let (harness, arrived) = trickle_harness();
    harness
        .api
        .set_queue(replace(&["track-0"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    drive_until(&harness, "the audio flows", |state| {
        state.position.is_some_and(|anchor| anchor.playing)
    })
    .await;

    harness
        .api
        .player_command(PlayerCommand::Seek { position_ms: 4_000 })
        .await
        .expect("seek");
    let held = drive_until(&harness, "the seek waits on the stream", |state| {
        state
            .position
            .is_some_and(|anchor| !anchor.playing && anchor.ms == 4_000)
    })
    .await;
    assert_eq!(held.phase, ApiPhase::Playing);

    arrive_all(&arrived);
    let running = drive_until(&harness, "the audio passes the target", |state| {
        state.position.is_some_and(|anchor| anchor.playing)
    })
    .await;
    assert!(running.position.expect("anchor").ms >= 4_000);
}

/// A push the server refused is not marked as synced, so the next tick sends it again.
#[tokio::test]
async fn a_remote_queue_push_counts_only_once_the_server_takes_it() {
    use crate::persistence::QueueStore as _;
    let (server, _dir) = queue_server().await;
    let store = Arc::new(MemoryStore::default());
    let synced = SyncedMark::default();
    let (jobs, rx) = mpsc::unbounded_channel();
    let writer_store: Arc<dyn crate::persistence::QueueStore> = store.clone();
    tokio::spawn(write_remote_queue(rx, synced.clone(), Some(writer_store)));
    let mark = RemoteQueueMark {
        tracks: 1,
        current_key: Some("a".into()),
        playing: false,
    };
    let push = || {
        RemoteQueueJob::Push(RemoteQueuePush {
            source: server.clone(),
            store_key: config::Source::default(),
            queue: vec![test_track(&"a".to_string())],
            current_index: 0,
            position_ms: 1000,
            mark: mark.clone(),
        })
    };

    server.failing.store(true, Ordering::SeqCst);
    jobs.send(push()).expect("writer alive");
    flush_remote_queue(&jobs).await;
    assert_eq!(*synced.lock().expect("lock"), None);
    assert_eq!(store.synced_remote(&config::Source::default()).await, None);

    server.failing.store(false, Ordering::SeqCst);
    jobs.send(push()).expect("writer alive");
    flush_remote_queue(&jobs).await;
    assert_eq!(*synced.lock().expect("lock"), Some(mark));
    assert_eq!(
        store.synced_remote(&config::Source::default()).await,
        Some(crate::persistence::queue_fingerprint(
            ["a"],
            Some("a"),
            1000
        ))
    );
}

#[tokio::test]
async fn a_slow_target_pick_does_not_override_a_later_one() {
    let (harness, gate) = harness_with_speakers();
    let api = &harness.api;
    let (slow, fast) = tokio::join!(
        api.select_external_device("local".into(), Some("cast:slow".into())),
        async {
            gate.connecting.notified().await;
            let fast = api
                .select_external_device("local".into(), Some("cast:fast".into()))
                .await;
            gate.open.notify_one();
            fast
        }
    );
    slow.unwrap();
    fast.unwrap();
    wait_state(api, "the later pick plays", |state| {
        state
            .output
            .as_ref()
            .is_some_and(|route| route.id == "cast:fast")
    })
    .await;
    settle().await;
    assert_eq!(output_id(api).await.as_deref(), Some("cast:fast"));
}

#[tokio::test]
async fn going_home_cancels_a_target_pick_still_connecting() {
    let (harness, gate) = harness_with_speakers();
    let api = &harness.api;
    let (slow, home) = tokio::join!(
        api.select_external_device("local".into(), Some("cast:slow".into())),
        async {
            gate.connecting.notified().await;
            let home = api.select_external_device("local".into(), None).await;
            gate.open.notify_one();
            home
        }
    );
    slow.unwrap();
    home.unwrap();
    settle().await;
    assert_ne!(output_id(api).await.as_deref(), Some("cast:slow"));
}

#[tokio::test]
async fn losing_a_target_with_the_next_track_queued_shows_the_pause_and_queues_it_again() {
    let (harness, gate) = harness_with_speakers();
    let api = &harness.api;
    api.set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(api).await;
    api.select_external_device("local".into(), Some("cast:fast".into()))
        .await
        .expect("play on the target");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        gate.sink.pull(2048);
        let state = api.player_state().await.expect("player state");
        let on_target = state
            .output
            .as_ref()
            .is_some_and(|route| route.id == "cast:fast");
        // Committed to the next token while the first still plays: queued in the engine.
        if on_target
            && state.queue.index == Some(0)
            && matches!(state.intent, Intent::Committed { token } if token != 1)
        {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the next track was never queued on the target: {state:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let link = gate
        .links
        .lock()
        .expect("links lock")
        .pop()
        .expect("a link");
    link.lost("the receiver went away");
    let state = wait_state(api, "the pause the loss applied", |state| {
        state.phase == ApiPhase::Paused
    })
    .await;
    assert!(
        matches!(state.intent, Intent::Committed { token: 1 }),
        "the first track is intended again: {state:?}"
    );
    assert_eq!(state.queue.index, Some(0));

    api.player_command(PlayerCommand::Play)
        .await
        .expect("resume");
    drive_until(&harness, "the next track after the resume", |state| {
        state.queue.index == Some(1) && state.phase == ApiPhase::Playing
    })
    .await;
}

#[tokio::test]
async fn a_seek_back_into_the_outgoing_track_while_a_target_opens_plays_it() {
    let (harness, gate) = harness_with_speakers_and(|config| config.playback.crossfade_seconds = 1);
    let api = &harness.api;
    api.set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(api).await;
    drive_until(&harness, "running crossfade", |state| {
        state.fading.is_some() && matches!(state.intent, Intent::Committed { token: 2 })
    })
    .await;

    let moving = api.select_external_device("local".into(), Some("cast:slowopen".into()));
    let seeking = async {
        let waiting = gate.clone();
        tokio::task::spawn_blocking(move || waiting.wait_for_open())
            .await
            .expect("open wait");
        api.player_command(PlayerCommand::Seek { position_ms: 1_500 })
            .await
            .expect("seek the visible track");
        let state = api.player_state().await.expect("player state");
        gate.finish_open();
        state
    };
    let (moved, seeked) = tokio::join!(moving, seeking);
    moved.expect("play on the target");
    assert_eq!(seeked.queue.index, Some(0), "the seek undid the fade");

    // The move finished the fade and the engine dropped the seek, so the
    // outgoing track loads again where the seek asked.
    let reloaded = wait_state(api, "the outgoing track loaded again", |state| {
        state.queue.index == Some(0)
            && matches!(state.intent, Intent::Committed { token } if token > 2)
    })
    .await;
    let at = reloaded.position.expect("anchor").ms;
    assert!((1_500..3_000).contains(&at), "resumed at {at} ms");

    // It plays on from there, then hands over to the next.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        gate.sink.pull(2048);
        let state = api.player_state().await.expect("player state");
        if state.queue.index == Some(1) && state.phase == ApiPhase::Playing {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the session never moved past the track it showed: {state:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn a_source_without_devices_lists_only_targets() {
    let harness = harness(|_| {});
    let devices = harness
        .api
        .external_devices("local".into())
        .await
        .expect("no error for a source with no devices of its own");
    assert!(devices.is_empty());
}

#[tokio::test]
async fn choosing_a_local_output_cancels_a_target_pick_still_connecting() {
    let (mut harness, gate) = harness_with_speakers();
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
    let api = &harness.api;
    let (slow, local) = tokio::join!(
        api.select_external_device("local".into(), Some("cast:slow".into())),
        async {
            gate.connecting.notified().await;
            let local = api
                .edit_config(vec![config::SettingsEdit::Playback(
                    config::PlaybackEdit::OutputDevice(Some("fake:elsewhere".into())),
                )])
                .await;
            gate.open.notify_one();
            local
        }
    );
    slow.unwrap();
    local.unwrap();
    settle().await;
    assert_ne!(output_id(api).await.as_deref(), Some("cast:slow"));
}

#[tokio::test]
async fn leaving_devices_with_nothing_to_leave_is_no_error() {
    let harness = harness(|_| {});
    harness
        .api
        .select_external_device("local".into(), None)
        .await
        .expect("going home from home is fine");
}
