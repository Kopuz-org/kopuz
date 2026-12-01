//! Radio queues: their seed, their top ups and a restart.

use super::*;

#[tokio::test]
async fn radio_metadata_updates_the_displayed_track() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["radio:station:stream"]))
        .await
        .expect("set queue");
    let state = wait_state(&harness.api, "radio committed", |state| {
        matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    let token = match state.intent {
        Intent::Committed { token } => token,
        _ => unreachable!(),
    };

    harness
        .api
        .session
        .cmd_tx
        .send(SessionCmd::RadioMetadata {
            token,
            title: "Song Title".into(),
            artist: Some("Some Artist".into()),
        })
        .expect("send metadata");
    let state = wait_state(&harness.api, "metadata applied", |state| {
        state
            .track
            .as_ref()
            .is_some_and(|t| t.title == "Song Title")
    })
    .await;
    let track = state.track.expect("track");
    assert_eq!(track.artist, "Some Artist");
    assert_eq!(track.kind, TrackKind::Radio);

    harness
        .api
        .session
        .cmd_tx
        .send(SessionCmd::RadioMetadata {
            token: token + 999,
            title: "Stale".into(),
            artist: None,
        })
        .expect("send stale");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let state = harness.api.player_state().await.expect("state");
    assert_eq!(
        state.track.as_ref().map(|t| t.title.as_str()),
        Some("Song Title")
    );
}

/// A source whose radio pages by cursor: `p1` and `p2` add tracks, and `p2`
/// hands back `p1` again, the loop a source echoing its token makes.
#[derive(Default)]
struct RadioLibrary {
    asked: Mutex<Vec<String>>,
    gate: Option<tokio::sync::Semaphore>,
}

impl RadioLibrary {
    fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("asked lock").clone()
    }
}

fn radio_tracks(keys: &[&str]) -> Vec<Track> {
    keys.iter()
        .map(|key| test_track(&(*key).to_string()))
        .collect()
}

#[async_trait::async_trait]
impl QueueMaterializer for RadioLibrary {
    async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
        StubLibrary.materialize(context).await
    }

    async fn materialize_queue(&self, context: &QueueContext) -> Result<RadioPage, ApiError> {
        match context {
            QueueContext::TrackRadio { key } => Ok(RadioPage {
                tracks: radio_tracks(&[key, "r1", "r2", "r3", "r4", "r5"]),
                more: Some("p1".into()),
                basis: None,
            }),
            other => Ok(RadioPage::last(self.materialize(other).await?)),
        }
    }

    async fn more_radio(&self, cursor: &str) -> Result<RadioPage, ApiError> {
        self.asked
            .lock()
            .expect("asked lock")
            .push(cursor.to_string());
        if let Some(gate) = &self.gate {
            gate.acquire().await.expect("gate open").forget();
        }
        Ok(match cursor {
            "p1" => RadioPage {
                tracks: radio_tracks(&["r6", "r3", "r7", "r8", "r9", "r10"]),
                more: Some("p2".into()),
                basis: None,
            },
            "p2" => RadioPage {
                tracks: radio_tracks(&["r11", "r12", "r13"]),
                more: Some("p1".into()),
                basis: None,
            },
            _ => RadioPage::default(),
        })
    }
}

