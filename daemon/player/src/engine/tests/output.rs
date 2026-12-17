use super::*;

/// Fixture: a 0.125-peak tone with -6 dB header gain and -6/-12 dB track/album gains.
/// Regenerate with:
/// ```sh
/// ffmpeg -f lavfi -i sine=frequency=440:duration=0.25 -c:a libopus \
///   -metadata R128_TRACK_GAIN=-2816 -metadata R128_ALBUM_GAIN=-4352 \
///   -bsf:a opus_metadata=gain=-1536 tone_replaygain.opus
/// ```
#[test]
fn opus_replay_gain_tags_reach_the_audio_output() {
    for (mode, total_db) in [
        (config::ReplayGainMode::Off, -6.0_f32),
        (config::ReplayGainMode::Track, -12.0),
        (config::ReplayGainMode::Album, -18.0),
    ] {
        let (sink, engine) = spawn_engine();
        engine.send(Command::SetReplayGain(config::ReplayGainSettings {
            mode,
            fallback_gain_db: 10.0,
            ..Default::default()
        }));
        let bytes = include_bytes!("../testdata/tone_replaygain.opus").to_vec();
        let factory: SourceFactory =
            Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
        load(&engine, 1, factory, Duration::from_millis(250));
        let mut peak = 0.0_f32;
        wait_until("tagged Opus audio", || {
            peak = sink
                .pull(4096)
                .into_iter()
                .fold(0.0_f32, |p, s| p.max(s.abs()));
            peak > 0.0
        });
        let expected = 0.125 * 10.0_f32.powf(total_db / 20.0);
        assert!(
            (peak - expected).abs() < expected * 0.05,
            "{mode:?}: {peak} vs {expected}"
        );
        engine.shutdown();
    }
}

#[test]
fn replacing_a_paused_track_discards_buffered_device_audio() {
    for remote in [false, true] {
        let (sink, engine) = spawn_engine();
        let (factory, duration) = segments_factory(&[(2.0, 8000)]);
        load(&engine, 1, factory, duration);
        wait_until("first track audible", || {
            sink.pull(512).iter().any(|s| *s > 0.0)
        });
        engine.send(Command::Pause);
        wait_until("paused", || engine.status().phase == Phase::Paused);
        let opens = sink.open_calls();
        if remote {
            engine.send(Command::Stop {
                pause_device: false,
            });
        }
        let (factory, duration) = segments_factory(&[(2.0, -8000)]);
        load(&engine, 2, factory, duration);
        assert!(
            sink.open_calls() > opens,
            "paused device buffers must be discarded"
        );
        wait_until("second track audible", || {
            let samples = sink.pull(512);
            assert!(samples.iter().all(|s| *s <= 0.0));
            samples.iter().any(|s| *s < 0.0)
        });
        engine.shutdown();
    }
}

