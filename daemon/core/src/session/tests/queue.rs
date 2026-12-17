use super::*;

#[tokio::test]
async fn album_artwork_arriving_after_playback_refreshes_the_queue() {
    let source = config::Source::Server("nas".into());
    let harness = harness(|_| {});
    harness.api.session.set_sources(active_on(source.clone()));
    harness
        .api
        .set_queue(replace(&["smb:01.flac", "smb:02.flac"]))
        .await
        .unwrap();
    wait_committed(&harness.api).await;
    harness
        .api
        .player_command(PlayerCommand::Pause)
        .await
        .unwrap();
    let album = reader::Album {
        id: String::new(),
        title: "Album".into(),
        artist: String::new(),
        genre: String::new(),
        year: 0,
        cover_path: Some(PathBuf::from("/cache/album.jpg")),
        manual_cover: false,
        artist_id: None,
        artist_key: None,
    };
    harness.api.session.update_album_covers(
        &config::Source::Server("other".into()),
        std::slice::from_ref(&album),
    );
    let unchanged = harness.api.queue_snapshot().await.unwrap();
    assert!(unchanged.items.iter().all(|track| track.artwork.is_none()));
    harness.api.session.update_album_covers(&source, &[album]);
    let state = wait_state(&harness.api, "background cover", |state| {
        state
            .track
            .as_ref()
            .is_some_and(|track| track.artwork.is_some())
    })
    .await;
    assert_eq!(state.phase, ApiPhase::Paused);
    assert_eq!(state.queue.index, Some(0));
    let queue = harness.api.queue_snapshot().await.unwrap();
    assert!(queue.items.iter().all(|track| track.artwork.is_some()));
}

#[tokio::test]
async fn replay_gain_auto_follows_shuffle_and_queue_edits() {
    let harness = replay_gain_harness(Arc::new(|_| Some(wav_factory(6))));
    harness.api.set_queue(replace(&["a", "b"])).await.unwrap();
    wait_committed(&harness.api).await;
    wait_replay_gain(&harness, -12.0).await;
    for shuffle in [true, false] {
        harness
            .api
            .player_command(PlayerCommand::SetMode {
                shuffle: Some(shuffle),
                loop_mode: None,
            })
            .await
            .unwrap();
        wait_replay_gain(&harness, if shuffle { -6.0 } else { -12.0 }).await;
    }
    harness
        .api
        .queue_edit(QueueEdit::Remove { index: 1 })
        .await
        .unwrap();
    wait_replay_gain(&harness, -6.0).await;
    harness
        .api
        .set_queue(enqueue(QueueMode::Append, &["b"]))
        .await
        .unwrap();
    wait_replay_gain(&harness, -12.0).await;
}

#[tokio::test]
async fn set_queue_then_window_round_trips() {
    let harness = harness(|_| {});
    let ack = harness
        .api
        .set_queue(replace(&["track-0", "track-1", "track-2"]))
        .await
        .expect("set queue");
    assert!(ack.rev > 0);

    let window = harness
        .api
        .queue_window(Page::default())
        .await
        .expect("window");
    assert_eq!(window.total, 3);
    assert_eq!(window.items[0].track.title, "track-0");
    assert_eq!(window.rev, ack.rev);
}

/// A frontend opens the artist and album off the state's row, so it must be the queue's own.
#[tokio::test]
async fn the_playing_row_is_the_one_the_queue_holds() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["credited-0", "track-1"]))
        .await
        .expect("set queue");
    let state = wait_state(&harness.api, "a track to show", |state| {
        state.track.is_some()
    })
    .await;
    let queue = harness.api.queue_snapshot().await.expect("queue");
    let playing = state.track.expect("track");

    assert_eq!(
        playing,
        queue.items[queue.position.expect("position") as usize]
    );
    assert_eq!(playing.credits[0].name, "Ada");
}

#[tokio::test]
async fn replacing_with_an_empty_queue_stops_playback() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["track-0"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    harness
        .api
        .set_queue(replace(&[]))
        .await
        .expect("clear queue");
    let state = harness.api.player_state().await.expect("state");
    assert_eq!(state.queue.length, 0);
    assert_eq!(state.queue.index, None);
    assert_eq!(state.track, None);
    assert_eq!(state.intent, Intent::Stopped);
    assert_eq!(state.phase, ApiPhase::Idle);
    assert_eq!(state.position.expect("position").ms, 0);
}

#[tokio::test]
async fn end_of_queue_pauses_the_live_engine_session() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["short-track"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    let pauses_before = harness.sink.pause_calls();
    let state = drive_until(&harness, "end-of-queue stop", |state| {
        state.intent == Intent::Stopped && state.phase == ApiPhase::Ended
    })
    .await;
    assert_eq!(state.queue.index, Some(0));
    assert!(harness.sink.pause_calls() > pauses_before);
}

