//! The album or playlist a queue was built from.

use super::*;

fn album(id: &str) -> QueueContext {
    QueueContext::Album { id: id.into() }
}

fn playlist(id: &str) -> QueueContext {
    QueueContext::Playlist { id: id.into() }
}

async fn origin_of(api: &LocalApi) -> Option<QueueContext> {
    api.player_state().await.expect("state").queue.context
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
