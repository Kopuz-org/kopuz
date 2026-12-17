use super::*;

#[test]
fn album_context_updates_both_sessions_during_a_crossfade() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetReplayGain(config::ReplayGainSettings {
        mode: config::ReplayGainMode::Auto,
        ..Default::default()
    }));
    for token in [1, 2] {
        let mut bytes = wav_bytes(5 * 44_100, 44_100, 2);
        for sample in bytes[44..].as_chunks_mut::<2>().0 {
            sample.copy_from_slice(&10_000_i16.to_le_bytes());
        }
        let (reply, received) = tokio::sync::oneshot::channel();
        engine.send(Command::Load(LoadRequest {
            token,
            factory: Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes)))),
            duration: Duration::from_secs(5),
            transition: if token == 1 {
                Transition::Immediate
            } else {
                Transition::Crossfade(Duration::from_secs(2))
            },
            start_at: None,
            leading_silence: LeadingSilence::Keep,
            album_context: true,
            service_replay_gain: config::ReplayGainInfo {
                track_gain_db: Some(-6.0),
                album_gain_db: Some(-12.0),
                ..Default::default()
            },
            mix: None,
            reply: Some(reply),
        }));
        received.blocking_recv().unwrap().unwrap();
    }
    assert!(engine.status().fading.is_some());
    let expected = (10_000.0 / 32_768.0) * 10.0_f32.powf(-6.0 / 20.0);
    for token in [1, 2] {
        engine.send(Command::SetAlbumContext {
            token,
            album_context: false,
        });
    }
    wait_until("both fading sessions use track gain", || {
        let samples = sink.pull(1024);
        samples
            .iter()
            .all(|sample| (*sample - expected).abs() < expected * 0.01)
    });
    engine.shutdown();
}

#[test]
fn crossfade_mixes_and_emits_track_switched() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from A", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let (factory_b, duration_b) = wav_factory(30.0);
    load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_millis(500)),
    );
    wait_until("status switches to token 2", || engine.status().token == 2);

    wait_until("TrackSwitched", || {
        sink.pull(8192);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });

    assert_eq!(engine.status().phase, Phase::Playing);
    engine.shutdown();
}

#[test]
fn crossfade_across_sample_rates_still_fades() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from A", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let frames = 30 * 22_050;
    let bytes = wav_bytes(frames, 22_050, TEST_CONFIG.channels as u16);
    let factory_b: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));

    let opens_before = sink.open_calls();
    let outcome = load_with(
        &engine,
        2,
        factory_b,
        Duration::from_secs(30),
        Transition::Crossfade(Duration::from_millis(500)),
    );
    assert!(
        outcome.crossfaded,
        "a source-rate mismatch must not downgrade the fade to a hard cut"
    );
    assert_eq!(
        sink.open_calls(),
        opens_before,
        "the fade runs at the live config; no stream reopen"
    );

    wait_until("TrackSwitched to the resampled track", || {
        sink.pull(8192);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio from the resampled track", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn crossfade_while_paused_falls_back_and_stays_paused() {
    let (sink, engine) = spawn_engine();
    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    engine.send(Command::Pause);
    wait_until("phase Paused", || engine.status().phase == Phase::Paused);

    let (factory_b, duration_b) = wav_factory(10.0);
    let outcome = load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_secs(1)),
    );
    assert!(!outcome.crossfaded, "paused crossfade must fall back");
    assert_eq!(engine.status().phase, Phase::Paused, "pause is honored");
    assert!(!sink.is_playing(), "device stays paused");
    for _ in 0..5 {
        assert!(sink.pull(4096).iter().all(|s| *s == 0.0));
    }

    engine.send(Command::Resume);
    wait_until("phase Playing after resume", || {
        engine.status().phase == Phase::Playing
    });
    wait_until("audio from the new track", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn crossfade_on_idle_engine_falls_back_to_immediate() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(5.0);
    let outcome = load_with(
        &engine,
        1,
        factory,
        duration,
        Transition::Crossfade(Duration::from_secs(2)),
    );
    assert!(!outcome.crossfaded, "nothing to fade from");
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio flowing", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    engine.shutdown();
}