/// A listen after a source switch belongs to the source switched to, not the one the session started with.
#[tokio::test]
async fn a_listen_is_credited_to_the_source_active_when_it_played() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("credit.db")).await.expect("db");
    let source_of = |active: config::Source| -> server::source::ActiveSource {
        let sources = server::sources::Sources {
            active,
            ..Default::default()
        };
        Arc::from(server::source::active(database.clone(), &sources))
    };
    let recorder = Arc::new(CreditRecorder::default());
    let harness = harness_with_services(
        |_| {},
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
        Some(recorder.clone()),
    );
    let session = harness.api.session.clone();
    session.set_active_source(Some(source_of(config::Source::default())));
    session.set_active_source(Some(source_of(config::Source::LocalLibrary(
        "local:b".into(),
    ))));

    harness
        .api
        .set_queue(replace(&["short-a"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    // The fake sink only advances when pulled, so the track stays playing in
    // real time and crosses its one-second threshold.
    tokio::time::sleep(Duration::from_millis(1_600)).await;

    assert_eq!(
        recorder.listens.lock().expect("lock").as_slice(),
        [Some("local:b".to_string())]
    );
}

/// Each source keeps its queue: leaving one parks it, coming back resumes it, and a source never visited starts empty.
#[tokio::test]
async fn switching_sources_parks_and_resumes_each_queue() {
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
    let on_a = active_on(config::Source::default());
    let on_b = active_on(config::Source::LocalLibrary("local:b".into()));
    let services = PlaybackServices {
        settings: config,
        sources: on_a.clone(),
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
    api.set_queue(replace(&["a-0", "a-1"]))
        .await
        .expect("set queue");
    wait_committed(&api).await;
    let on_a_titles = queue_titles(&api).await;

    session.set_sources(on_b.clone());
    session.persist_now().await;
    assert!(queue_titles(&api).await.is_empty(), "B was never visited");
    api.set_queue(replace(&["b-0"])).await.expect("set queue");
    wait_committed(&api).await;

    session.set_sources(on_a.clone());
    session.persist_now().await;
    assert_eq!(
        queue_titles(&api).await,
        on_a_titles,
        "A resumes its own queue"
    );

    session.set_sources(on_b);
    session.persist_now().await;
    assert_eq!(queue_titles(&api).await.len(), 1, "and B its own");
}

#[tokio::test]
async fn queue_edit_moves_removes_and_guards_the_playing_row() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["/a.wav", "/b.wav", "/c.wav"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    let err = harness
        .api
        .queue_edit(QueueEdit::Remove { index: 0 })
        .await
        .expect_err("removing the playing row is refused");
    assert_eq!(err.code, ErrorCode::InvalidInput);

    harness
        .api
        .queue_edit(QueueEdit::Move { from: 1, to: 2 })
        .await
        .expect("move");
    let window = harness
        .api
        .queue_window(Page::default())
        .await
        .expect("window");
    assert_eq!(window.items[1].track.title, "/c.wav");
    assert_eq!(window.items[2].track.title, "/b.wav");

    harness
        .api
        .queue_edit(QueueEdit::Remove { index: 2 })
        .await
        .expect("remove tail");
    let window = harness
        .api
        .queue_window(Page::default())
        .await
        .expect("window");
    assert_eq!(window.total, 2);

    let err = harness
        .api
        .queue_edit(QueueEdit::Jump { index: 9 })
        .await
        .expect_err("out of range jump");
    assert_eq!(err.code, ErrorCode::InvalidInput);

    harness
        .api
        .queue_edit(QueueEdit::Jump { index: 1 })
        .await
        .expect("jump");
    let state = wait_state(&harness.api, "jump target playing", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|t| t.title.as_str()),
        Some("/c.wav")
    );
}

/// A queue that could not be read is not saved over, until a new one is built in its place.
#[tokio::test]
async fn an_unreadable_queue_is_not_saved_over() {
    let b = config::Source::LocalLibrary("local:b".into());
    let store = Arc::new(UnreadableStore {
        inner: MemoryStore::default(),
        unreadable: b.clone(),
    });
    let sink = FakeSinkHandle::default();
    let player =
        Player::try_with_sink(Box::new(FakeSink(sink.clone()))).expect("headless player starts");
    let mut config = config::Settings::default();
    config.library.local_sources.push(config::SavedLocalSource {
        id: "local:b".into(),
        name: "B".into(),
        directories: Vec::new(),
    });
    let on_a = active_on(config::Source::default());
    let on_b = active_on(b.clone());
    let services = PlaybackServices {
        settings: config,
        sources: on_a.clone(),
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
    api.set_queue(replace(&["a-0"])).await.expect("set queue");
    wait_committed(&api).await;
    let saves_of_b = || {
        store
            .inner
            .saved
            .lock()
            .expect("store lock")
            .iter()
            .filter(|(at, _)| *at == b)
            .count()
    };

    session.set_sources(on_b.clone());
    session.persist_now().await;
    assert!(queue_titles(&api).await.is_empty());
    api.player_command(PlayerCommand::SetVolume { volume: 0.3 })
        .await
        .expect("a change that marks the session dirty");
    api.player_command(PlayerCommand::SetMode {
        shuffle: Some(true),
        loop_mode: None,
    })
    .await
    .expect("a shuffle toggle on nothing builds no queue");
    session.persist_now().await;
    session.set_sources(on_a);
    session.persist_now().await;
    assert_eq!(saves_of_b(), 0, "nothing was saved over B's queue");

    session.set_sources(on_b);
    session.persist_now().await;
    api.set_queue(replace(&["b-new"])).await.expect("set queue");
    wait_committed(&api).await;
    session.persist_now().await;
    assert!(saves_of_b() > 0, "a queue built on B is saved again");
}

/// The whole point of a sink: a track the engine cannot decode is handed to
/// the integration, and the next one that it can comes back to the engine.
/// Both directions go through the load path, so a jump switches sides too.
#[tokio::test]
async fn playback_moves_between_the_engine_and_an_integration() {
    let harness = harness(|_| {});
    let stub = Arc::new(StubExternal::default());
    harness.api.session.set_external_sink(stub.clone());

    harness
        .api
        .set_queue(replace(&["spotify:remote", "local.wav"]))
        .await
        .expect("queue replaced");

    let state = wait_state(&harness.api, "the integration took the track", |state| {
        state.external.is_some()
    })
    .await;
    assert_eq!(
        state.external.as_ref().map(|it| it.kind.as_str()),
        Some("stub")
    );
    assert!(
        stub.calls()
            .iter()
            .any(|call| call == "load:spotify:remote"),
        "the integration was asked to play the track, got {:?}",
        stub.calls()
    );

    harness.api.session.report_external(crate::ExternalReport {
        track: Some(external_track("spotify:remote")),
        playing: true,
        completed: true,
        ..Default::default()
    });
    wait_state(&harness.api, "the engine took it back", |state| {
        state.external.is_none() && state.track.as_ref().is_some_and(|t| t.title == "local.wav")
    })
    .await;
    assert!(
        stub.calls().iter().any(|call| call == "stop"),
        "the integration was told to give up playback, got {:?}",
        stub.calls()
    );
}

/// The Spotify tab's report carries no album id and sometimes no art, so the
/// track kopuz queued keeps its library row while the tab is playing it.
#[tokio::test]
async fn an_integration_playing_the_queued_track_shows_the_library_row() {
    let harness = harness(|_| {});
    let stub = Arc::new(StubExternal::default());
    harness.api.session.set_external_sink(stub.clone());
    harness
        .api
        .set_queue(replace(&["spotify:remote"]))
        .await
        .expect("queue replaced");
    wait_state(&harness.api, "the integration took the track", |state| {
        state.external.is_some()
    })
    .await;

    harness.api.session.report_external(crate::ExternalReport {
        track: Some(external_track("remote")),
        position_ms: 1000,
        playing: true,
        ..Default::default()
    });
    let state = wait_state(&harness.api, "the report applied", |state| {
        state.phase == ApiPhase::Playing && state.position.is_some_and(|p| p.ms == 1000)
    })
    .await;
    assert_eq!(
        state.track.map(|track| track.title),
        Some("spotify:remote".to_string()),
        "the queued row, not the tab's bare copy"
    );
}

#[tokio::test]
async fn a_queue_row_plays_without_reshuffling_the_rest() {
    let harness = shuffled_harness().await;
    let before = play_order(&harness.api).await;

    harness
        .api
        .queue_edit(QueueEdit::Jump { index: 5 })
        .await
        .expect("jump");

    assert_eq!(play_order(&harness.api).await, before);
}

#[tokio::test]
async fn a_track_list_row_repins_the_shuffle_around_itself() {
    let harness = shuffled_harness().await;

    harness
        .api
        .queue_edit(QueueEdit::JumpPhysical { index: 6 })
        .await
        .expect("jump");

    assert_eq!(play_order(&harness.api).await[0], "track-6");
}

#[tokio::test]
async fn the_snapshot_lists_a_shuffled_queue_in_play_order() {
    let harness = shuffled_harness().await;
    let titles = |snapshot: &api::QueueSnapshot| -> Vec<String> {
        snapshot.items.iter().map(|t| t.title.clone()).collect()
    };

    let snapshot = harness.api.queue_snapshot().await.expect("snapshot");
    assert!(snapshot.shuffle);
    assert_eq!(titles(&snapshot), play_order(&harness.api).await);
    assert_eq!(snapshot.shuffle_order.len(), 8);
    let mut sorted = snapshot.shuffle_order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..8).collect::<Vec<u32>>(), "a full permutation");
    for (position, physical) in snapshot.shuffle_order.iter().enumerate() {
        assert_eq!(
            snapshot.items[position].title,
            format!("track-{physical}"),
            "shuffle_order[{position}] names the unshuffled index"
        );
    }
    assert_eq!(snapshot.position, Some(0));

    harness
        .api
        .queue_edit(QueueEdit::JumpPhysical { index: 6 })
        .await
        .expect("jump");
    let snapshot = harness.api.queue_snapshot().await.expect("snapshot");
    let position = snapshot.position.expect("position") as usize;
    assert_eq!(snapshot.items[position].title, "track-6");
    assert_eq!(snapshot.shuffle_order[position], 6);
    assert_eq!(titles(&snapshot), play_order(&harness.api).await);

    harness
        .api
        .player_command(PlayerCommand::SetMode {
            shuffle: Some(false),
            loop_mode: None,
        })
        .await
        .expect("shuffle off");
    let snapshot = harness.api.queue_snapshot().await.expect("snapshot");
    assert!(!snapshot.shuffle && snapshot.shuffle_order.is_empty());
    assert_eq!(
        titles(&snapshot),
        (0..8).map(|i| format!("track-{i}")).collect::<Vec<_>>()
    );
    let position = snapshot.position.expect("position") as usize;
    assert_eq!(
        snapshot.items[position].title, "track-6",
        "still playing it"
    );
}

/// Clearing the queue clears the server's, or the next start would adopt it back; a session that never had one sends nothing.
#[tokio::test]
async fn clearing_the_queue_clears_the_servers_too() {
    let (server, _dir) = queue_server().await;
    let player = Player::try_with_sink(Box::new(FakeSink(FakeSinkHandle::default())))
        .expect("headless player starts");
    let services = PlaybackServices {
        active_source: Some(server.clone()),
        queue_store: Some(Arc::new(MemoryStore::default())),
        ..Default::default()
    };
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    let api = LocalApi::new(session.clone());

    session.persist_now().await;
    assert!(server.saves.lock().expect("lock").is_empty());

    api.set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(&api).await;
    session.persist_now().await;
    session.reset_playback().await.expect("clear");
    session.persist_now().await;

    let saves = server.saves.lock().expect("lock").clone();
    assert_eq!(saves.first().map(Vec::len), Some(2));
    assert_eq!(saves.last(), Some(&Vec::new()));
}

/// A queue fetched from the server lands only if nothing changed the local one while it was on its way.
#[tokio::test]
async fn an_adopted_queue_never_replaces_a_newer_local_one() {
    let harness = harness(|_| {});
    let session = harness.api.session.clone();
    let remote = db::QueueSnapshot {
        version: 1,
        queue: ["remote-0", "remote-1", "remote-2"]
            .iter()
            .map(|key| test_track(&(*key).to_string()))
            .collect(),
        ..Default::default()
    };
    let before_fetch = session.state().queue.rev;
    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");

    let adopted = session
        .adopt_queue(remote.clone(), &config::Source::default(), before_fetch)
        .await
        .expect("adopt");
    assert!(adopted.is_none());
    assert_eq!(queue_titles(&harness.api).await, ["track-0", "track-1"]);

    let adopted = session
        .adopt_queue(
            remote,
            &config::Source::default(),
            session.state().queue.rev,
        )
        .await
        .expect("adopt");
    assert!(adopted.is_some());
    assert_eq!(
        queue_titles(&harness.api).await,
        ["remote-0", "remote-1", "remote-2"]
    );

    let elsewhere = config::Source::LocalLibrary("local:b".into());
    let adopted = session
        .adopt_queue(
            db::QueueSnapshot::default(),
            &elsewhere,
            session.state().queue.rev,
        )
        .await
        .expect("adopt");
    assert!(adopted.is_none(), "fetched from a source no longer active");

    let cleared = session
        .adopt_queue(
            db::QueueSnapshot::default(),
            &config::Source::default(),
            session.state().queue.rev,
        )
        .await
        .expect("adopt");
    assert!(cleared.is_some());
    assert!(queue_titles(&harness.api).await.is_empty());
}

/// Entering a source loads its queue, which is no edit: only what is done to it there reaches its server.
#[tokio::test]
async fn switching_to_a_queue_server_pushes_only_the_edits_made_there() {
    let (server, _dir) = queue_server().await;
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
    let services = PlaybackServices {
        settings: config,
        sources: on_a.clone(),
        queue_store: Some(Arc::new(MemoryStore::default())),
        ..Default::default()
    };
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    let api = LocalApi::new(session.clone());
    api.set_queue(replace(&["a-0", "a-1"]))
        .await
        .expect("set queue");
    wait_committed(&api).await;

    session.set_active_source(Some(server.clone()));
    session.set_sources(on_b.clone());
    session.persist_now().await;
    assert!(
        server.saves.lock().expect("lock").is_empty(),
        "the switch pushed the queue it loaded"
    );

    api.set_queue(replace(&["b-0"])).await.expect("set queue");
    wait_committed(&api).await;
    session.persist_now().await;
    assert_eq!(*server.saves.lock().expect("lock"), [["b-0"]]);

    session.set_active_source(None);
    session.set_sources(on_a);
    session.persist_now().await;
    session.set_active_source(Some(server.clone()));
    session.set_sources(on_b);
    session.persist_now().await;
    assert_eq!(
        server.saves.lock().expect("lock").len(),
        1,
        "resuming the parked queue pushed it"
    );
}

/// A queue taken from the server is not sent back to it.
#[tokio::test]
async fn an_adopted_queue_is_not_pushed_back() {
    let (server, _dir) = queue_server().await;
    let player = Player::try_with_sink(Box::new(FakeSink(FakeSinkHandle::default())))
        .expect("headless player starts");
    let store = Arc::new(MemoryStore::default());
    let services = PlaybackServices {
        active_source: Some(server.clone()),
        queue_store: Some(store.clone()),
        ..Default::default()
    };
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    let remote = db::QueueSnapshot {
        version: 1,
        queue: ["remote-0", "remote-1"]
            .iter()
            .map(|key| test_track(&(*key).to_string()))
            .collect(),
        progress_secs: 3,
        ..Default::default()
    };
    let adopted = session
        .adopt_queue(
            remote,
            &config::Source::default(),
            session.state().queue.rev,
        )
        .await
        .expect("adopt");
    assert!(adopted.is_some());
    session.persist_now().await;

    assert!(server.saves.lock().expect("lock").is_empty());
    let saved = store.saved.lock().expect("store lock");
    let (_, last) = saved.last().expect("the adopted queue is stored here");
    assert_eq!(last.queue.len(), 2);
}

#[tokio::test]
async fn switching_to_the_video_keeps_the_place_in_the_song_and_the_queue() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["ytm-song:a", "track-1"]))
        .await
        .expect("queue");
    wait_committed(&harness.api).await;
    for _ in 0..40 {
        harness.sink.pull(2048);
    }
    harness
        .api
        .player_command(PlayerCommand::Pause)
        .await
        .expect("pause");
    let paused_at = harness
        .api
        .player_state()
        .await
        .expect("state")
        .position
        .expect("anchor")
        .ms;
    assert!(paused_at > 0, "the song played before the switch");

    harness
        .api
        .player_command(PlayerCommand::SetVersion {
            version: api::TrackVersion::Video,
        })
        .await
        .expect("switch to the video");
    let state = harness.api.player_state().await.expect("state");
    let track = state.track.expect("the video plays");
    assert_eq!(track.key, "ytm-song:a-video");
    assert_eq!(track.version(), Some(api::TrackVersion::Video));
    assert_eq!(
        track.counterpart.as_ref().map(|other| other.key.as_str()),
        Some("ytm-song:a")
    );
    // Paused, the video waits at the same note: a second later, past its intro.
    assert_eq!(state.position.expect("anchor").ms, paused_at + 1_000);
    assert!(!state.position.unwrap().playing);
    assert_eq!(state.queue.length, 2);
    assert_eq!(queue_titles(&harness.api).await, ["ytm-song:a", "track-1"]);
    let snapshot = harness.api.queue_snapshot().await.expect("snapshot");
    assert_eq!(snapshot.items[0].key, "ytm-song:a-video");
    assert_eq!(snapshot.items[1].key, "track-1");

    harness
        .api
        .player_command(PlayerCommand::Play)
        .await
        .expect("play");
    // The load commits before its seek lands, so wait for the resumed place
    // rather than reading the first committed state.
    let state = wait_state(&harness.api, "video resumed at the song's place", |state| {
        state.phase == ApiPhase::Playing
            && matches!(state.intent, Intent::Committed { .. })
            && state
                .position
                .is_some_and(|anchor| anchor.ms >= paused_at + 1_000)
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|t| t.key.as_str()),
        Some("ytm-song:a-video")
    );

    // Playing, the song comes back where the video stood, less the intro.
    for _ in 0..20 {
        harness.sink.pull(2048);
    }
    let before = harness
        .api
        .player_state()
        .await
        .expect("state")
        .position
        .expect("anchor");
    harness
        .api
        .player_command(PlayerCommand::SetVersion {
            version: api::TrackVersion::Song,
        })
        .await
        .expect("switch back");
    let state = wait_state(&harness.api, "the song playing again", |state| {
        state.track.as_ref().is_some_and(|t| t.key == "ytm-song:a")
            && state.phase == ApiPhase::Playing
            && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    let resumed = state.position.expect("anchor").ms;
    assert!(
        resumed + 1_000 >= before.ms && resumed <= 6_000,
        "song resumed at {resumed}ms after the video stood at {}ms",
        before.ms
    );
    assert_eq!(state.queue.length, 2);
    assert_eq!(state.queue.index, Some(0));

    let rev = state.rev;
    harness
        .api
        .player_command(PlayerCommand::SetVersion {
            version: api::TrackVersion::Song,
        })
        .await
        .expect("a no-op");
    assert_eq!(
        harness.api.player_state().await.unwrap().track.unwrap().key,
        "ytm-song:a"
    );
    assert!(harness.api.player_state().await.unwrap().rev >= rev);
}

#[tokio::test]
async fn skipping_explicit_tracks_leaves_them_out_of_a_new_queue() {
    let harness = harness(|config| config.playback.skip_explicit = true);
    let mut request = replace(&["track-0", "explicit-1", "track-2"]);
    request.start_index = Some(1);
    harness.api.set_queue(request).await.expect("set queue");
    assert_eq!(queue_titles(&harness.api).await, ["track-0", "track-2"]);
    let state = wait_committed(&harness.api).await;
    assert_eq!(
        state.track.map(|track| track.title),
        Some("track-2".to_string()),
        "a start on an explicit track moves to the next clean one"
    );

    harness
        .api
        .set_queue(enqueue(QueueMode::Append, &["explicit-3", "track-4"]))
        .await
        .expect("append");
    assert_eq!(
        queue_titles(&harness.api).await,
        ["track-0", "track-2", "track-4"]
    );

    let refused = harness
        .api
        .set_queue(replace(&["explicit-5"]))
        .await
        .expect_err("a queue of only explicit tracks");
    assert_eq!(refused.code, ErrorCode::InvalidInput);
    assert_eq!(
        queue_titles(&harness.api).await.len(),
        3,
        "the queue is untouched"
    );
}

#[tokio::test]
async fn skipping_explicit_tracks_steps_over_ones_already_queued() {
    let PlaybackSettingsHarness {
        harness, session, ..
    } = autoplay_harness(|_| {}).await;
    harness
        .api
        .set_queue(replace(&["short-0", "short-explicit-1", "short-2"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    let mut config = session.settings_watch().borrow().clone();
    config.playback.skip_explicit = true;
    session.set_settings(
        config,
        vec![config::SettingKey::Playback(
            config::PlaybackKey::SkipExplicit,
        )],
        1,
    );

    let state = drive_until(&harness, "the track after the explicit one", |state| {
        state.queue.index != Some(0) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    assert_eq!(state.queue.index, Some(2));
    assert_eq!(
        state.track.map(|track| track.title),
        Some("short-2".to_string())
    );
    assert_eq!(
        queue_titles(&harness.api).await.len(),
        3,
        "the queue keeps it"
    );
}

#[tokio::test]
async fn a_queue_built_from_a_container_remembers_it() {
    let harness = harness(|_| {});
    let containers = [
        album("a"),
        QueueContext::Artist {
            artist: "UC-x".into(),
        },
        QueueContext::Genre { name: "g".into() },
        playlist("p"),
        QueueContext::Filter {
            filter: api::TrackFilter {
                favorite: Some(true),
                ..Default::default()
            },
        },
        QueueContext::Radio {
            station_id: "s".into(),
            stream_id: "st".into(),
        },
        QueueContext::TrackRadio { key: "k".into() },
        QueueContext::PlaylistRadio { id: "p".into() },
    ];
    for context in containers {
        harness
            .api
            .set_queue(from_context(QueueMode::Replace, context.clone()))
            .await
            .expect("set queue");
        assert_eq!(origin_of(&harness.api).await, Some(context.clone()));
        let snapshot = harness.api.queue_snapshot().await.expect("snapshot");
        assert_eq!(snapshot.context, Some(context));
    }
}

#[tokio::test]
async fn a_raw_track_queue_has_no_origin_and_replaces_one() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["t-0", "t-1"]))
        .await
        .expect("set queue");
    assert_eq!(origin_of(&harness.api).await, None);

    harness
        .api
        .set_queue(from_context(QueueMode::Replace, album("a")))
        .await
        .expect("set queue");
    assert_eq!(origin_of(&harness.api).await, Some(album("a")));

    harness
        .api
        .set_queue(replace(&["t-0"]))
        .await
        .expect("set queue");
    assert_eq!(origin_of(&harness.api).await, None);
    let snapshot = harness.api.queue_snapshot().await.expect("snapshot");
    assert_eq!(snapshot.context, None);
}

#[tokio::test]
async fn queue_edits_keep_the_origin() {
    let harness = harness(|_| {});
    let api = &harness.api;
    api.set_queue(from_context(QueueMode::Replace, album("a")))
        .await
        .expect("set queue");

    api.set_queue(enqueue(QueueMode::Append, &["x"]))
        .await
        .expect("append");
    api.set_queue(from_context(QueueMode::Append, album("b")))
        .await
        .expect("append another container");
    api.set_queue(from_context(QueueMode::PlayNext, playlist("p")))
        .await
        .expect("play next");
    assert_eq!(origin_of(api).await, Some(album("a")));

    for edit in [
        QueueEdit::Insert {
            index: 1,
            keys: vec!["i".into()],
        },
        QueueEdit::Move { from: 4, to: 5 },
        QueueEdit::Remove { index: 6 },
        QueueEdit::Jump { index: 2 },
        QueueEdit::JumpPhysical { index: 1 },
    ] {
        api.queue_edit(edit.clone()).await.expect("edit");
        assert_eq!(origin_of(api).await, Some(album("a")), "{edit:?}");
    }
    api.player_command(PlayerCommand::SetMode {
        shuffle: Some(true),
        loop_mode: Some(LoopMode::Queue),
    })
    .await
    .expect("mode");
    assert_eq!(origin_of(api).await, Some(album("a")));
    let snapshot = api.queue_snapshot().await.expect("snapshot");
    assert_eq!(snapshot.context, Some(album("a")));
}

/// Adding to a queue is an edit, so only a queue with nothing in it becomes what was added.
#[tokio::test]
async fn adding_to_an_empty_queue_adopts_its_origin() {
    let harness = harness(|_| {});
    let api = &harness.api;
    api.set_queue(from_context(QueueMode::Append, album("empty")))
        .await
        .expect("append nothing");
    api.set_queue(enqueue(QueueMode::Append, &["x"]))
        .await
        .expect("append raw");
    assert_eq!(origin_of(api).await, None, "a raw list names no container");

    api.set_queue(replace(&[])).await.expect("clear");
    api.set_queue(from_context(QueueMode::Append, album("a")))
        .await
        .expect("append");
    assert_eq!(origin_of(api).await, Some(album("a")));

    api.set_queue(replace(&[])).await.expect("clear");
    api.set_queue(from_context(QueueMode::PlayNext, playlist("p")))
        .await
        .expect("play next");
    assert_eq!(origin_of(api).await, Some(playlist("p")));
}

#[tokio::test]
async fn emptying_the_queue_drops_the_origin() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(from_context(QueueMode::Replace, album("a")))
        .await
        .expect("set queue");

    harness
        .api
        .set_queue(from_context(QueueMode::Replace, album("empty")))
        .await
        .expect("replace with a container with nothing in it");
    assert_eq!(harness.api.player_state().await.unwrap().queue.length, 0);
    assert_eq!(origin_of(&harness.api).await, None);
}

#[tokio::test]
async fn the_origin_is_saved_with_the_queue() {
    let store = Arc::new(MemoryStore::default());
    let player = Player::try_with_sink(Box::new(FakeSink(FakeSinkHandle::default())))
        .expect("headless player starts");
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        PlaybackServices {
            queue_store: Some(store.clone()),
            ..Default::default()
        },
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    let api = LocalApi::new(session.clone());
    let last_saved = || {
        let saved = store.saved.lock().expect("store lock");
        saved.last().expect("a snapshot").1.origin.clone()
    };

    api.set_queue(from_context(QueueMode::Replace, playlist("p")))
        .await
        .expect("set queue");
    session.persist_now().await;
    assert_eq!(
        last_saved().as_deref().and_then(origin::decode),
        Some(playlist("p"))
    );

    api.set_queue(replace(&["t-0"])).await.expect("set queue");
    session.persist_now().await;
    assert_eq!(last_saved(), None);
}

#[tokio::test]
async fn a_restored_queue_remembers_where_it_came_from() {
    let harness = harness(|_| {});
    let snapshot = |origin: Option<String>, keys: &[&str]| db::QueueSnapshot {
        version: 1,
        queue: keys
            .iter()
            .map(|key| test_track(&(*key).to_string()))
            .collect(),
        origin,
        ..Default::default()
    };
    let stored = origin::encode(&album("a"));
    assert!(stored.is_some());

    let restore = |snapshot| harness.api.session.restore_queue(snapshot);
    restore(snapshot(stored.clone(), &["a-0", "a-1"]))
        .await
        .expect("restore");
    assert_eq!(origin_of(&harness.api).await, Some(album("a")));
    let snapshot_now = harness.api.queue_snapshot().await.expect("snapshot");
    assert_eq!(snapshot_now.context, Some(album("a")));

    restore(snapshot(Some("not an origin".into()), &["a-0", "a-1"]))
        .await
        .expect("restore");
    assert_eq!(
        origin_of(&harness.api).await,
        None,
        "an unreadable origin is dropped"
    );
    assert_eq!(harness.api.player_state().await.unwrap().queue.length, 2);

    restore(snapshot(stored, &[])).await.expect("restore");
    assert_eq!(
        origin_of(&harness.api).await,
        None,
        "an empty queue has no origin"
    );
}

#[tokio::test]
async fn clear_upcoming_drops_only_what_follows_the_current_track() {
    let harness = plain_harness(&TEN, 3).await;
    let mut events = harness.api.session.subscribe();

    harness
        .api
        .queue_edit(QueueEdit::ClearUpcoming)
        .await
        .expect("clear upcoming");

    let (titles, position) = titles_and_position(&harness.api).await;
    assert_eq!(titles, vec!["track-0", "track-1", "track-2", "track-3"]);
    assert_eq!(position, Some(3));
    assert_eq!(queue_changes(&mut events), 1, "one edit, one QueueChanged");

    harness
        .api
        .queue_edit(QueueEdit::Jump { index: 1 })
        .await
        .expect("history survives the edit");
}

#[tokio::test]
async fn clear_upcoming_under_shuffle_keeps_the_played_order_and_the_unshuffled_queue() {
    let harness = shuffled_harness().await;
    harness
        .api
        .queue_edit(QueueEdit::Jump { index: 3 })
        .await
        .expect("jump");
    let before = harness.api.queue_snapshot().await.expect("snapshot");
    let mut events = harness.api.session.subscribe();

    harness
        .api
        .queue_edit(QueueEdit::ClearUpcoming)
        .await
        .expect("clear upcoming");

    let after = harness.api.queue_snapshot().await.expect("snapshot");
    let titles = |snapshot: &api::QueueSnapshot| -> Vec<String> {
        snapshot.items.iter().map(|t| t.title.clone()).collect()
    };
    assert_eq!(titles(&after), titles(&before)[..4].to_vec());
    assert_eq!(after.position, Some(3));
    assert!(after.shuffle);
    let mut permutation = after.shuffle_order.clone();
    permutation.sort_unstable();
    assert_eq!(
        permutation,
        vec![0, 1, 2, 3],
        "a permutation of what is left"
    );
    assert_eq!(queue_changes(&mut events), 1);

    shuffle_off(&harness.api).await;
    let (unshuffled, position) = titles_and_position(&harness.api).await;
    let mut expected = titles(&after);
    expected.sort();
    assert_eq!(
        unshuffled, expected,
        "survivors keep their unshuffled order"
    );
    assert_eq!(
        unshuffled[position.expect("position") as usize],
        titles(&after)[3]
    );
}

#[tokio::test]
async fn clear_upcoming_with_nothing_upcoming_is_a_quiet_no_op() {
    let harness = plain_harness(&["track-0", "track-1"], 1).await;
    let mut events = harness.api.session.subscribe();

    harness
        .api
        .queue_edit(QueueEdit::ClearUpcoming)
        .await
        .expect("nothing to clear is not an error");

    assert_eq!(queue_changes(&mut events), 0);
    assert_eq!(
        titles_and_position(&harness.api).await,
        (vec!["track-0".to_string(), "track-1".to_string()], Some(1))
    );

    let empty = self::harness(|_| {});
    empty
        .api
        .queue_edit(QueueEdit::ClearUpcoming)
        .await
        .expect("an empty queue has nothing upcoming");
    assert_eq!(titles_and_position(&empty.api).await, (Vec::new(), None));
}

#[tokio::test]
async fn replace_upcoming_swaps_the_tail_in_the_order_given() {
    let harness = plain_harness(&TEN, 2).await;
    let mut events = harness.api.session.subscribe();

    harness
        .api
        .queue_edit(QueueEdit::ReplaceUpcoming {
            keys: vec!["new-b".into(), "new-a".into()],
        })
        .await
        .expect("replace upcoming");

    let (titles, position) = titles_and_position(&harness.api).await;
    assert_eq!(
        titles,
        vec!["track-0", "track-1", "track-2", "new-b", "new-a"]
    );
    assert_eq!(position, Some(2));
    assert_eq!(queue_changes(&mut events), 1);
}

#[tokio::test]
async fn replace_upcoming_under_shuffle_plays_the_new_tracks_in_the_order_given() {
    let harness = shuffled_harness().await;
    harness
        .api
        .queue_edit(QueueEdit::Jump { index: 2 })
        .await
        .expect("jump");
    let before = harness.api.queue_snapshot().await.expect("snapshot");
    let mut events = harness.api.session.subscribe();

    harness
        .api
        .queue_edit(QueueEdit::ReplaceUpcoming {
            keys: vec!["new-b".into(), "new-a".into(), "new-c".into()],
        })
        .await
        .expect("replace upcoming");

    let (titles, position) = titles_and_position(&harness.api).await;
    let mut expected: Vec<String> = before.items[..3].iter().map(|t| t.title.clone()).collect();
    expected.extend(["new-b", "new-a", "new-c"].map(String::from));
    assert_eq!(titles, expected);
    assert_eq!(position, Some(2));
    assert_eq!(queue_changes(&mut events), 1);

    let snapshot = harness.api.queue_snapshot().await.expect("snapshot");
    let mut permutation = snapshot.shuffle_order.clone();
    permutation.sort_unstable();
    assert_eq!(permutation, (0..6).collect::<Vec<u32>>());

    shuffle_off(&harness.api).await;
    let (unshuffled, _) = titles_and_position(&harness.api).await;
    let mut kept: Vec<String> = before.items[..3].iter().map(|t| t.title.clone()).collect();
    kept.sort();
    kept.extend(["new-b", "new-a", "new-c"].map(String::from));
    assert_eq!(
        unshuffled, kept,
        "new tracks join the unshuffled queue at its end"
    );
}

#[tokio::test]
async fn replace_upcoming_with_no_keys_clears_and_with_nothing_upcoming_appends() {
    let harness = plain_harness(&["track-0", "track-1", "track-2"], 0).await;

    harness
        .api
        .queue_edit(QueueEdit::ReplaceUpcoming { keys: Vec::new() })
        .await
        .expect("empty replacement clears");
    assert_eq!(
        titles_and_position(&harness.api).await,
        (vec!["track-0".to_string()], Some(0))
    );
    let mut events = harness.api.session.subscribe();

    harness
        .api
        .queue_edit(QueueEdit::ReplaceUpcoming { keys: Vec::new() })
        .await
        .expect("nothing to clear");
    assert_eq!(queue_changes(&mut events), 0);

    harness
        .api
        .queue_edit(QueueEdit::ReplaceUpcoming {
            keys: vec!["next".into()],
        })
        .await
        .expect("nothing to replace, so the tracks are appended");
    assert_eq!(
        titles_and_position(&harness.api).await,
        (vec!["track-0".to_string(), "next".to_string()], Some(0))
    );
    assert_eq!(queue_changes(&mut events), 1);
}

#[tokio::test]
async fn shuffle_upcoming_reorders_only_what_follows_the_current_track() {
    let keys: Vec<String> = (0..20).map(|n| format!("track-{n}")).collect();
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    let harness = plain_harness(&keys, 4).await;
    let mut events = harness.api.session.subscribe();

    harness
        .api
        .queue_edit(QueueEdit::ShuffleUpcoming)
        .await
        .expect("shuffle upcoming");

    let (titles, position) = titles_and_position(&harness.api).await;
    assert_eq!(position, Some(4));
    assert_eq!(titles[..5], keys[..5], "history and current are untouched");
    assert_ne!(titles[5..], keys[5..], "the upcoming order changed");
    let mut rest = titles[5..].to_vec();
    rest.sort_by_key(|title| title[6..].parse::<u32>().expect("track number"));
    assert_eq!(rest, keys[5..], "the same tracks, reordered");
    assert_eq!(queue_changes(&mut events), 1);
}

#[tokio::test]
async fn shuffle_upcoming_under_shuffle_leaves_the_unshuffled_queue_alone() {
    let harness = shuffled_harness().await;
    harness
        .api
        .queue_edit(QueueEdit::Jump { index: 1 })
        .await
        .expect("jump");
    let before = harness.api.queue_snapshot().await.expect("snapshot");
    let titles = |snapshot: &api::QueueSnapshot| -> Vec<String> {
        snapshot.items.iter().map(|t| t.title.clone()).collect()
    };
    let mut events = harness.api.session.subscribe();

    let mut changed = false;
    for _ in 0..5 {
        harness
            .api
            .queue_edit(QueueEdit::ShuffleUpcoming)
            .await
            .expect("shuffle upcoming");
        let after = harness.api.queue_snapshot().await.expect("snapshot");
        assert_eq!(titles(&after)[..2], titles(&before)[..2]);
        assert_eq!(after.position, Some(1));
        let mut rest = titles(&after)[2..].to_vec();
        rest.sort();
        let mut expected = titles(&before)[2..].to_vec();
        expected.sort();
        assert_eq!(rest, expected);
        for (position, physical) in after.shuffle_order.iter().enumerate() {
            assert_eq!(after.items[position].title, format!("track-{physical}"));
        }
        changed |= titles(&after) != titles(&before);
    }
    assert!(changed, "five shuffles of six tracks never moved anything");
    assert_eq!(queue_changes(&mut events), 5, "one QueueChanged per edit");

    shuffle_off(&harness.api).await;
    let (unshuffled, _) = titles_and_position(&harness.api).await;
    assert_eq!(
        unshuffled,
        (0..8).map(|n| format!("track-{n}")).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn shuffle_upcoming_with_fewer_than_two_upcoming_is_a_quiet_no_op() {
    let harness = plain_harness(&["track-0", "track-1", "track-2"], 1).await;
    let mut events = harness.api.session.subscribe();

    harness
        .api
        .queue_edit(QueueEdit::ShuffleUpcoming)
        .await
        .expect("one upcoming track has nothing to shuffle against");
    harness
        .api
        .queue_edit(QueueEdit::Jump { index: 2 })
        .await
        .expect("jump");
    let jumped = queue_changes(&mut events);
    harness
        .api
        .queue_edit(QueueEdit::ShuffleUpcoming)
        .await
        .expect("empty upcoming");

    assert_eq!(jumped, 1, "only the jump announced anything");
    assert_eq!(queue_changes(&mut events), 0);
    assert_eq!(
        queue_titles(&harness.api).await,
        vec!["track-0", "track-1", "track-2"]
    );

    let empty = self::harness(|_| {});
    empty
        .api
        .queue_edit(QueueEdit::ShuffleUpcoming)
        .await
        .expect("an empty queue has nothing upcoming");
}

#[tokio::test]
async fn the_song_after_this_one_in_shuffled_play_order_is_fetched_ahead() {
    let fetcher = Arc::new(AskedFor::default());
    let (harness, offline, _dir) = cached_harness(fetcher.clone()).await;
    let keys = ["ytm-a", "ytm-b", "ytm-c", "ytm-d", "ytm-e", "ytm-f"];
    harness
        .api
        .set_queue(SetQueueRequest {
            shuffle: Some(true),
            ..replace(&keys)
        })
        .await
        .expect("queue");
    wait_committed(&harness.api).await;
    let snapshot = harness.api.queue_snapshot().await.expect("snapshot");
    assert!(snapshot.shuffle);
    let position = snapshot.position.expect("a position") as usize;
    let next = snapshot.items[position + 1].key.clone();

    let changed = offline.cache().changed();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !offline.cache().contains(&next) {
            changed.notified().await;
        }
    })
    .await
    .expect("the next song is kept");

    assert_eq!(
        *fetcher.0.lock().expect("asked"),
        std::slice::from_ref(&next)
    );
    let current = &snapshot.items[position].key;
    assert!(
        !offline.cache().contains(current),
        "nothing fetched it twice"
    );
    let rows = harness.api.queue_snapshot().await.expect("snapshot");
    assert!(rows.items[position + 1].cached, "its row says so");
}

#[tokio::test]
async fn offline_mode_queues_only_what_plays_offline_and_refuses_the_rest() {
    let (harness, offline, _dir) = cached_harness(Arc::new(AskedFor::default())).await;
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
            ..replace(&["ytm-gone", "ytm-kept", "/music/file.flac", "ytm-lost"])
        })
        .await
        .expect("queue");
    let queued: Vec<String> = harness
        .api
        .queue_snapshot()
        .await
        .expect("snapshot")
        .items
        .into_iter()
        .map(|row| row.key)
        .collect();
    assert_eq!(queued, ["ytm-kept", "/music/file.flac"]);

    let refused = harness
        .api
        .set_queue(replace(&["ytm-gone", "ytm-lost"]))
        .await
        .expect_err("nothing plays offline");
    assert_eq!(refused.reason, Some(api::ErrorReason::OfflineMode));
    assert_eq!(refused.code, ErrorCode::SourceUnreachable);

    offline.set_offline_mode(false);
    harness
        .api
        .set_queue(replace(&["ytm-gone", "ytm-lost"]))
        .await
        .expect("online again, everything queues");
}

