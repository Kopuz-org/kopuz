//! Saving and restoring the queue and the playback state.

use super::*;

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

/// Cannot read one source's queue, as a damaged or locked database would.
struct UnreadableStore {
    inner: MemoryStore,
    unreadable: config::Source,
}

#[async_trait::async_trait]
impl crate::persistence::QueueStore for UnreadableStore {
    async fn load(&self, source: &config::Source) -> Result<db::QueueSnapshot, db::DbError> {
        if *source == self.unreadable {
            return Err(db::DbError::Backend("unreadable".into()));
        }
        self.inner.load(source).await
    }

    async fn save(&self, source: &config::Source, snapshot: db::QueueSnapshot) {
        self.inner.save(source, snapshot).await;
    }

    async fn forget(&self, source: &config::Source) {
        self.inner.forget(source).await;
    }

    async fn synced_remote(&self, source: &config::Source) -> Option<String> {
        self.inner.synced_remote(source).await
    }

    async fn set_synced_remote(&self, source: &config::Source, fingerprint: &str) {
        self.inner.set_synced_remote(source, fingerprint).await;
    }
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

/// A session spawned the way boot spawns it, from the playback state the database holds.
async fn session_from_database(database: &db::Db) -> SessionHandle {
    let (volume, muted) = database.playback_state().await.expect("playback state");
    let player = Player::try_with_sink(Box::new(FakeSink(FakeSinkHandle::default())))
        .expect("headless player starts");
    SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        PlaybackServices {
            volume,
            muted,
            ..Default::default()
        },
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    )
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