#[test]
fn system_mode_keeps_device_rate_across_track_rates() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(5.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let opens_before = sink.open_calls();
    let frames = 5 * 22_050;
    let bytes = wav_bytes(frames, 22_050, TEST_CONFIG.channels as u16);
    let factory_b: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
    load(&engine, 2, factory_b, Duration::from_secs(5));
    wait_until("status switches to token 2", || engine.status().token == 2);

    assert_eq!(
        sink.open_calls(),
        opens_before,
        "System mode must not reopen the stream for a source-rate change"
    );
    wait_until("audio from the resampled track", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    engine.shutdown();
}

#[test]
fn exclusive_output_plays_each_track_at_its_own_rate() {
    let (sink, engine) = spawn_engine();
    let (factory_a, duration_a) = wav_factory(5.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    assert_eq!(sink.last_open_request(), Some(None), "System mode shares");

    let opens_before = sink.open_calls();
    engine.send(Command::SetExclusiveOutput(true));
    wait_until("stream reopened held alone", || {
        sink.open_calls() > opens_before
    });
    assert_eq!(
        sink.last_open_request(),
        Some(Some(TEST_CONFIG.sample_rate))
    );

    let opens_before = sink.open_calls();
    let bytes = wav_bytes(5 * 22_050, 22_050, TEST_CONFIG.channels as u16);
    let factory_b: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
    load(&engine, 2, factory_b, Duration::from_secs(5));
    wait_until("status switches to token 2", || engine.status().token == 2);
    assert!(
        sink.open_calls() > opens_before,
        "a new rate reopens the device"
    );
    assert_eq!(sink.last_open_request(), Some(Some(22_050)));
    engine.shutdown();
}

#[test]
fn stop_for_transition_goes_idle_without_pausing_device() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(5.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let pauses_before = sink.pause_calls();
    engine.send(Command::Stop {
        pause_device: false,
    });
    wait_until("phase Idle", || engine.status().phase == Phase::Idle);
    assert_eq!(engine.status().position(), Duration::ZERO);
    assert_eq!(sink.pause_calls(), pauses_before, "device keeps running");

    engine.shutdown();
}

#[test]
fn device_error_rebuilds_stream_and_resumes_position() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("played two seconds", || {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels);
        engine.status().position() >= Duration::from_secs(2)
    });
    let position_before = engine.status().position();
    let opens_before = sink.open_calls();

    let _ = actor_tx.send(super::actor::ActorMsg::DeviceError { device_lost: true });

    wait_until("stream rebuilt", || sink.open_calls() > opens_before);
    wait_until("still playing after rebuild", || {
        engine.status().phase == Phase::Playing
    });

    let resumed = engine.status().position();
    assert!(
        resumed >= position_before.saturating_sub(Duration::from_millis(500)),
        "position must survive the rebuild: {position_before:?} -> {resumed:?}"
    );
    wait_until("audio after rebuild", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn device_rebuild_to_new_rate_retargets_the_decode() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    let (factory, duration) = wav_factory(1.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("played a quarter second", || {
        sink.pull(2048);
        engine.status().position() >= Duration::from_millis(250)
    });
    let position_before = engine.status().position();
    let opens_before = sink.open_calls();

    sink.set_device_config(SinkConfig {
        channels: TEST_CONFIG.channels,
        sample_rate: TEST_CONFIG.sample_rate / 2,
    });
    let _ = actor_tx.send(super::actor::ActorMsg::DeviceError { device_lost: true });
    wait_until("stream rebuilt", || sink.open_calls() > opens_before);

    let mut real_samples = 0usize;
    wait_until("track drains to Ended", || {
        real_samples += sink.pull(2048).iter().filter(|s| **s != 0.0).count();
        engine.status().phase == Phase::Ended
    });
    let remaining = duration.saturating_sub(position_before).as_secs_f64();
    let expected = remaining * (TEST_CONFIG.sample_rate / 2) as f64 * TEST_CONFIG.channels as f64;
    assert!(
        (real_samples as f64) < expected * 1.4,
        "decode must resample to the rebuilt device's rate: \
         got {real_samples} samples for ~{remaining:.2}s (expected ≈{expected:.0})"
    );

    engine.shutdown();
}

#[test]
fn full_stop_pauses_the_device() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(5.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    engine.send(Command::Stop { pause_device: true });
    wait_until("phase Idle", || engine.status().phase == Phase::Idle);
    assert!(!sink.is_playing(), "full stop pauses the device");

    engine.shutdown();
}

#[test]
fn default_device_change_migrates_seekable_session() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("played one second", || {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels);
        engine.status().position() >= Duration::from_secs(1)
    });
    let position_before = engine.status().position();
    let opens_before = sink.open_calls();

    let _ = actor_tx.send(super::actor::ActorMsg::DefaultDeviceChanged);

    wait_until("stream rebuilt on the new default", || {
        sink.open_calls() > opens_before
    });
    wait_until("still playing after migration", || {
        engine.status().phase == Phase::Playing
    });
    assert!(
        engine.status().position() >= position_before.saturating_sub(Duration::from_millis(500)),
        "position survives the migration"
    );
    wait_until("audio after migration", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn default_device_change_leaves_radio_alone() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();

    let frames = TEST_CONFIG.sample_rate as usize * 10;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let factory: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream_with_hint(
            std::io::Cursor::new(bytes),
            "wav",
        ))
    });
    load(&engine, 1, factory, Duration::from_secs(u64::MAX / 2));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio flowing", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    let opens_before = sink.open_calls();

    let _ = actor_tx.send(super::actor::ActorMsg::DefaultDeviceChanged);
    std::thread::sleep(Duration::from_millis(400));

    assert_eq!(
        sink.open_calls(),
        opens_before,
        "a live stream must not be migrated (it cannot re-seek)"
    );
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("radio audio continues", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn choosing_an_output_device_moves_playback_without_pausing() {
    let (sink, engine) = spawn_engine();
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

    engine.send(Command::SetOutputDevice(Some(
        "alsa:hw:CARD=0,DEV=0".into(),
    )));

    wait_until("stream reopened on the chosen device", || {
        sink.open_calls() > opens_before
    });
    assert_eq!(
        sink.0.lock().unwrap().device.as_deref(),
        Some("alsa:hw:CARD=0,DEV=0")
    );
    wait_until("still playing on the chosen device", || {
        engine.status().phase == Phase::Playing
    });
    assert!(
        engine.status().position() >= position_before.saturating_sub(Duration::from_millis(500)),
        "position survives the move"
    );
    wait_until("audio on the chosen device", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn a_new_output_device_is_announced_with_its_route() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    assert_eq!(
        engine.status().output().map(|route| route.kind),
        Some(crate::output::OutputKind::BuiltIn)
    );
    let mut seen = Vec::new();
    drain_events(&mut events, &mut seen);
    seen.clear();

    engine.send(Command::SetOutputDevice(Some("coreaudio:airplay".into())));

    wait_until("the move is announced", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|event| matches!(event, Event::OutputChanged))
    });
    let route = engine.status().output().cloned().expect("a route");
    assert_eq!(route.id, "coreaudio:airplay");
    assert_eq!(route.kind, crate::output::OutputKind::AirPlay);
    assert!(!route.system_default);

    let announced = seen
        .iter()
        .filter(|event| matches!(event, Event::OutputChanged))
        .count();
    engine.send(Command::Pause);
    wait_until("phase Paused", || engine.status().phase == Phase::Paused);
    for _ in 0..10 {
        sink.pull(4096);
        std::thread::sleep(Duration::from_millis(10));
    }
    drain_events(&mut events, &mut seen);
    assert_eq!(
        seen.iter()
            .filter(|event| matches!(event, Event::OutputChanged))
            .count(),
        announced,
        "an unchanged route is not announced again"
    );

    engine.shutdown();
}

