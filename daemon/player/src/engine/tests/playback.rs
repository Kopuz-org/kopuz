use super::*;

#[test]
fn load_plays_and_position_advances() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(5.0);
    load(&engine, 1, factory, duration);

    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("non-silent audio", || {
        sink.pull(4410).iter().any(|s| *s != 0.0)
    });
    let before = engine.status().position();
    wait_until("position advances ~1s with pulled audio", || {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels / 4);
        engine.status().position() >= before + Duration::from_millis(900)
    });

    engine.shutdown();
}

#[test]
fn double_speed_covers_two_seconds_of_track_per_second_played() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(8.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("non-silent audio", || {
        sink.pull(4410).iter().any(|s| *s != 0.0)
    });

    wait_until("a second and a half played", || {
        sink.pull(4410);
        engine.status().position() > Duration::from_millis(1_500)
    });
    let before = engine.status().position();
    engine.send(Command::SetSpeed(2.0));
    wait_until("the speed lands", || {
        engine.status().speed_permille == 2_000
    });
    let changed = engine.status().position();
    assert!(
        changed.abs_diff(before) < Duration::from_millis(250),
        "changing speed moved the position from {before:?} to {changed:?}"
    );

    let second = TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels;
    let start = engine.status().position();
    let mut played = 0;
    wait_until("a second played at the new speed", || {
        played += sink.pull(4410).iter().filter(|s| **s != 0.0).count();
        played >= second
    });
    let advanced = (engine.status().position() - start).as_secs_f64();
    let expected = 2. * played as f64 / second as f64;
    assert!(
        (advanced - expected).abs() < 0.2,
        "{expected:.2}s of track played at 2x moved the position by {advanced:.2}s"
    );

    engine.send(Command::SetSpeed(9.0));
    wait_until("speed is clamped", || {
        engine.status().speed_permille == 2_000
    });
    engine.send(Command::SetSpeed(0.1));
    wait_until("speed is clamped low", || {
        engine.status().speed_permille == 500
    });

    engine.shutdown();
}

#[test]
fn replay_gain_settings_scale_the_playing_track() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(5.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let peak = |sink: &FakeSinkHandle| {
        sink.pull(4410)
            .into_iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
    };

    let mut ungained = 0.0_f32;
    wait_until("non-silent audio", || {
        ungained = peak(&sink);
        ungained > 0.0
    });

    engine.send(Command::SetReplayGain(config::ReplayGainSettings {
        mode: config::ReplayGainMode::Track,
        prevent_clipping: false,
        preamp_db: 0.0,
        fallback_gain_db: -6.0,
        normalize_loudness: true,
    }));

    // The change ramps in, so wait for a block past the ramp.
    let mut gained = ungained;
    wait_until("gain applied to the live session", || {
        gained = peak(&sink);
        gained > 0.0 && gained < ungained * 0.6
    });
    assert!(
        (gained - ungained * 0.5).abs() < ungained * 0.15,
        "expected roughly half amplitude, got {gained} from {ungained}"
    );

    engine.shutdown();
}

#[test]
fn service_replay_gain_levels_a_stream_without_tags() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetReplayGain(config::ReplayGainSettings {
        mode: config::ReplayGainMode::Track,
        prevent_clipping: false,
        preamp_db: 0.0,
        fallback_gain_db: 0.0,
        normalize_loudness: true,
    }));

    let (factory, duration) = wav_factory(5.0);
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    engine.send(Command::Load(LoadRequest {
        token: 1,
        factory,
        duration,
        transition: Transition::Immediate,
        start_at: None,
        leading_silence: LeadingSilence::Keep,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo {
            track_gain_db: Some(-6.0),
            ..Default::default()
        },
        mix: None,
        reply: Some(reply_tx),
    }));
    reply_rx
        .blocking_recv()
        .expect("load reply")
        .expect("load ok");
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let mut peak = 0.0_f32;
    wait_until("non-silent audio", || {
        peak = sink
            .pull(4410)
            .into_iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        peak > 0.0
    });

    let expected = (10_000.0 / 32_768.0) * 0.5;
    assert!(
        (peak - expected).abs() < expected * 0.1,
        "expected ~{expected}, got {peak}"
    );

    engine.shutdown();
}