#[test]
fn seek_during_crossfade_resumes_the_outgoing_track() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from A", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let (factory_b, duration_b) = wav_factory(30.0);
    let outcome = load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_secs(5)),
    );
    assert!(outcome.crossfaded);
    wait_until("status on incoming token 2", || engine.status().token == 2);

    engine.send(Command::Seek {
        position: Duration::from_secs(10),
        token: None,
    });
    wait_until("outgoing token 1 restored at the seek target", || {
        let status = engine.status();
        status.token == 1 && status.position() >= Duration::from_secs(10)
    });
    let mut seen = Vec::new();
    for _ in 0..80 {
        sink.pull(8192);
        std::thread::sleep(Duration::from_millis(5));
    }
    drain_events(&mut events, &mut seen);
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::TrackSwitched { .. })),
        "fade cancelled, no TrackSwitched expected: {seen:?}"
    );
    assert_eq!(engine.status().token, 1);
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio after seek", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.send(Command::Pause);
    wait_until("PhaseChanged names the revived session", || {
        drain_events(&mut events, &mut seen);
        seen.iter().any(|e| {
            matches!(
                e,
                Event::PhaseChanged {
                    token: 1,
                    phase: Phase::Paused
                }
            )
        })
    });
    assert!(
        !seen.iter().any(|e| matches!(
            e,
            Event::PhaseChanged {
                token: 2,
                phase: Phase::Paused
            }
        )),
        "no phase event for the retired incoming token: {seen:?}"
    );

    engine.shutdown();
}

#[test]
fn seek_during_crossfade_from_radio_is_ignored() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);

    let frames = 30 * TEST_CONFIG.sample_rate as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let radio: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream_with_hint(
            std::io::Cursor::new(bytes),
            "wav",
        ))
    });
    load(&engine, 1, radio, Duration::from_secs(u64::MAX / 2));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from radio", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    let (factory_b, duration_b) = wav_factory(30.0);
    let outcome = load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_secs(5)),
    );
    assert!(outcome.crossfaded);
    wait_until("status on incoming token 2", || engine.status().token == 2);

    engine.send(Command::Seek {
        position: Duration::from_secs(10),
        token: None,
    });

    let mut seen = Vec::new();
    wait_until("fade completes to token 2", || {
        sink.pull(8192);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });
    assert_eq!(
        engine.status().token,
        2,
        "the incoming session must survive the ignored seek"
    );
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio still flowing after the ignored seek", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn gapless_load_starts_on_the_sample_after_the_last_one() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(0.5);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let (factory_b, duration_b) = wav_factory(1.0);
    let outcome = load_with(&engine, 2, factory_b, duration_b, Transition::Gapless);
    assert!(outcome.gapless && !outcome.crossfaded);
    // Queued behind A: nothing switches until A has been heard to the end.
    assert_eq!(engine.status().token, 1);
    // Let both decoders fill their rings, so an empty block can only be a gap.
    std::thread::sleep(Duration::from_millis(200));

    let a_samples = (0.5 * TEST_CONFIG.sample_rate as f64) as usize * TEST_CONFIG.channels;
    let mut samples = Vec::new();
    while samples.len() < a_samples * 2 {
        samples.extend(sink.pull(1000));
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
    assert!(!seen.iter().any(|e| matches!(e, Event::Ended { .. })));
    assert_eq!(engine.status().token, 2);
    assert!(
        samples.iter().all(|sample| *sample != 0.0),
        "silence at sample {:?}",
        samples.iter().position(|sample| *sample == 0.0)
    );
    engine.shutdown();
}

#[test]
fn a_cancelled_gapless_load_lets_the_current_track_end() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(0.5);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(1.0);
    assert!(load_with(&engine, 2, factory_b, duration_b, Transition::Gapless).gapless);
    engine.send(Command::CancelPending);

    wait_until("A ends", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter().any(|e| matches!(e, Event::Ended { token: 1 }))
    });
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::TrackSwitched { .. }))
    );
    assert_eq!(engine.status().token, 1);
    assert!(sink.pull(4096).iter().all(|sample| *sample == 0.0));
    engine.shutdown();
}