#[test]
fn device_change_pause_behavior_holds_after_migration() {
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

    let _ = actor_tx.send(super::actor::ActorMsg::DeviceError { device_lost: true });

    wait_until("stream rebuilt", || sink.open_calls() > opens_before);
    wait_until("held paused on the new device", || {
        engine.status().phase == Phase::Paused
    });
    assert!(!sink.is_playing(), "device stays paused");
    assert!(
        engine.status().position() >= position_before.saturating_sub(Duration::from_millis(500)),
        "position preserved while paused"
    );

    engine.send(Command::Resume);
    wait_until("phase Playing after resume", || {
        engine.status().phase == Phase::Playing
    });
    wait_until("audio after resume", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn a_planned_mix_brings_the_incoming_track_in_on_the_target_frame() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    // A is silent until the mix starts at 3.0 s and loud from there on, so
    // B's entrance and A's cut at 3.5 s both show as level changes.
    let (factory_a, duration_a) = segments_factory(&[(0.5, LOUD), (2.5, 0), (7.0, LOUD)]);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_secs(3),
        mix: flat_mix(Duration::from_millis(500)),
    });

    let (factory_b, duration_b) = segments_factory(&[(5.0, LOUD / 2)]);
    let outcome = load_mixed(&engine, 2, factory_b, duration_b, 1).expect("mixed load");
    assert!(outcome.mixed && outcome.crossfaded && !outcome.gapless);
    std::thread::sleep(Duration::from_millis(200));

    // Paced well under the worker's refill, so a gap could only be the mix's.
    let mut samples = Vec::new();
    while samples.len() < samples_at(4.0) {
        samples.extend(sink.pull(4096));
        std::thread::sleep(Duration::from_millis(10));
    }
    wait_until("TrackSwitched", || {
        drain_events(&mut events, &mut seen);
        seen.iter().any(|e| {
            matches!(
                e,
                Event::TrackSwitched {
                    token: 2,
                    from_token: 1
                }
            )
        })
    });
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::Stalled { .. } | Event::MixMissed { .. })),
        "{seen:?}"
    );

    let target = samples_at(3.0);
    let end = samples_at(3.5);
    let a_level = samples[0];
    let both = a_level * 1.5;
    let near = |s: f32, level: f32| (s - level).abs() < 1e-3 * a_level;
    assert_eq!(samples[target - 1], 0.0, "nothing before the mix start");
    let overlap = &samples[target..end];
    assert!(
        overlap.iter().all(|s| near(*s, both)),
        "A and B from the mix start to its last frame: {:?}",
        overlap.iter().position(|s| !near(*s, both))
    );
    let tail = &samples[end..samples_at(4.0)];
    assert!(
        tail.iter().all(|s| near(*s, a_level / 2.0)),
        "only B once the mix is over: {:?}",
        tail.iter().position(|s| !near(*s, a_level / 2.0))
    );
    assert_eq!(engine.status().token, 2);
    engine.shutdown();
}