#[test]
fn service_loudness_attenuates_and_its_absence_is_unity() {
    let peak_with = |loudness_db: Option<f32>| {
        let (sink, engine) = spawn_engine();
        let (factory, duration) = wav_factory(5.0);
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        engine.send(Command::Load(LoadRequest {
            token: 1,
            factory,
            duration,
            transition: Transition::Immediate,
            start_at: None,
            leading_silence: LeadingSilence::Keep,
            album_context: false,
            service_replay_gain: config::ReplayGainInfo {
                loudness_db,
                ..Default::default()
            },
            mix: None,
            reply: Some(reply_tx),
        }));
        reply_rx
            .blocking_recv()
            .expect("load reply")
            .expect("load ok");
        let mut peak = 0.0_f32;
        wait_until("non-silent audio", || {
            peak = sink
                .pull(4410)
                .into_iter()
                .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
            peak > 0.0
        });
        engine.shutdown();
        peak
    };

    let full = 10_000.0 / 32_768.0;
    let untouched = peak_with(None);
    assert!(
        (untouched - full).abs() < 1e-4,
        "expected {full}, got {untouched}"
    );

    let attenuated = peak_with(Some(6.0));
    let expected = full * 10.0_f32.powf(-6.0 / 20.0);
    assert!(
        (attenuated - expected).abs() < expected * 0.05,
        "expected ~{expected}, got {attenuated}"
    );

    let quiet = peak_with(Some(-6.0));
    assert!((quiet - full).abs() < 1e-4, "expected {full}, got {quiet}");
}

#[test]
fn opus_header_gain_is_independent_of_replay_gain_and_survives_seek() {
    let mut reference = 0.0_f32;
    for (header_db, replay_gain_on) in [(0_i16, false), (-6, false), (6, false), (-6, true)] {
        let (sink, engine) = spawn_engine();
        if replay_gain_on {
            engine.send(Command::SetReplayGain(config::ReplayGainSettings {
                mode: config::ReplayGainMode::Track,
                fallback_gain_db: -6.0,
                ..Default::default()
            }));
        }
        let mut bytes = include_bytes!("../testdata/tone_live.webm").to_vec();
        let header = bytes
            .windows(8)
            .position(|bytes| bytes == b"OpusHead")
            .unwrap();
        bytes[header + 16..header + 18].copy_from_slice(&(header_db * 256).to_le_bytes());
        let factory: SourceFactory =
            Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
        load(&engine, 1, factory, Duration::from_secs(2));
        let mut peak = 0.0_f32;
        wait_until("Opus audio", || {
            peak = sink
                .pull(4096)
                .into_iter()
                .fold(0.0_f32, |p, s| p.max(s.abs()));
            peak > 0.0
        });
        if header_db == 0 {
            reference = peak;
        }
        let total_db = f32::from(header_db) - if replay_gain_on { 6.0 } else { 0.0 };
        let expected = reference * 10.0_f32.powf(total_db / 20.0);
        assert!(
            (peak - expected).abs() < expected * 0.03,
            "{header_db} dB: {peak} vs {expected}"
        );

        wait_until("Opus EOF", || {
            sink.pull(4096);
            engine.status().phase == Phase::Ended
        });
        engine.send(Command::Seek {
            position: Duration::from_millis(500),
            token: Some(1),
        });
        wait_until("Opus audio after seek", || {
            peak = sink
                .pull(4096)
                .into_iter()
                .fold(0.0_f32, |p, s| p.max(s.abs()));
            peak > 0.0
        });
        assert!(
            (peak - expected).abs() < expected * 0.03,
            "seek: {peak} vs {expected}"
        );
        engine.shutdown();
    }
}

