//! Each source keeps its own queue across a switch.

use super::*;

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