#[test]
fn a_backend_reroute_refreshes_the_route_without_reopening() {
    let (sink, engine, tx) = spawn_engine_with_tx();
    let mut events = engine_subscribe(&engine);
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let opens = sink.open_calls();
    let mut seen = Vec::new();
    drain_events(&mut events, &mut seen);
    seen.clear();

    sink.0.lock().unwrap().device = Some("coreaudio:homepod".into());
    let _ = tx.send(super::actor::ActorMsg::Rerouted);

    wait_until("the reroute is announced", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|event| matches!(event, Event::OutputChanged))
    });
    let route = engine.status().output().cloned().expect("a route");
    assert_eq!(route.id, "coreaudio:homepod");
    assert_eq!(sink.open_calls(), opens, "the stream is not rebuilt");
    engine.shutdown();
}

#[test]
fn a_target_holds_the_output_until_its_link_reports_it_lost() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let target = FakeSinkHandle::default();
    target.0.lock().unwrap().device = Some("cast:tv".into());
    let link = engine.target_link();
    engine.send(Command::PlayOn {
        target: link.clone(),
        sink: Box::new(FakeSink(target.clone())),
    });
    wait_until("the target holds the output", || {
        target.pull(4096);
        on_target(&engine, "cast:tv")
    });
    wait_until("the local stream is closed while the target plays", || {
        target.pull(4096);
        local.0.lock().unwrap().opened.is_none()
    });

    engine.target_link().lost("an older target");
    for _ in 0..10 {
        target.pull(4096);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(on_target(&engine, "cast:tv"), "a stale link is ignored");

    link.lost("the TV went away");
    let mut seen = Vec::new();
    wait_until("the output comes home", || {
        local.pull(4096);
        drain_events(&mut events, &mut seen);
        on_target(&engine, "fake:default")
    });
    wait_until("the loss is announced", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::TargetLost {
            target: link.id(),
            message: "the TV went away".into(),
        })
    });
    assert!(target.0.lock().unwrap().opened.is_none());
    assert_eq!(engine.status().phase, Phase::Playing);
    engine.shutdown();
}