#[test]
fn resampled_source_plays_full_duration() {
    let (sink, engine) = spawn_engine();

    let frames = 11_025;
    let bytes = wav_bytes(frames, 22_050, TEST_CONFIG.channels as u16);
    let factory: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
    load(&engine, 1, factory, Duration::from_millis(500));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("phase Ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });
    assert!(
        engine.status().position() >= Duration::from_millis(450),
        "resampled 22.05kHz source must play its full duration, got {:?}",
        engine.status().position()
    );

    engine.shutdown();
}

#[test]
fn subscribe_composes_multiple_consumers() {
    let (_sink, engine) = spawn_engine();
    let mut a = engine_subscribe(&engine);
    let mut b = engine_subscribe(&engine);

    let (factory, duration) = wav_factory(0.25);
    load(&engine, 1, factory, duration);

    let mut seen_a = Vec::new();
    let mut seen_b = Vec::new();
    wait_until("both subscribers see Loaded token 1", || {
        drain_events(&mut a, &mut seen_a);
        drain_events(&mut b, &mut seen_b);
        seen_a
            .iter()
            .any(|e| matches!(e, Event::Loaded { token: 1 }))
            && seen_b
                .iter()
                .any(|e| matches!(e, Event::Loaded { token: 1 }))
    });

    drop(b);
    let (factory2, duration2) = wav_factory(0.25);
    load(&engine, 2, factory2, duration2);
    let mut seen_a2 = Vec::new();
    wait_until("surviving subscriber sees Loaded token 2", || {
        drain_events(&mut a, &mut seen_a2);
        seen_a2
            .iter()
            .any(|e| matches!(e, Event::Loaded { token: 2 }))
    });

    engine.shutdown();
}

#[test]
fn eof_emits_ended_once_and_seek_revives() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = wav_factory(0.25);
    load(&engine, 7, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("phase Ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });

    for _ in 0..10 {
        sink.pull(4096);
        std::thread::sleep(Duration::from_millis(20));
    }
    drain_events(&mut events, &mut seen);
    let ended_count = seen
        .iter()
        .filter(|e| matches!(e, Event::Ended { token: 7 }))
        .count();
    assert_eq!(ended_count, 1, "Ended must fire exactly once: {seen:?}");

    engine.send(Command::Seek {
        position: Duration::from_millis(50),
        token: None,
    });
    wait_until("phase Playing after seek-revive", || {
        engine.status().phase == Phase::Playing
    });
    wait_until("audio after revive", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    wait_until("second Ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });
    drain_events(&mut events, &mut seen);
    let ended_count = seen
        .iter()
        .filter(|e| matches!(e, Event::Ended { token: 7 }))
        .count();
    assert_eq!(
        ended_count, 2,
        "revived session may end once more: {seen:?}"
    );

    engine.shutdown();
}

#[test]
fn stale_eof_after_seek_does_not_end_session() {
    let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let frames = 5 * TEST_CONFIG.sample_rate as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let reader_gate = gate.clone();
    let factory: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream(GatedReader {
            inner: std::io::Cursor::new(bytes),
            gate: reader_gate,
        }))
    });

    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    load(&engine, 1, factory, Duration::from_secs(5));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("non-silent audio", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    *gate.0.lock().unwrap() = true;
    engine.send(Command::Seek {
        position: Duration::from_secs(1),
        token: None,
    });
    let _ = actor_tx.send(super::actor::ActorMsg::Worker(
        super::worker::WorkerMsg::Eof { token: 1, epoch: 0 },
    ));

    std::thread::sleep(Duration::from_millis(300));
    drain_events(&mut events, &mut seen);
    assert!(
        !seen.iter().any(|e| matches!(e, Event::Ended { .. })),
        "a stale-epoch Eof must not end the seeked session: {seen:?}"
    );
    assert_eq!(
        engine.status().phase,
        Phase::Playing,
        "session must still be playing after a dropped stale Eof"
    );

    {
        *gate.0.lock().unwrap() = false;
        gate.1.notify_all();
    }
    wait_until("phase Ended at natural EOF", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });
    drain_events(&mut events, &mut seen);
    assert_eq!(
        seen.iter()
            .filter(|e| matches!(e, Event::Ended { token: 1 }))
            .count(),
        1,
        "exactly one Ended for the natural end: {seen:?}"
    );

    engine.shutdown();
}

#[test]
fn seek_after_eof_reprobes_webm_and_resumes() {
    let (sink, engine) = spawn_engine();

    let (factory, duration) = webm_live_factory();
    load(&engine, 11, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("phase Ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });

    engine.send(Command::Seek {
        position: Duration::from_millis(500),
        token: None,
    });
    wait_until("audio after webm seek-revive", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn seek_after_end_of_queue_pause_resumes_playback() {
    let (sink, engine) = spawn_engine();

    let (factory, duration) = wav_factory(0.25);
    load(&engine, 9, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("phase Ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });

    let pauses_before = sink.pause_calls();
    engine.send(Command::Pause);
    wait_until("device paused at end of queue", || {
        sink.pause_calls() > pauses_before
    });
    let plays_before = sink.play_calls();

    engine.send(Command::Seek {
        position: Duration::from_millis(50),
        token: None,
    });
    wait_until("phase Playing after seek-revive", || {
        engine.status().phase == Phase::Playing
    });
    assert!(
        sink.play_calls() > plays_before,
        "seek out of a paused-ended track must resume the device"
    );
    wait_until("audio after revive", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn pause_freezes_drain_and_blocks_ended() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(0.25);
    load(&engine, 3, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    engine.send(Command::Pause);
    wait_until("phase Paused", || engine.status().phase == Phase::Paused);
    assert!(sink.pause_calls() >= 1, "device must be paused");

    let position = engine.status().position();
    for _ in 0..10 {
        assert!(sink.pull(4096).iter().all(|s| *s == 0.0));
    }
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(engine.status().position(), position);
    assert_ne!(engine.status().phase, Phase::Ended);

    engine.send(Command::Resume);
    wait_until("phase Playing after resume", || {
        engine.status().phase == Phase::Playing
    });
    wait_until("phase Ended after resume", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });

    engine.shutdown();
}

#[test]
fn source_mode_reopens_at_track_rate() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetSampleRateMode(config::SampleRateMode::Source));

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

    assert!(
        sink.open_calls() > opens_before,
        "Source mode reopens the stream at the track's rate"
    );
    assert_eq!(sink.last_open_request(), Some(Some(22_050)));
    engine.shutdown();
}

#[test]
fn status_reports_pending_and_fading() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from A", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
    let frames = TEST_CONFIG.sample_rate as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let slow: SourceFactory = Box::new(move || {
        let _ = gate_rx.recv();
        Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes)))
    });
    engine.send(Command::Load(LoadRequest {
        token: 2,
        factory: slow,
        duration: Duration::from_secs(1),
        transition: Transition::Immediate,
        start_at: None,
        leading_silence: LeadingSilence::Keep,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: None,
        reply: None,
    }));
    wait_until("pending token 2 visible", || {
        let s = engine.status();
        s.pending_token == Some(2) && s.transition_in_flight()
    });
    assert_eq!(engine.status().token, 1, "current session still token 1");

    let _ = gate_tx.send(());
    wait_until("pending cleared, token 2 current", || {
        let s = engine.status();
        s.pending_token.is_none() && s.token == 2 && s.phase == Phase::Playing
    });
    assert!(!engine.status().transition_in_flight());
    wait_until("audio from token 2", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    let (factory_c, duration_c) = wav_factory(30.0);
    load_with(
        &engine,
        3,
        factory_c,
        duration_c,
        Transition::Crossfade(Duration::from_secs(2)),
    );
    wait_until("status switches to incoming token 3", || {
        engine.status().token == 3
    });
    wait_until("fading reports outgoing token 2", || {
        engine.status().fading.as_ref().map(|f| f.token) == Some(2)
    });
    assert!(engine.status().transition_in_flight());

    let fpos_before = engine.status().fading_position().unwrap_or_default();
    wait_until("fading position advances", || {
        sink.pull(8192);
        engine.status().fading_position().unwrap_or_default() > fpos_before
    });

    wait_until("TrackSwitched to 3 from 2", || {
        sink.pull(8192);
        drain_events(&mut events, &mut seen);
        seen.iter().any(|e| {
            matches!(
                e,
                Event::TrackSwitched {
                    token: 3,
                    from_token: 2
                }
            )
        })
    });
    wait_until("fading cleared after switch", || {
        engine.status().fading.is_none()
    });
    assert!(!engine.status().transition_in_flight());

    engine.shutdown();
}

#[test]
fn idle_engine_stops_republishing_and_wakes_on_load() {
    let (sink, engine) = spawn_engine();

    let (factory, duration) = wav_factory(10.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let s1 = engine.status();
    let p1 = s1.position();
    for _ in 0..6 {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels / 20);
        std::thread::sleep(Duration::from_millis(60));
    }
    let s2 = engine.status();
    assert!(
        Arc::ptr_eq(&s1, &s2),
        "steady playback must not republish the status every tick"
    );
    assert!(
        s2.position() > p1,
        "position still advances off the live atomic without a republish"
    );

    engine.send(Command::Stop {
        pause_device: false,
    });
    wait_until("phase Idle", || {
        sink.pull(4096);
        engine.status().phase == Phase::Idle
    });
    let (factory2, duration2) = wav_factory(5.0);
    load(&engine, 2, factory2, duration2);
    wait_until("phase Playing after idle wake", || {
        engine.status().phase == Phase::Playing
    });

    engine.shutdown();
}

#[test]
fn superseding_load_drops_stale_session() {
    let (sink, engine) = spawn_engine();

    let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
    let frames = TEST_CONFIG.sample_rate as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let slow_factory: SourceFactory = Box::new(move || {
        let _ = gate_rx.recv();
        Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes)))
    });
    let (reply_tx, mut reply_rx) = tokio::sync::oneshot::channel();
    engine.send(Command::Load(LoadRequest {
        token: 1,
        factory: slow_factory,
        duration: Duration::from_secs(1),
        transition: Transition::Immediate,
        start_at: None,
        leading_silence: LeadingSilence::Keep,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: None,
        reply: Some(reply_tx),
    }));

    let (factory, duration) = wav_factory(5.0);
    load(&engine, 2, factory, duration);

    wait_until("superseded reply dropped", || {
        matches!(
            reply_rx.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed)
        )
    });

    let _ = gate_tx.send(());
    wait_until("playing token 2", || {
        let status = engine.status();
        status.token == 2 && status.phase == Phase::Playing
    });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(engine.status().token, 2);
    wait_until("audio from token 2", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn a_source_that_cannot_open_fails_by_what_kept_it_shut() {
    let (_sink, engine) = spawn_engine();
    for (kind, expected) in [
        (std::io::ErrorKind::NotFound, super::FailureKind::NotFound),
        (
            std::io::ErrorKind::NotConnected,
            super::FailureKind::Unreachable,
        ),
        (std::io::ErrorKind::InvalidData, super::FailureKind::Other),
    ] {
        let broken: SourceFactory = Box::new(move || Err(std::io::Error::new(kind, "shut")));
        let result = try_load_with(
            &engine,
            2,
            broken,
            Duration::from_secs(1),
            Transition::Immediate,
        );
        assert_eq!(
            result.map_err(|error| error.kind),
            Err(expected),
            "{kind:?}"
        );
    }
    engine.shutdown();
}

#[test]
fn panicking_worker_fails_the_load_instead_of_hanging() {
    let (sink, engine) = spawn_engine();

    let (factory, duration) = wav_factory(10.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let panicking: SourceFactory = Box::new(|| panic!("malformed stream"));
    let result = try_load_with(
        &engine,
        2,
        panicking,
        Duration::from_secs(1),
        Transition::Immediate,
    );
    assert!(
        result.is_err_and(|e| e.message.contains("panicked")),
        "a worker panic must resolve the load as an error"
    );

    assert_eq!(engine.status().token, 1);
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio from token 1", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn seek_moves_position_immediately_on_fresh_counters() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(10.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio flowing", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    let target = Duration::from_secs(3);
    engine.send(Command::Seek {
        position: target,
        token: None,
    });
    wait_until("position jumps to the seek target", || {
        engine.status().position() == target
    });

    wait_until("audio after seek", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    assert!(engine.status().position() > target);

    engine.shutdown();
}

#[test]
fn radio_source_ignores_seek_and_ends_at_eof() {
    let (sink, engine) = spawn_engine();

    let frames = (0.25 * TEST_CONFIG.sample_rate as f64) as usize;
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

    let before = engine.status().position();
    engine.send(Command::Seek {
        position: Duration::from_secs(60),
        token: None,
    });
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        engine.status().position() < before + Duration::from_secs(30),
        "seek on a non-seekable source must be ignored"
    );

    wait_until("stream end drains to Ended", || {
        sink.pull(8192);
        engine.status().phase == Phase::Ended
    });

    engine.shutdown();
}

/// The ring is 2s on desktop and *empty* when `sink.play()` is called, so a
/// source that can't beat realtime on its own has to arrive with a cushion
/// already built. Every streaming source in the tree does this — it's what
/// `StreamBuffer::MIN_PREBUFFER_BYTES` and Apple Music's `PREBUFFER_BYTES` are
/// for. Here the cushion covers the whole drain, so playback is continuous even
/// though the producer never catches up.
#[test]
fn a_prebuffered_slow_source_does_not_starve_the_ring() {
    let silent = silent_pulls_against_paced_source(
        3 * TEST_AUDIO_BYTES_PER_SEC,
        TEST_AUDIO_BYTES_PER_SEC * 8 / 10,
    );
    assert!(
        silent <= DRAIN_ROUNDS / 10,
        "ring starved on {silent}/{DRAIN_ROUNDS} pulls — the prebuffer no longer covers the ring"
    );
}

/// The other half of the pair, and the reason the cushion has to be built
/// before the source is handed over rather than while it plays: with nothing
/// buffered, the same producer can't even get through the probe. Symphonia
/// treats a source with a known length as seekable and reads near the end of it
/// while probing, so the very first read waits on bytes the producer won't
/// release for another ten seconds and the load fails outright.
///
/// Without this case the test above passes for any producer fast enough to keep
/// up unaided, and stops saying anything about the prebuffer at all.
#[test]
fn an_unbuffered_slow_source_cannot_even_probe() {
    let err = match load_paced_source(0, TEST_AUDIO_BYTES_PER_SEC * 8 / 10) {
        Ok(_) => panic!("a source with nothing buffered must not load"),
        Err(e) => e,
    };
    assert!(
        err.contains("stalled"),
        "expected the probe to stall on unavailable bytes, got: {err}"
    );
}

#[test]
fn a_session_gone_quiet_emits_silent_once() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = segments_factory(&[(0.5, LOUD), (4.0, 0)]);
    load(&engine, 1, factory, duration);

    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        engine.status().phase == Phase::Ended
    });
    for _ in 0..10 {
        sink.pull(4096);
        std::thread::sleep(Duration::from_millis(20));
    }
    drain_events(&mut events, &mut seen);

    let silent = silent_events(&seen);
    assert_eq!(silent.len(), 1, "once per silent stretch: {seen:?}");
    assert!(
        silent[0] >= Duration::from_secs(2),
        "after the span, not at its start: {:?}",
        silent[0]
    );
    engine.shutdown();
}