#[test]
fn leading_silence_is_trimmed_for_a_smart_crossfade() {
    let position = position_after_start(LeadingSilence::Trim, FADE, &[(2.0, 0), (3.0, LOUD)]);

    assert!(
        position >= Duration::from_millis(2000) && position < Duration::from_millis(2300),
        "position follows the track timeline past the dropped silence: {position:?}"
    );
}

#[test]
fn leading_silence_is_kept_when_the_load_does_not_crossfade() {
    let position = position_after_start(
        LeadingSilence::Trim,
        Transition::Immediate,
        &[(2.0, 0), (3.0, LOUD)],
    );

    assert!(position < Duration::from_millis(500), "{position:?}");
}

#[test]
fn a_mixed_deck_enters_on_the_frame_of_its_start_at() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = segments_factory(&[(10.0, 0)]);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_secs(3),
        mix: flat_mix(Duration::from_millis(500)),
    });

    // Not on a packet boundary of the source.
    let entry_frame = 4_567;
    let entry = Duration::from_secs_f64(entry_frame as f64 / TEST_CONFIG.sample_rate as f64);
    let (factory_b, duration_b) = ramp_factory(0.7);
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    engine.send(Command::Load(LoadRequest {
        token: 2,
        factory: factory_b,
        duration: duration_b,
        transition: FADE,
        start_at: Some(entry),
        leading_silence: LeadingSilence::Trim,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: Some(IncomingMix {
            mix: flat_mix(Duration::from_millis(500)),
            from_token: 1,
        }),
        reply: Some(reply_tx),
    }));
    reply_rx
        .blocking_recv()
        .expect("load reply")
        .expect("mixed load");

    let mut samples = Vec::new();
    while samples.len() < samples_at(3.1) {
        samples.extend(sink.pull(4096));
        std::thread::sleep(Duration::from_millis(10));
    }

    // A is silent, so the first sound is B's first frame.
    let first = samples
        .iter()
        .position(|s| s.abs() > 0.0)
        .expect("B is heard");
    assert_eq!(first / TEST_CONFIG.channels, 3 * 44_100);
    let frame = (samples[first] * 32768.0).round() as i64 - 1;
    assert!(
        (frame - entry_frame as i64).abs() <= 1,
        "B starts at frame {frame}, not {entry_frame}"
    );
    engine.shutdown();
}

#[test]
fn a_seek_drops_a_planned_mix() {
    let (_sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_secs(20),
        mix: flat_mix(Duration::from_secs(1)),
    });
    engine.send(Command::Seek {
        position: Duration::from_secs(5),
        token: None,
    });

    wait_until("MixMissed", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::MixMissed { token: 1 })
    });
    engine.shutdown();
}

#[test]
fn a_mix_start_playback_has_passed_refuses_the_load() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_secs(3),
        mix: flat_mix(Duration::from_millis(500)),
    });

    // Play A past the start, still inside its mix.
    let mut pulled = 0;
    while pulled < samples_at(3.2) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }

    let (factory_b, duration_b) = wav_factory(10.0);
    assert_mix_missed(&load_mixed(&engine, 2, factory_b, duration_b, 1));
    assert_eq!(engine.status().token, 1, "A plays on");
    engine.shutdown();
}

#[test]
fn a_refused_mix_does_not_end_the_track_at_the_mix_end() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_secs(3),
        mix: flat_mix(Duration::from_millis(500)),
    });

    // The decoder runs a ring ahead, so A's deck is live when B is refused.
    let mut pulled = 0;
    while pulled < samples_at(3.2) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    let (factory_b, duration_b) = wav_factory(10.0);
    assert_mix_missed(&load_mixed(&engine, 2, factory_b, duration_b, 1));

    // Without the plan, A plays on well past the mix end at 3.5 s.
    let mut tail = Vec::new();
    while tail.len() < samples_at(1.5) {
        tail.extend(sink.pull(4096));
        std::thread::sleep(Duration::from_millis(10));
    }
    let status = engine.status();
    assert_eq!((status.token, status.phase), (1, Phase::Playing));
    let late = &tail[samples_at(1.0)..];
    assert!(late.iter().any(|s| *s != 0.0), "A is still audible");
    engine.shutdown();
}