fn radio_harness(library: Arc<RadioLibrary>) -> Harness {
    let sink = FakeSinkHandle::default();
    let player = Player::try_with_sink(Box::new(FakeSink(sink.clone()))).unwrap();
    let engine_events = player.subscribe();
    let mut services = PlaybackServices::default();
    services.settings.playback.crossfade_seconds = 0;
    let session = SessionHandle::spawn_with_factory(
        library,
        player,
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    Harness {
        api: LocalApi::new(session),
        sink,
        engine_events,
    }
}

fn track_radio(key: &str) -> SetQueueRequest {
    SetQueueRequest {
        mode: QueueMode::Replace,
        context: QueueContext::TrackRadio { key: key.into() },
        start_index: Some(0),
        shuffle: None,
    }
}

async fn queue_keys(api: &LocalApi) -> Vec<String> {
    let snapshot = api.queue_snapshot().await.expect("queue snapshot");
    snapshot.items.into_iter().map(|track| track.key).collect()
}

#[tokio::test]
async fn a_radio_from_the_playing_song_keeps_playing_it() {
    let harness = radio_harness(Arc::new(RadioLibrary::default()));
    harness.api.set_queue(replace(&["seed"])).await.unwrap();
    let before = wait_committed(&harness.api).await;

    harness.api.set_queue(track_radio("seed")).await.unwrap();
    let after = harness.api.player_state().await.expect("player state");
    assert_eq!(after.intent, before.intent, "the song was not loaded again");
    assert_eq!(after.queue.index, Some(0));
    assert_eq!(after.queue.length, 6);
    assert_eq!(
        queue_keys(&harness.api).await,
        ["seed", "r1", "r2", "r3", "r4", "r5"]
    );
}

#[tokio::test]
async fn a_radio_from_another_song_starts_its_seed() {
    let harness = radio_harness(Arc::new(RadioLibrary::default()));
    harness.api.set_queue(replace(&["other"])).await.unwrap();
    let before = wait_committed(&harness.api).await;

    harness.api.set_queue(track_radio("seed")).await.unwrap();
    let after = wait_state(&harness.api, "the seed committed", |state| {
        matches!(state.intent, Intent::Committed { .. }) && state.intent != before.intent
    })
    .await;
    assert_eq!(after.track.map(|track| track.key).as_deref(), Some("seed"));
}

#[tokio::test]
async fn a_radio_tops_up_after_a_gapless_switch() {
    let library = Arc::new(RadioLibrary::default());
    let harness = radio_harness(library.clone());
    harness.api.set_queue(track_radio("seed")).await.unwrap();
    wait_committed(&harness.api).await;

    let (state, samples) = record_until(&harness, "radio topped up after switching", 10, |state| {
        state.queue.index == Some(1) && state.queue.length == 11
    })
    .await;

    assert_eq!(state.track.as_ref().unwrap().title, "r1");
    assert!(state.fading.is_none());
    assert_eq!(library.asked(), ["p1"]);
    assert_eq!(longest_inner_silence(&samples), 0);
}

#[tokio::test]
async fn a_radio_tops_up_below_five_and_stops_on_a_repeated_cursor() {
    let library = Arc::new(RadioLibrary::default());
    let harness = radio_harness(library.clone());
    harness.api.set_queue(track_radio("seed")).await.unwrap();
    wait_committed(&harness.api).await;
    assert!(
        library.asked().is_empty(),
        "five tracks follow the seed, so nothing is fetched yet"
    );

    harness
        .api
        .queue_edit(QueueEdit::Jump { index: 1 })
        .await
        .unwrap();
    wait_state(&harness.api, "the first top-up", |state| {
        state.queue.length == 11
    })
    .await;
    assert_eq!(library.asked(), ["p1"]);

    harness
        .api
        .queue_edit(QueueEdit::Jump { index: 8 })
        .await
        .unwrap();
    wait_state(&harness.api, "the second top-up", |state| {
        state.queue.length == 14
    })
    .await;

    harness
        .api
        .queue_edit(QueueEdit::Jump { index: 13 })
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        library.asked(),
        ["p1", "p2"],
        "p2 handed back p1, which was already spent"
    );
    let keys = queue_keys(&harness.api).await;
    let unique: std::collections::HashSet<_> = keys.iter().collect();
    assert_eq!(
        unique.len(),
        keys.len(),
        "no track is queued twice: {keys:?}"
    );
}