#[test]
fn music_after_a_pause_rearms_the_silent_event() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = segments_factory(&[(0.3, LOUD), (2.5, 0), (0.3, LOUD), (2.5, 0)]);
    load(&engine, 1, factory, duration);

    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        engine.status().phase == Phase::Ended
    });
    drain_events(&mut events, &mut seen);

    let silent = silent_events(&seen);
    assert_eq!(silent.len(), 2, "one per stretch: {seen:?}");
    assert!(silent[0] < Duration::from_secs(3), "{silent:?}");
    assert!(silent[1] > Duration::from_secs(4), "{silent:?}");
    engine.shutdown();
}

#[test]
fn a_blip_between_ticks_rearms_the_silent_event() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = segments_factory(&[(0.3, LOUD), (1.9, 0), (0.02, LOUD), (6.0, 0)]);
    load(&engine, 1, factory, duration);

    let samples =
        |seconds: f64| (seconds * TEST_CONFIG.sample_rate as f64) as usize * TEST_CONFIG.channels;
    let mut pulled = 0;
    pull_paced(&sink, || {
        pulled += 4096;
        drain_events(&mut events, &mut seen);
        !silent_events(&seen).is_empty()
    });

    // The blip and the silence after it reach the device in one block, so no
    // tick can see the counter at zero.
    std::thread::sleep(Duration::from_millis(200));
    sink.pull(samples(2.5) - pulled);

    wait_until("second Silent", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        silent_events(&seen).len() == 2
    });
    engine.shutdown();
}