#[test]
fn a_cancelled_plan_lets_the_track_play_past_its_mix() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    // Past the ring the worker may fill before it reads the plan.
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });
    engine.send(Command::CancelPlan { token: 1 });

    // Armed, A would end at 3.5 s.
    let mut pulled = 0;
    while pulled < samples_at(4.5) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    let status = engine.status();
    assert_eq!((status.token, status.phase), (1, Phase::Playing));

    let (factory_b, duration_b) = wav_factory(10.0);
    assert_mix_missed(&load_mixed(&engine, 2, factory_b, duration_b, 1));
    engine.shutdown();
}

#[test]
fn a_plan_cancelled_after_the_incoming_deck_is_installed_does_not_mix() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });
    let (factory_b, duration_b) = wav_factory(10.0);
    let outcome = load_mixed(&engine, 2, factory_b, duration_b, 1).expect("mixed load");
    assert!(outcome.mixed);

    // The session drops the plan before it has processed the load's reply.
    engine.send(Command::CancelPlan { token: 1 });

    // Mixing, A would end at 3.5 s and B would take over.
    let mut pulled = 0;
    while pulled < samples_at(4.5) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    drain_events(&mut events, &mut seen);
    let status = engine.status();
    assert_eq!(
        (status.token, status.phase, status.fading.is_some()),
        (1, Phase::Playing, false),
        "A plays on alone: {seen:?}"
    );
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::TrackSwitched { .. })),
        "{seen:?}"
    );
    engine.shutdown();
}

#[test]
fn a_plan_whose_incoming_deck_never_arrives_does_not_cut_the_track() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });

    // B is still resolving; mixing alone, A would end at 3.5 s.
    let mut samples = Vec::new();
    while samples.len() < samples_at(5.0) {
        samples.extend(sink.pull(4096));
        std::thread::sleep(Duration::from_millis(10));
    }
    let status = engine.status();
    assert_eq!((status.token, status.phase), (1, Phase::Playing));
    let late = &samples[samples_at(4.0)..];
    assert!(late.iter().any(|s| *s != 0.0), "A is still audible");
    engine.shutdown();
}

#[test]
fn a_planned_mix_can_follow_a_planned_mix() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    // Past the ring the worker may fill before it reads the plan.
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });
    let (factory_b, duration_b) = wav_factory(30.0);
    assert!(load_mixed(&engine, 2, factory_b, duration_b, 1).is_ok_and(|outcome| outcome.mixed));

    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });

    // B is past its own mix; its outgoing plan starts well ahead of the decoder.
    engine.send(Command::PlanOutgoing {
        token: 2,
        at: Duration::from_secs(20),
        mix: flat_mix(Duration::from_millis(500)),
    });
    std::thread::sleep(Duration::from_millis(200));
    let (factory_c, duration_c) = wav_factory(10.0);
    let outcome = load_mixed(&engine, 3, factory_c, duration_c, 2).expect("mixed load");

    drain_events(&mut events, &mut seen);
    assert!(!seen.contains(&Event::MixMissed { token: 2 }), "{seen:?}");
    assert!(outcome.mixed, "{outcome:?}");
    engine.shutdown();
}