#[test]
fn picking_a_local_output_brings_the_output_home_from_a_target() {
    let (local, engine) = spawn_engine();
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let target = FakeSinkHandle::default();
    target.0.lock().unwrap().device = Some("cast:tv".into());
    let link = engine.target_link();
    engine.send(Command::PlayOn {
        target: link.clone(),
        sink: Box::new(FakeSink(target.clone())),
    });
    wait_until("the target holds the output", || {
        target.pull(4096);
        on_target(&engine, "cast:tv")
    });

    engine.send(Command::SetOutputDevice(Some(
        "coreaudio:headphones".into(),
    )));
    wait_until("home on the picked output", || {
        local.pull(4096);
        on_target(&engine, "coreaudio:headphones")
    });
    engine.send(Command::PlayHere);
    for _ in 0..5 {
        local.pull(4096);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        on_target(&engine, "coreaudio:headphones"),
        "PlayHere at home changes nothing"
    );
    engine.shutdown();
}

#[test]
fn losing_a_target_holds_paused_when_device_changes_pause() {
    let (local, engine) = spawn_engine();
    engine.send(Command::SetDeviceChangeBehavior(
        config::DeviceChangeBehavior::Pause,
    ));
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let (_target, link) = send_to_target(&engine, "cast:tv");
    link.lost("the TV went away");
    wait_until("home and paused", || {
        local.pull(4096);
        on_target(&engine, "fake:default") && engine.status().phase == Phase::Paused
    });
    engine.shutdown();
}

#[test]
fn a_target_that_refuses_leaves_playback_where_it_was() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let target = FakeSinkHandle::default();
    {
        let mut shared = target.0.lock().unwrap();
        shared.device = Some("cast:tv".into());
        shared.fail_reopen = true;
    }
    let link = engine.target_link();
    engine.send(Command::PlayOn {
        target: link.clone(),
        sink: Box::new(FakeSink(target)),
    });
    let mut seen = Vec::new();
    wait_until("the refusal is announced", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::TargetRefused {
            target: link.id(),
            staying: None,
        })
    });
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::Error { .. })),
        "the session survives the refusal: {seen:?}"
    );
    assert!(on_target(&engine, "fake:default"));
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio still flows here", || {
        local.pull(4096).iter().any(|s| *s != 0.0)
    });
    engine.shutdown();
}

#[test]
fn a_target_lost_before_the_hand_over_is_not_taken() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let target = FakeSinkHandle::default();
    target.0.lock().unwrap().device = Some("cast:tv".into());
    let link = engine.target_link();
    link.lost("the TV refused the stream");
    engine.send(Command::PlayOn {
        target: link.clone(),
        sink: Box::new(FakeSink(target)),
    });
    let mut seen = Vec::new();
    wait_until("the hand-over is refused", || {
        local.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::TargetRefused {
            target: link.id(),
            staying: None,
        })
    });
    assert!(on_target(&engine, "fake:default"));
    assert_eq!(engine.status().phase, Phase::Playing);
    engine.shutdown();
}