#[tokio::test]
async fn offline_mode_refuses_a_jump_to_a_queued_song_without_a_copy() {
    let (harness, offline, _dir) = cached_harness(Arc::new(Unreachable)).await;
    harness
        .api
        .set_queue(replace(&["/music/first.flac", "ytm-gone"]))
        .await
        .expect("queued while online");
    wait_committed(&harness.api).await;
    offline.set_offline_mode(true);
    let before = harness.api.queue_snapshot().await.expect("snapshot");

    for edit in [
        QueueEdit::Jump { index: 1 },
        QueueEdit::JumpPhysical { index: 1 },
    ] {
        let refused = harness
            .api
            .queue_edit(edit.clone())
            .await
            .expect_err("the song has no copy");
        assert_eq!(
            refused.reason,
            Some(api::ErrorReason::OfflineMode),
            "{edit:?}"
        );
    }

    let after = harness.api.queue_snapshot().await.expect("snapshot");
    assert_eq!(after.position, before.position, "the pointer stays");
    assert_eq!(harness.api.player_state().await.expect("state").error, None);
}

#[tokio::test]
async fn offline_mode_steps_over_queued_songs_without_a_copy() {
    // A fetch that never lands, so no prefetch gives the skipped song a copy.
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
    harness
        .api
        .set_queue(replace(&["/music/first.flac", "ytm-gone", "ytm-kept"]))
        .await
        .expect("queue");
    wait_committed(&harness.api).await;
    offline.set_offline_mode(true);

    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");

    let state = wait_state(&harness.api, "the cached song", |state| {
        state
            .track
            .as_ref()
            .is_some_and(|track| track.key == "ytm-kept")
    })
    .await;
    assert_eq!(state.queue.index, Some(2), "ytm-gone was stepped over");
}