#[test]
fn silence_waits_until_the_quiet_track_is_the_visible_one() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("audio from A", || sink.pull(4096).iter().any(|s| *s != 0.0));

    // B is quiet for longer than the silence span while A still fades out.
    let (factory_b, duration_b) = segments_factory(&[(8.0, 0)]);
    load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_secs(3)),
    );

    let silent_b = |seen: &[Event]| {
        seen.iter()
            .position(|e| matches!(e, Event::Silent { token: 2, .. }))
    };
    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        silent_b(&seen).is_some()
    });

    let switched = seen
        .iter()
        .position(|e| matches!(e, Event::TrackSwitched { token: 2, .. }));
    assert!(
        switched.is_some_and(|at| at < silent_b(&seen).unwrap()),
        "B is reported quiet only once A is gone: {seen:?}"
    );
    engine.shutdown();
}

#[test]
fn quiet_but_audible_music_is_not_silent() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    // About -40 dBFS, above the threshold.
    let (factory, duration) = segments_factory(&[(3.0, 330)]);
    load(&engine, 1, factory, duration);

    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        engine.status().phase == Phase::Ended
    });

    assert!(silent_events(&seen).is_empty(), "{seen:?}");
    engine.shutdown();
}

#[test]
fn leading_silence_is_kept_without_the_flag() {
    let position = position_after_start(LeadingSilence::Keep, FADE, &[(2.0, 0), (3.0, LOUD)]);

    assert!(position < Duration::from_millis(500), "{position:?}");
}

