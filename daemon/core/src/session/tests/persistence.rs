use super::*;

#[tokio::test]
async fn recents_record_once_per_committed_track() {
    let recorder = Arc::new(MemoryRecorder {
        recents: Mutex::new(Vec::new()),
        listens: Mutex::new(Vec::new()),
    });
    let harness = harness_with_services(
        |_| {},
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
        Some(recorder.clone()),
    );

    harness
        .api
        .set_queue(replace(&["short-a", "short-b"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    drive_until(&harness, "auto-advance to second track", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;

    tokio::time::sleep(Duration::from_millis(50)).await;
    let recents = recorder.recents.lock().expect("lock").clone();
    assert_eq!(recents, vec!["short-a".to_string(), "short-b".to_string()]);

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
    tokio::time::sleep(Duration::from_millis(50)).await;
    let recents = recorder.recents.lock().expect("lock").clone();
    assert_eq!(recents.len(), 2, "resume must not re-record the same track");
}

/// A track counts once half of it has played, before it ends: the fake sink
/// only advances when pulled, so the one-second track stays playing.
#[tokio::test]
async fn a_track_counts_as_listened_once_half_of_it_has_played() {
    let recorder = Arc::new(MemoryRecorder {
        recents: Mutex::new(Vec::new()),
        listens: Mutex::new(Vec::new()),
    });
    let harness = harness_with_services(
        |_| {},
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
        Some(recorder.clone()),
    );

    harness
        .api
        .set_queue(replace(&["short-a", "short-b"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    tokio::time::sleep(Duration::from_millis(1_600)).await;

    let listens = recorder.listens.lock().expect("lock").clone();
    assert_eq!(listens, vec!["short-a".to_string()]);
}

/// Skipping before the threshold counts nothing, and the skipped track's
/// watcher stops rather than counting later; a paused track gains no time.
#[tokio::test]
async fn a_skip_before_half_the_track_counts_no_listen() {
    let recorder = Arc::new(MemoryRecorder {
        recents: Mutex::new(Vec::new()),
        listens: Mutex::new(Vec::new()),
    });
    let harness = harness_with_services(
        |_| {},
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
        Some(recorder.clone()),
    );

    harness
        .api
        .set_queue(replace(&["a-1", "a-2"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");
    wait_state(&harness.api, "second track committed", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    harness
        .api
        .player_command(PlayerCommand::Pause)
        .await
        .expect("pause");
    // Past the six-second tracks' three-second threshold.
    tokio::time::sleep(Duration::from_millis(3_600)).await;

    assert!(recorder.listens.lock().expect("lock").is_empty());
}

/// A client re-reading play history on its event must find the write that caused it.
#[tokio::test]
async fn play_history_is_announced_after_it_is_written() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let harness = harness_with_services(
        |_| {},
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
        Some(Arc::new(SlowRecorder { log: log.clone() })),
    );
    let mut events = harness.api.session.subscribe();
    let heard = log.clone();
    tokio::spawn(async move {
        while let Ok(event) = events.recv().await {
            if matches!(
                event,
                ApiEvent::LibraryInvalidated {
                    table: api::Table::Recents
                }
            ) {
                heard.lock().expect("log lock").push("announced");
            }
        }
    });

    harness
        .api
        .set_queue(replace(&["short-a", "short-b"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    // The first track plays past its one-second threshold, so it counts.
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    drive_until(&harness, "auto-advance to second track", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    let log = log.lock().expect("log lock").clone();
    let (mut written, mut announced) = (0, 0);
    for entry in &log {
        match *entry {
            "written" => written += 1,
            _ => announced += 1,
        }
        assert!(announced <= written, "announced before written: {log:?}");
    }
    assert_eq!(
        (written, announced),
        (3, 3),
        "two recents and a listen: {log:?}"
    );
}

#[tokio::test]
async fn restore_seeds_a_paused_resume_point_and_play_continues_there() {
    let harness = harness(|_| {});
    let snapshot = db::QueueSnapshot {
        version: 1,
        queue: ["track-0", "track-1", "track-2"]
            .iter()
            .map(|key| test_track(&(*key).to_string()))
            .collect(),
        current_queue_index: 1,
        progress_secs: 2,
        shuffle_order: Vec::new(),
        shuffle_enabled: false,
        radio_cursor: None,
        origin: None,
        stations: Default::default(),
    };
    harness
        .api
        .session
        .restore_queue(snapshot)
        .await
        .expect("restore");

    let state = harness.api.player_state().await.expect("state");
    assert_eq!(state.phase, ApiPhase::Idle);
    assert_eq!(state.queue.index, Some(1));
    assert_eq!(
        state.track.as_ref().map(|t| t.title.as_str()),
        Some("track-1")
    );
    let anchor = state.position.expect("restored anchor");
    assert_eq!(anchor.ms, 2000);
    assert!(!anchor.playing);

    harness
        .api
        .player_command(PlayerCommand::Play)
        .await
        .expect("play");
    let state = wait_committed(&harness.api).await;
    let anchor = state.position.expect("anchor");
    assert!(anchor.ms >= 2000, "resumed at {}ms", anchor.ms);
}

#[tokio::test]
async fn persist_now_writes_the_current_snapshot() {
    let store = Arc::new(MemoryStore::default());
    let sink = FakeSinkHandle::default();
    let player =
        Player::try_with_sink(Box::new(FakeSink(sink.clone()))).expect("headless player starts");
    let services = PlaybackServices {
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

    api.set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(&api).await;
    session.persist_now().await;

    let saved = store.saved.lock().expect("store lock");
    let (_, last) = saved.last().expect("at least one snapshot");
    assert_eq!(last.version, 1);
    assert_eq!(last.queue.len(), 2);
    assert_eq!(last.current_queue_index, 0);
    assert!(!last.shuffle_enabled);
}

/// An integration has no mute of its own: muting sends volume zero, unmuting the level back.
#[tokio::test]
async fn muting_an_integration_zeroes_its_volume_and_unmuting_restores_it() {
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

    for command in [
        PlayerCommand::SetVolume { volume: 0.4 },
        PlayerCommand::SetMuted { muted: true },
        PlayerCommand::SetMuted { muted: false },
    ] {
        harness
            .api
            .player_command(command)
            .await
            .expect("command accepted");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let calls = stub.calls();
    // The first call is the level the integration was handed as it took over.
    assert_eq!(
        calls[calls.len() - 3..],
        ["volume:0.4", "volume:0", "volume:0.4"]
    );
    let state = harness.api.player_state().await.expect("state");
    assert!(!state.muted);
    assert_eq!(state.volume, 0.4);
}

#[tokio::test]
async fn the_shutdown_flush_persists_mute_without_touching_the_volume() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("mute.db")).await.expect("db");
    database
        .set_playback_state(0.8, false)
        .await
        .expect("seed the database");
    let session = session_from_database(&database).await;
    LocalApi::new(session.clone())
        .player_command(api::PlayerCommand::SetMuted { muted: true })
        .await
        .expect("mute");

    crate::boot::flush_playback_state(&session, &database).await;

    assert_eq!(database.playback_state().await.expect("load"), (0.8, true));
}