#[tokio::test]
async fn a_radio_that_runs_out_plays_on_once_the_top_up_lands() {
    let library = Arc::new(RadioLibrary {
        gate: Some(tokio::sync::Semaphore::new(0)),
        ..Default::default()
    });
    let harness = radio_harness(library.clone());
    harness.api.set_queue(track_radio("seed")).await.unwrap();
    wait_committed(&harness.api).await;
    harness
        .api
        .queue_edit(QueueEdit::Jump { index: 5 })
        .await
        .unwrap();
    wait_committed(&harness.api).await;

    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .unwrap();
    let ended = harness.api.player_state().await.unwrap();
    assert_eq!(
        (
            ended.queue.index,
            ended.queue.length,
            ended.phase == ApiPhase::Playing
        ),
        (Some(5), 6, false),
        "the page is still on its way"
    );

    library.gate.as_ref().unwrap().add_permits(1);
    let state = wait_state(&harness.api, "playback onto the new page", |state| {
        state.queue.index == Some(6) && state.phase == ApiPhase::Playing
    })
    .await;
    assert_eq!(state.queue.length, 11);
}

#[tokio::test]
async fn replacing_a_radio_queue_ends_its_top_ups() {
    let library = Arc::new(RadioLibrary::default());
    let harness = radio_harness(library.clone());
    harness.api.set_queue(track_radio("seed")).await.unwrap();
    wait_committed(&harness.api).await;

    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .unwrap();
    wait_committed(&harness.api).await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    assert!(library.asked().is_empty(), "{:?}", library.asked());
    assert_eq!(harness.api.player_state().await.unwrap().queue.length, 2);
}

#[tokio::test]
async fn a_restored_radio_queue_picks_its_cursor_back_up() {
    let library = Arc::new(RadioLibrary::default());
    let harness = radio_harness(library.clone());
    let snapshot = db::QueueSnapshot {
        version: 1,
        queue: radio_tracks(&["seed", "r1", "r2"]),
        radio_cursor: Some("p1".into()),
        ..Default::default()
    };
    harness.api.session.restore_queue(snapshot).await.unwrap();

    wait_state(&harness.api, "the restored radio's top-up", |state| {
        state.queue.length == 9
    })
    .await;
    assert_eq!(library.asked(), ["p1"]);
}

/// A station a search found is in no registry after a restart, so its row has to bring its own record back.
#[tokio::test]
async fn a_queued_station_survives_a_restart_without_the_registry() {
    use crate::persistence::QueueStore as _;
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("queue.db")).await.expect("db");
    let store = Arc::new(crate::persistence::DbQueueStore::new(database));
    let source = config::Source::default();
    let searched = r#"{"schema_version":"1","id":"searched","name":"Searched FM","description":"","streams":[{"id":"main","name":"MP3","url":"https://radio.example.test/main.mp3"}],"metadata":null}"#;
    let mut queue: Vec<Track> = ["track-0", "radio:searched:main", "radio:gone:main"]
        .iter()
        .map(|key| test_track(&(*key).to_string()))
        .collect();
    for row in &mut queue[1..] {
        row.duration = u64::MAX;
    }
    store
        .save(
            &source,
            db::QueueSnapshot {
                version: 1,
                queue,
                current_queue_index: 1,
                stations: [("radio:searched:main".to_string(), searched.to_string())].into(),
                ..Default::default()
            },
        )
        .await;

    let player = Player::try_with_sink(Box::new(FakeSink(FakeSinkHandle::default())))
        .expect("headless player starts");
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
    let saved = store.load(&source).await.expect("load");
    session.restore_queue(saved).await.expect("restore");

    assert_eq!(queue_titles(&api).await, ["track-0", "radio:searched:main"]);
    let state = api.player_state().await.expect("state");
    assert_eq!(state.queue.index, Some(1));

    session.persist_now().await;
    let resaved = store.load(&source).await.expect("reload");
    assert_eq!(resaved.queue.len(), 2);
    let record: radio::manifest::StationManifest =
        serde_json::from_str(&resaved.stations["radio:searched:main"]).expect("record");
    assert_eq!(record.streams[0].url, "https://radio.example.test/main.mp3");
}