#[test]
fn position_follows_the_source_an_incoming_deck_read_faster() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_secs(1)),
    });

    // B ramps from double speed to normal over the 1 s mix: it reads 1.5 s.
    let mut curves = mix::flat_curves(2);
    curves.speed = vec![2.0, 1.0];
    let step = Duration::from_secs(1);
    let ramp = DeckMix::new(curves, mix::TEST_FILTERS, step, step).expect("valid mix");
    let (factory_b, duration_b) = wav_factory(30.0);
    let outcome = load_mixed_with(&engine, 2, factory_b, duration_b, 1, ramp);
    assert!(outcome.is_ok_and(|outcome| outcome.mixed));

    // 2 s past the mix end, B's source is at 3.5 s, not 3 s.
    let mut pulled = 0;
    while pulled < samples_at(PAST_THE_RING.as_secs_f64() + 3.0) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    drain_events(&mut events, &mut seen);
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. })),
        "{seen:?}"
    );
    let played = pulled as f64 / samples_at(1.0) as f64;
    let source = played - PAST_THE_RING.as_secs_f64() + 0.5;
    let position = engine.status().position().as_secs_f64();
    assert!((position - source).abs() < 0.01, "{position} vs {source}");
    engine.shutdown();
}

#[test]
fn a_crossfade_both_decks_outrun_still_ends_the_incoming_track() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    // Both run dry long before the 2 s fade is up.
    let (factory_a, duration_a) = wav_factory(0.3);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(0.2);
    load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_secs(2)),
    );

    wait_until("B ends", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Ended { token: 2 })
    });
    engine.shutdown();
}

#[test]
fn position_waits_for_the_mix_the_worker_rendered_ahead() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    // A runs at double speed through its 1 s mix, reading 2 s of the track.
    let mut curves = mix::flat_curves(2);
    curves.speed = vec![2.0, 2.0];
    let step = Duration::from_secs(1);
    let fast = DeckMix::new(curves, mix::TEST_FILTERS, step, step).expect("valid mix");
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: fast,
    });

    // The ring now holds the mix, 1.5 s ahead of what has played.
    let mut pulled = 0;
    while pulled < samples_at(1.5) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(300));

    let played = pulled as f64 / samples_at(1.0) as f64;
    // An underrun under load can leave it behind; the mix must not put it ahead.
    let position = engine.status().position().as_secs_f64();
    assert!(position <= played + 0.01, "{position} vs {played}");
    engine.shutdown();
}

#[test]
fn an_incoming_deck_shorter_than_the_mix_ends_after_the_switch() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_secs(1)),
    });
    // B runs dry 0.3 s into the 1 s mix.
    let (factory_b, duration_b) = wav_factory(0.3);
    let mix = flat_mix(Duration::from_secs(1));
    let outcome = load_mixed_with(&engine, 2, factory_b, duration_b, 1, mix);
    assert!(outcome.is_ok_and(|outcome| outcome.mixed));

    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });
    wait_until("B ends", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Ended { token: 2 })
    });

    let switched = seen
        .iter()
        .position(|e| matches!(e, Event::TrackSwitched { token: 2, .. }));
    let ended = seen.iter().position(|e| *e == Event::Ended { token: 2 });
    assert!(switched < ended, "A fades out before B ends: {seen:?}");
    engine.shutdown();
}

#[test]
fn a_slow_move_during_a_crossfade_lands_on_the_incoming_track() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();
    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from A", || {
        local.pull(4096).iter().any(|s| *s != 0.0)
    });
    let (factory_b, _) = wav_factory(20.0);
    load_with(
        &engine,
        2,
        factory_b,
        Duration::from_secs(20),
        Transition::Crossfade(Duration::from_secs(5)),
    );
    wait_until("the fade runs", || engine.status().token == 2);
    local.pull(4096);

    let (target, _) = send_to_slow_target(&engine, &local, Duration::from_millis(500));
    wait_until("the switch is told once", || {
        target.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });
    let status = engine.status();
    assert_eq!(status.token, 2);
    assert_eq!(status.duration, Duration::from_secs(20));
    assert!(
        status.position() < Duration::from_secs(2),
        "{:?}",
        status.position()
    );

    engine.send(Command::Seek {
        position: Duration::from_secs(10),
        token: Some(2),
    });
    wait_until("the seek lands on B", || {
        target.pull(4096);
        engine.status().position() >= Duration::from_secs(10)
    });
    drain_events(&mut events, &mut seen);
    let switches = seen
        .iter()
        .filter(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
        .count();
    assert_eq!(switches, 1, "{seen:?}");
    engine.shutdown();
}