#[tokio::test]
async fn undo_puts_back_the_replaced_queue_where_it_was() {
    let mut harness = harness(|_| {});
    let api = &harness.api;
    api.set_queue(from_context(QueueMode::Replace, album("long")))
        .await
        .expect("replace");
    wait_committed(api).await;
    api.queue_edit(QueueEdit::Jump { index: 1 })
        .await
        .expect("jump");
    wait_state(api, "the jumped-to track", |state| {
        state.queue.index == Some(1)
            && state.phase == ApiPhase::Playing
            && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    api.player_command(PlayerCommand::Seek { position_ms: 3_000 })
        .await
        .expect("seek");
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(event) = harness.engine_events.recv().await {
            if matches!(event, EngineEvent::Position { position, .. } if position >= Duration::from_secs(3)) {
                return;
            }
        }
        panic!("engine events closed before the seek");
    })
    .await
    .expect("seek landed on the engine");
    api.player_command(PlayerCommand::Pause)
        .await
        .expect("pause");
    let before = queue_keys(api).await;

    api.set_queue(replace(&["t-0"])).await.expect("replace");
    assert_ne!(queue_keys(api).await, before);
    api.queue_edit(QueueEdit::UndoReplace).await.expect("undo");

    let snapshot = api.queue_snapshot().await.expect("snapshot");
    assert_eq!(
        snapshot
            .items
            .iter()
            .map(|item| item.key.clone())
            .collect::<Vec<_>>(),
        before
    );
    assert_eq!(snapshot.position, Some(1));
    assert_eq!(snapshot.context, Some(album("long")));
    let anchor = api
        .player_state()
        .await
        .expect("state")
        .position
        .expect("anchor");
    assert!(
        anchor.ms.abs_diff(3_000) < 1_000,
        "restored at {}ms",
        anchor.ms
    );
}