#[test]
fn leading_silence_trim_stops_at_the_cap() {
    let position = position_after_start(LeadingSilence::Trim, FADE, &[(8.0, 0), (3.0, LOUD)]);

    assert!(
        position >= LEADING_SILENCE_CAP
            && position < LEADING_SILENCE_CAP + Duration::from_millis(300),
        "{position:?}"
    );
}

#[test]
fn a_plan_the_decoder_has_passed_is_refused() {
    let (_sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    // Lets the worker fill its ring, seconds past `at`.
    std::thread::sleep(Duration::from_millis(200));
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_millis(500),
        mix: flat_mix(Duration::from_millis(500)),
    });
    engine.send(Command::PlanOutgoing {
        token: 9,
        at: Duration::from_secs(5),
        mix: flat_mix(Duration::from_millis(500)),
    });

    wait_until("MixMissed for both", || {
        drain_events(&mut events, &mut seen);
        [1, 9]
            .iter()
            .all(|token| seen.contains(&Event::MixMissed { token: *token }))
    });

    // Without an armed plan the incoming load is refused.
    let (factory_b, duration_b) = wav_factory(10.0);
    let refused = load_mixed(&engine, 2, factory_b, duration_b, 1);
    assert_mix_missed(&refused);
    engine.shutdown();
}

