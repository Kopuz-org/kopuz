use super::*;

#[test]
fn failed_reopen_retires_a_paused_track_and_allows_a_later_load() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(2.0);
    load(&engine, 1, factory, duration);
    engine.send(Command::Pause);
    wait_until("paused", || engine.status().phase == Phase::Paused);
    sink.0.lock().unwrap().fail_reopen = true;
    let (factory, duration) = wav_factory(2.0);
    assert!(try_load_with(&engine, 2, factory, duration, Transition::Immediate).is_err());
    assert_eq!(engine.status().phase, Phase::Idle);
    assert!(!engine.status().paused);
    sink.0.lock().unwrap().fail_reopen = false;
    let (factory, duration) = wav_factory(2.0);
    load(&engine, 3, factory, duration);
    wait_until("audio recovered", || {
        sink.pull(512).iter().any(|s| *s != 0.0)
    });
    engine.shutdown();
}

#[test]
fn factory_error_reports_and_keeps_prior_audio() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);

    let (factory, duration) = wav_factory(10.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let broken: SourceFactory = Box::new(|| Err(std::io::Error::other("boom")));
    let result = try_load_with(
        &engine,
        2,
        broken,
        Duration::from_secs(1),
        Transition::Immediate,
    );
    assert!(result.is_err(), "broken factory must fail the load");

    let mut seen = Vec::new();
    wait_until("Error event carrying failed token 2", || {
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::Error { token: 2, .. }))
    });

    assert_eq!(engine.status().token, 1);
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio from token 1", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    engine.shutdown();
}

#[test]
fn live_worker_failure_retires_the_session_and_reports() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let _ = actor_tx.send(super::actor::ActorMsg::Worker(
        super::worker::WorkerMsg::Failed {
            token: 1,
            error: "re-probe failed".to_string().into(),
        },
    ));

    wait_until("session retired to Idle", || {
        engine.status().phase == Phase::Idle
    });
    drain_events(&mut events, &mut seen);
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::Error { token: 1, .. })),
        "a live-session failure must surface an Error event: {seen:?}"
    );

    engine.shutdown();
}

#[test]
fn stream_stall_rebuild_keeps_playing_under_pause_behavior() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    engine.send(Command::SetDeviceChangeBehavior(
        config::DeviceChangeBehavior::Pause,
    ));

    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("played one second", || {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels);
        engine.status().position() >= Duration::from_secs(1)
    });
    let position_before = engine.status().position();
    let opens_before = sink.open_calls();

    let _ = actor_tx.send(super::actor::ActorMsg::DeviceError { device_lost: false });

    wait_until("stream rebuilt", || sink.open_calls() > opens_before);
    wait_until("still playing after the stall rebuild", || {
        engine.status().phase == Phase::Playing
    });
    assert!(
        sink.is_playing(),
        "same-device recovery keeps the device live"
    );
    assert!(
        engine.status().position() >= position_before.saturating_sub(Duration::from_millis(500)),
        "position survives the rebuild"
    );
    wait_until("audio after the rebuild", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}