#[tokio::test]
async fn undo_resumes_playing_when_the_replaced_queue_was_playing() {
    let harness = harness(|_| {});
    let api = &harness.api;
    api.set_queue(replace(&["long-0", "long-1"]))
        .await
        .expect("replace");
    wait_committed(api).await;
    let playing = api.player_state().await.expect("state").track;

    api.set_queue(replace(&["long-2"])).await.expect("replace");
    wait_committed(api).await;
    api.queue_edit(QueueEdit::UndoReplace).await.expect("undo");

    let state = wait_committed(api).await;
    assert_eq!(state.phase, ApiPhase::Playing);
    assert_eq!(
        state.track.map(|track| track.key),
        playing.map(|track| track.key)
    );
}

#[tokio::test]
async fn undo_with_nothing_held_is_not_found() {
    let harness = harness(|_| {});
    let api = &harness.api;
    let error = api
        .queue_edit(QueueEdit::UndoReplace)
        .await
        .expect_err("nothing held");
    assert_eq!(error.code, ErrorCode::NotFound);

    api.set_queue(replace(&["t-0"])).await.expect("replace");
    api.set_queue(replace(&["t-1"])).await.expect("replace");
    api.queue_edit(QueueEdit::UndoReplace).await.expect("undo");
    let error = api
        .queue_edit(QueueEdit::UndoReplace)
        .await
        .expect_err("already put back");
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn replacing_an_empty_queue_holds_nothing() {
    let harness = harness(|_| {});
    let api = &harness.api;
    api.set_queue(replace(&["t-0"])).await.expect("replace");
    let error = api
        .queue_edit(QueueEdit::UndoReplace)
        .await
        .expect_err("the first replace threw nothing away");
    assert_eq!(error.code, ErrorCode::NotFound);
}

#[tokio::test]
async fn adding_to_a_queue_keeps_the_held_one() {
    let harness = harness(|_| {});
    let api = &harness.api;
    api.set_queue(replace(&["a-0", "a-1"]))
        .await
        .expect("replace");
    let a = queue_keys(api).await;
    api.set_queue(replace(&["b-0"])).await.expect("replace");
    api.set_queue(enqueue(QueueMode::Append, &["x"]))
        .await
        .expect("append");

    api.queue_edit(QueueEdit::UndoReplace).await.expect("undo");
    assert_eq!(queue_keys(api).await, a);
}

#[tokio::test]
async fn a_refused_replace_keeps_the_held_queue() {
    let harness = harness(|config| config.playback.skip_explicit = true);
    let api = &harness.api;
    api.set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("replace");
    let a = queue_keys(api).await;
    api.set_queue(replace(&["track-2"])).await.expect("replace");
    api.set_queue(replace(&["explicit-5"]))
        .await
        .expect_err("a queue of only explicit tracks");

    api.queue_edit(QueueEdit::UndoReplace).await.expect("undo");
    assert_eq!(queue_keys(api).await, a);
}