#[test]
fn a_ready_load_waits_for_the_worker_to_answer_the_plan() {
    let outcome = mixed_while_unanswered(Duration::from_millis(300));
    assert!(outcome.is_ok_and(|outcome| outcome.mixed));
}

#[test]
fn a_plan_left_unanswered_refuses_the_load() {
    assert_mix_missed(&mixed_while_unanswered(Duration::from_secs(5)));
}

#[test]
fn a_plan_for_a_source_that_cannot_seek_is_refused() {
    let (_sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = radio_factory(10.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });

    // A refused load could not take the plan back, and A would end at the mix.
    wait_until("MixMissed", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::MixMissed { token: 1 })
    });
    engine.shutdown();
}

#[test]
fn a_plan_for_a_track_still_fading_in_is_refused() {
    let (_sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(10.0);
    assert!(load_with(&engine, 2, factory_b, duration_b, FADE).crossfaded);

    // A seek could not take the plan back while A fades out.
    engine.send(Command::PlanOutgoing {
        token: 2,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });
    wait_until("MixMissed", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::MixMissed { token: 2 })
    });
    engine.shutdown();
}

#[test]
fn a_plan_cancelled_as_the_worker_starts_it_lets_the_track_play_on() {
    let (sink, engine) = spawn_engine();
    let gate = Arc::new(std::sync::atomic::AtomicBool::new(false));

    // The worker stalls in a read just before the mix start at 2.91 s.
    let stall = TEST_AUDIO_BYTES_PER_SEC * 29 / 10;
    let (factory_a, duration_a) = held_factory(30.0, stall, gate.clone());
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    std::thread::sleep(Duration::from_millis(100));
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_millis(2_910),
        mix: flat_mix(Duration::from_millis(500)),
    });
    std::thread::sleep(Duration::from_millis(100));

    let mut pulled = 0;
    while pulled < samples_at(1.0) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(200));

    // The plan reads as armed, so the cancel only queues for the worker,
    // which starts the mix as soon as its read returns.
    engine.send(Command::CancelPlan { token: 1 });
    std::thread::sleep(Duration::from_millis(100));
    gate.store(true, std::sync::atomic::Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(300));

    // Started, A would end at 3.41 s.
    while pulled < samples_at(4.5) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(300));
    let tail = sink.pull(4096);
    let status = engine.status();
    assert_eq!((status.token, status.phase), (1, Phase::Playing));
    assert!(tail.iter().any(|s| *s != 0.0), "A is still audible");
    engine.shutdown();
}