#[test]
fn errors_from_the_parked_local_stream_leave_the_target_alone() {
    let (_local, engine, tx) = spawn_engine_with_tx();
    engine.send(Command::SetDeviceChangeBehavior(
        config::DeviceChangeBehavior::Pause,
    ));
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let (target, _link) = send_to_target(&engine, "cast:tv");
    tx.send(super::actor::ActorMsg::DeviceError { device_lost: true })
        .expect("actor alive");
    for _ in 0..30 {
        target.pull(4096);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(on_target(&engine, "cast:tv"));
    assert_eq!(engine.status().phase, Phase::Playing);
    engine.shutdown();
}

#[test]
fn a_target_that_refuses_keeps_the_queued_track() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();
    let (factory_a, duration_a) = wav_factory(0.5);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(1.0);
    assert!(load_with(&engine, 2, factory_b, duration_b, Transition::Gapless).gapless);

    let target = FakeSinkHandle::default();
    {
        let mut shared = target.0.lock().unwrap();
        shared.device = Some("cast:tv".into());
        shared.fail_reopen = true;
    }
    let link = engine.target_link();
    engine.send(Command::PlayOn {
        target: link.clone(),
        sink: Box::new(FakeSink(target)),
    });
    wait_until("the refusal is announced", || {
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|event| matches!(event, Event::TargetRefused { .. }))
    });

    wait_until("the queued track follows", || {
        local.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter().any(|event| {
            matches!(
                event,
                Event::TrackSwitched {
                    token: 2,
                    from_token: 1
                }
            )
        })
    });
    assert!(!seen.iter().any(|e| matches!(e, Event::Ended { token: 1 })));
    engine.shutdown();
}

#[test]
fn a_slow_target_resumes_where_the_old_output_stopped() {
    let (local, engine) = spawn_engine();
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("a second in", || {
        local.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels / 20);
        engine.status().position() >= Duration::from_secs(1)
    });

    let (_target, audible) = send_to_slow_target(&engine, &local, Duration::from_millis(500));
    let heard = Duration::from_secs_f64(
        audible as f64 / (TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels) as f64,
    );
    assert!(
        heard < Duration::from_millis(150),
        "the old output played {heard:?} the target then plays again"
    );
    assert_eq!(engine.status().phase, Phase::Playing);
    engine.shutdown();
}

#[test]
fn a_slow_target_does_not_let_the_old_output_move_on_to_the_queued_track() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();
    let (factory_a, duration_a) = wav_factory(1.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(1.0);
    assert!(load_with(&engine, 2, factory_b, duration_b, Transition::Gapless).gapless);
    wait_until("most of A played", || {
        local.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels / 20);
        engine.status().position() >= Duration::from_millis(700)
    });

    let (target, audible) = send_to_slow_target(&engine, &local, Duration::from_millis(800));
    let heard = Duration::from_secs_f64(
        audible as f64 / (TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels) as f64,
    );
    assert!(
        heard < Duration::from_millis(150),
        "the old output played on into B for {heard:?} while the target opened"
    );
    drain_events(&mut events, &mut seen);
    assert_eq!(engine.status().token, 1, "A resumes on the target");
    // The move unqueues B; A plays out on the target and the session loads B after it.
    wait_until("A ends on the target", || {
        target.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter().any(|e| matches!(e, Event::Ended { token: 1 }))
    });
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::TrackSwitched { .. })),
        "the old output moved on to B while the target opened: {seen:?}"
    );
    engine.shutdown();
}

#[test]
fn a_target_lost_while_a_track_loads_holds_it_paused_when_device_changes_pause() {
    let (local, engine) = spawn_engine();
    engine.send(Command::SetDeviceChangeBehavior(
        config::DeviceChangeBehavior::Pause,
    ));
    let (_target, link) = send_to_target(&engine, "cast:tv");

    let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
    let bytes = wav_bytes(
        TEST_CONFIG.sample_rate as usize * 5,
        TEST_CONFIG.sample_rate,
        TEST_CONFIG.channels as u16,
    );
    let gated: SourceFactory = Box::new(move || {
        let _ = gate_rx.recv();
        Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes)))
    });
    engine.send(Command::Load(LoadRequest {
        token: 1,
        factory: gated,
        duration: Duration::from_secs(5),
        transition: Transition::Immediate,
        start_at: None,
        leading_silence: LeadingSilence::Keep,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: None,
        reply: None,
    }));
    link.lost("the TV went away");
    wait_until("home", || on_target(&engine, "fake:default"));

    let _ = gate_tx.send(());
    wait_until("the track loaded", || engine.status().token == 1);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(engine.status().phase, Phase::Paused);
    assert!(local.pull(4096).iter().all(|sample| *sample == 0.0));
    engine.shutdown();
}
