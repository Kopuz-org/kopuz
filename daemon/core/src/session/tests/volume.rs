//! Replay gain, volume and mute, on the engine and on an integration.

use super::*;

fn replay_gain_harness(provider: FactoryOverride) -> Harness {
    struct GainLibrary;
    #[async_trait::async_trait]
    impl QueueMaterializer for GainLibrary {
        async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
            let mut tracks = StubLibrary.materialize(context).await?;
            for track in &mut tracks {
                track.album_id = "album".into();
                track.replay_gain = config::ReplayGainInfo {
                    track_gain_db: Some(-6.0),
                    album_gain_db: Some(-12.0),
                    ..Default::default()
                };
            }
            Ok(tracks)
        }
    }
    let sink = FakeSinkHandle::default();
    let player = Player::try_with_sink(Box::new(FakeSink(sink.clone()))).unwrap();
    let engine_events = player.subscribe();
    let mut services = PlaybackServices::default();
    services.settings.playback.crossfade_seconds = 0;
    services.settings.playback.replay_gain.mode = config::ReplayGainMode::Auto;
    let session =
        SessionHandle::spawn_with_factory(Arc::new(GainLibrary), player, services, provider);
    Harness {
        api: LocalApi::new(session),
        sink,
        engine_events,
    }
}

async fn wait_replay_gain(harness: &Harness, db: f32) {
    let expected = (10_000.0 / 32_768.0) * 10.0_f32.powf(db / 20.0);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let peak = harness
            .sink
            .pull(1024)
            .into_iter()
            .fold(0.0_f32, |p, s| p.max(s.abs()));
        if (peak - expected).abs() < expected * 0.01 {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "gain {db} dB: {peak} vs {expected}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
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
async fn muting_silences_output_and_unmuting_restores_the_level() {
    let harness = harness(|_| {});
    harness.api.set_queue(replace(&["a"])).await.unwrap();
    wait_committed(&harness.api).await;
    wait_replay_gain(&harness, 0.0).await;

    harness
        .api
        .player_command(PlayerCommand::SetMuted { muted: true })
        .await
        .unwrap();
    let state = harness.api.player_state().await.unwrap();
    assert!(state.muted);
    assert_eq!(state.volume, 1.0, "muting leaves the level alone");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let peak = harness
            .sink
            .pull(1024)
            .into_iter()
            .fold(0.0_f32, |p, s| p.max(s.abs()));
        if peak < 1e-4 {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "still audible: {peak}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    harness
        .api
        .player_command(PlayerCommand::SetMuted { muted: false })
        .await
        .unwrap();
    let state = harness.api.player_state().await.unwrap();
    assert!(!state.muted);
    wait_replay_gain(&harness, 0.0).await;

    harness
        .api
        .player_command(PlayerCommand::SetMuted { muted: true })
        .await
        .unwrap();
    harness
        .api
        .player_command(PlayerCommand::SetVolume { volume: 0.4 })
        .await
        .unwrap();
    let state = harness.api.player_state().await.unwrap();
    assert!(!state.muted, "a new level unmutes");
    assert_eq!(state.volume, 0.4);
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

/// Whether the sink is being fed sound, polled until it is (or is not) so the engine has time to see the command.
async fn wait_output(harness: &Harness, audible: bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let heard = harness.sink.pull(2048).iter().any(|sample| *sample != 0.0);
        if heard == audible {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the output never became audible={audible}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn muting_silences_the_engine_and_keeps_the_level() {
    let harness = harness_at_volume(0.5, false);
    harness
        .api
        .set_queue(replace(&["track-0"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    wait_output(&harness, true).await;

    harness
        .api
        .player_command(PlayerCommand::SetMuted { muted: true })
        .await
        .expect("mute");
    let state = harness.api.player_state().await.expect("state");
    assert!(state.muted);
    assert_eq!(state.volume, 0.5, "the level to return to is kept");
    assert_eq!(state.phase, ApiPhase::Playing, "muting is not pausing");
    wait_output(&harness, false).await;

    harness
        .api
        .player_command(PlayerCommand::SetMuted { muted: false })
        .await
        .expect("unmute");
    let state = harness.api.player_state().await.expect("state");
    assert!(!state.muted);
    assert_eq!(state.volume, 0.5);
    wait_output(&harness, true).await;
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
