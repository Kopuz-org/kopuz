//! Recents, listen counts and the history they announce.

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

/// Notes which source each listen was credited to.
#[derive(Default)]
struct CreditRecorder {
    listens: Mutex<Vec<Option<String>>>,
}

#[async_trait::async_trait]
impl PlaybackRecorder for CreditRecorder {
    async fn record_recent(&self, _: Option<&server::source::ActiveSource>, _: &Track) {}

    async fn bump_listen_count(&self, source: Option<&server::source::ActiveSource>, _: &Track) {
        self.listens
            .lock()
            .expect("recorder lock")
            .push(source.map(|source| source.source().as_str().to_string()));
    }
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

/// Writes play history slowly, into the same log a listening client writes what it hears.
struct SlowRecorder {
    log: Arc<Mutex<Vec<&'static str>>>,
}

impl SlowRecorder {
    async fn write(&self) {
        tokio::time::sleep(Duration::from_millis(30)).await;
        self.log.lock().expect("log lock").push("written");
    }
}

#[async_trait::async_trait]
impl PlaybackRecorder for SlowRecorder {
    async fn record_recent(&self, _: Option<&server::source::ActiveSource>, _: &Track) {
        self.write().await;
    }

    async fn bump_listen_count(&self, _: Option<&server::source::ActiveSource>, _: &Track) {
        self.write().await;
    }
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
