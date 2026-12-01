//! What a queue that runs out plays next, and explicit tracks left out.

use super::*;

struct PlaybackSettingsHarness {
    harness: Harness,
    session: SessionHandle,
    _dir: tempfile::TempDir,
}

async fn autoplay_harness(
    configure: impl FnOnce(&mut config::Settings),
) -> PlaybackSettingsHarness {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("radio.db")).await.expect("db");
    let sink = FakeSinkHandle::default();
    let player =
        Player::try_with_sink(Box::new(FakeSink(sink.clone()))).expect("headless player starts");
    let mut services = PlaybackServices::default();
    services.settings.playback.crossfade_seconds = 0;
    configure(&mut services.settings);
    services.active_source = Some(Arc::new(RadioSource {
        db: database,
        source: config::Source::default(),
        stream: None,
    }));
    let engine_events = player.subscribe();
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    PlaybackSettingsHarness {
        harness: Harness {
            api: LocalApi::new(session.clone()),
            sink,
            engine_events,
        },
        session,
        _dir: dir,
    }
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
async fn a_run_out_queue_goes_on_as_a_radio_when_autoplay_is_on() {
    let PlaybackSettingsHarness { harness, .. } = autoplay_harness(|config| {
        config.playback.autoplay_radio = true;
        config.playback.skip_explicit = true;
    })
    .await;
    harness
        .api
        .set_queue(replace(&["short-seed"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    let state = drive_until(&harness, "the radio after the seed", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    assert_eq!(
        state.track.map(|track| track.title),
        Some("radio-short-1".to_string())
    );
    assert_eq!(
        queue_titles(&harness.api).await,
        ["short-seed", "radio-short-1", "radio-short-3"],
        "the seed is not queued twice and the explicit pick is skipped"
    );
}

#[tokio::test]
async fn a_run_out_queue_stops_without_autoplay_or_without_track_radio() {
    for (autoplay, with_radio) in [(false, true), (true, false)] {
        let (harness, _keep) = if with_radio {
            let PlaybackSettingsHarness {
                harness,
                session,
                _dir,
            } = autoplay_harness(|config| config.playback.autoplay_radio = autoplay).await;
            (harness, Some((session, _dir)))
        } else {
            (
                harness(|config| config.playback.autoplay_radio = autoplay),
                None,
            )
        };
        harness
            .api
            .set_queue(replace(&["short-seed"]))
            .await
            .expect("set queue");
        wait_committed(&harness.api).await;
        drive_until(&harness, "end-of-queue stop", |state| {
            state.intent == Intent::Stopped && state.phase == ApiPhase::Ended
        })
        .await;
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(
            queue_titles(&harness.api).await,
            ["short-seed"],
            "autoplay {autoplay}, track radio {with_radio}"
        );
    }
}

/// A library with no track radio of its own, where a plugin provides one.
#[derive(Default)]
struct PluginRadioLibrary {
    asked: std::sync::Mutex<Vec<(String, Vec<String>)>>,
}

#[async_trait::async_trait]
impl QueueMaterializer for PluginRadioLibrary {
    async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
        StubLibrary.materialize(context).await
    }

    async fn plugin_radio(&self, seed: &str, recent: &[String]) -> Vec<Track> {
        self.asked
            .lock()
            .expect("asked lock")
            .push((seed.to_string(), recent.to_vec()));
        let picks: Vec<String> = ["short-p1", "short-p2"]
            .into_iter()
            .filter(|key| !recent.iter().any(|seen| seen == key))
            .map(str::to_string)
            .collect();
        StubLibrary
            .materialize(&QueueContext::Tracks { keys: picks })
            .await
            .unwrap_or_default()
    }
}

#[tokio::test]
async fn a_run_out_queue_goes_on_with_what_a_radio_plugin_picks() {
    let library = Arc::new(PluginRadioLibrary::default());
    let sink = FakeSinkHandle::default();
    let player =
        Player::try_with_sink(Box::new(FakeSink(sink.clone()))).expect("headless player starts");
    let engine_events = player.subscribe();
    let mut services = PlaybackServices::default();
    services.settings.playback.crossfade_seconds = 0;
    services.settings.playback.autoplay_radio = true;
    let session = SessionHandle::spawn_with_factory(
        library.clone(),
        player,
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    let harness = Harness {
        api: LocalApi::new(session),
        sink,
        engine_events,
    };
    harness
        .api
        .set_queue(replace(&["short-seed"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    let state = drive_until(&harness, "the plugin's pick after the seed", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    assert_eq!(
        state.track.map(|track| track.title),
        Some("short-p1".to_string()),
        "a source with no track radio still goes on"
    );
    assert_eq!(
        queue_titles(&harness.api).await,
        ["short-seed", "short-p1", "short-p2"]
    );
    let asked = library.asked.lock().expect("asked lock").clone();
    assert_eq!(
        asked.first(),
        Some(&("short-seed".to_string(), vec!["short-seed".to_string()]))
    );
}