#[test]
fn a_plan_cancelled_late_in_a_short_track_keeps_the_position() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(6.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(2_500)),
    });

    // Inside the mix and inside the seek guard before the end (6 s - 2 s).
    let mut pulled = 0;
    while pulled < samples_at(5.2) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    engine.send(Command::CancelPlan { token: 1 });
    std::thread::sleep(Duration::from_millis(300));

    // Recovery resumes where playback was, not at the guard's 4 s.
    let position = engine.status().position();
    assert!(position >= Duration::from_millis(5_100), "{position:?}");
    engine.shutdown();
}

#[test]
fn moving_a_live_stream_asks_for_a_reload_instead_of_failing() {
    let (_local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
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

    send_to_target(&engine, "cast:tv");
    let mut seen = Vec::new();
    wait_until("the reload is asked for", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Interrupted {
            token: 1,
            resume: true,
        })
    });
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::Error { .. })),
        "a deliberate move is no playback error: {seen:?}"
    );
    engine.shutdown();
}

#[test]
fn moving_near_the_end_resumes_where_playback_was() {
    let (local, engine) = spawn_engine();
    let (factory, duration) = wav_factory(3.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("inside the last two seconds", || {
        local.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels / 20);
        engine.status().position() >= Duration::from_millis(1_500)
    });
    engine.send(Command::Pause);
    wait_until("paused", || engine.status().phase == Phase::Paused);
    let before = engine.status().position();

    send_to_target(&engine, "cast:tv");
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        engine.status().position() + Duration::from_millis(50) >= before,
        "{:?} replays from before {before:?}",
        engine.status().position()
    );
    engine.shutdown();
}
