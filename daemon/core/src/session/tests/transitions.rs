use super::*;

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
async fn crossfade_load_can_be_superseded_without_a_stale_switch() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let calls = Arc::new(Mutex::new(HashMap::<String, Arc<AtomicUsize>>::new()));
    let provider_gate = gate.clone();
    let provider_calls = calls.clone();
    let provider: FactoryOverride = Arc::new(move |track| {
        let counter = provider_calls
            .lock()
            .expect("calls lock")
            .entry(track.title.clone())
            .or_default()
            .clone();
        let call = counter.fetch_add(1, Ordering::Relaxed);
        Some(if track.title == "track-1" && call == 0 {
            gated_factory(6, provider_gate.clone())
        } else {
            wav_factory(6)
        })
    });
    let harness = harness_with_provider(|config| config.playback.crossfade_seconds = 1, provider);
    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    drive_until(&harness, "crossfade resolving", |state| {
        matches!(
            state.intent,
            Intent::Loading {
                token: 2,
                from_token: Some(1)
            }
        )
    })
    .await;
    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("manual next supersedes fade");
    let state = wait_state(&harness.api, "replacement load committed", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { token: 3 })
    })
    .await;
    assert!(state.fading.is_none());

    {
        *gate.0.lock().expect("gate lock") = false;
        gate.1.notify_all();
    }
    tokio::time::sleep(Duration::from_millis(250)).await;
    let state = harness.api.player_state().await.expect("state");
    assert!(matches!(state.intent, Intent::Committed { token: 3 }));
    assert_eq!(state.queue.index, Some(1));
}

#[tokio::test]
async fn append_during_a_crossfade_survives_the_commit() {
    let harness = harness(|config| config.playback.crossfade_seconds = 1);
    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    armed_crossfade(&harness).await;

    harness
        .api
        .set_queue(enqueue(QueueMode::Append, &["track-2"]))
        .await
        .expect("append mid-crossfade");
    assert_eq!(queue_titles(&harness.api).await.len(), 3);

    let state = drive_until(&harness, "crossfade committed", |state| {
        state.queue.index == Some(1) && state.fading.is_none()
    })
    .await;
    assert_eq!(state.queue.length, 3);
    assert_eq!(
        queue_titles(&harness.api).await,
        vec!["track-0", "track-1", "track-2"]
    );
}

#[tokio::test]
async fn play_next_during_a_crossfade_lands_after_the_incoming_track() {
    let harness = harness(|config| config.playback.crossfade_seconds = 1);
    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    armed_crossfade(&harness).await;

    harness
        .api
        .set_queue(enqueue(QueueMode::PlayNext, &["track-2"]))
        .await
        .expect("play next mid-crossfade");

    let state = drive_until(&harness, "crossfade committed", |state| {
        state.queue.index == Some(1) && state.fading.is_none()
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("track-1")
    );
    assert_eq!(
        queue_titles(&harness.api).await,
        vec!["track-0", "track-1", "track-2"]
    );
}

#[tokio::test]
async fn remove_during_a_crossfade_is_not_resurrected_by_the_commit() {
    let harness = harness(|config| config.playback.crossfade_seconds = 1);
    harness
        .api
        .set_queue(replace(&["track-0", "track-1", "track-2"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    armed_crossfade(&harness).await;

    harness
        .api
        .queue_edit(QueueEdit::Remove { index: 2 })
        .await
        .expect("remove the tail mid-crossfade");

    let state = drive_until(&harness, "crossfade committed", |state| {
        state.queue.index == Some(1) && state.fading.is_none()
    })
    .await;
    assert_eq!(state.queue.length, 2);
    assert_eq!(queue_titles(&harness.api).await, vec!["track-0", "track-1"]);
}

#[tokio::test]
async fn removing_the_track_being_faded_into_is_refused() {
    let harness = harness(|config| config.playback.crossfade_seconds = 1);
    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    armed_crossfade(&harness).await;

    let error = harness
        .api
        .queue_edit(QueueEdit::Remove { index: 1 })
        .await
        .expect_err("the incoming track cannot be removed");
    assert_eq!(error.code, ErrorCode::InvalidInput);

    let state = drive_until(&harness, "crossfade committed", |state| {
        state.queue.index == Some(1) && state.fading.is_none()
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("track-1")
    );
}

#[tokio::test]
async fn move_during_a_crossfade_follows_the_incoming_track() {
    let harness = harness(|config| config.playback.crossfade_seconds = 1);
    harness
        .api
        .set_queue(replace(&["track-0", "track-1", "track-2"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    armed_crossfade(&harness).await;

    harness
        .api
        .queue_edit(QueueEdit::Move { from: 2, to: 1 })
        .await
        .expect("move the tail ahead of the incoming track");
    assert_eq!(
        queue_titles(&harness.api).await,
        vec!["track-0", "track-2", "track-1"]
    );

    let state = drive_until(&harness, "crossfade committed", |state| {
        state.fading.is_none() && state.queue.index == Some(2)
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("track-1")
    );
}

#[tokio::test]
async fn a_running_crossfade_publishes_a_live_anchor_for_the_outgoing_track() {
    let harness = harness(|settings| settings.playback.crossfade_seconds = 1);
    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    let state = drive_until(&harness, "running crossfade", |state| {
        state.fading.is_some() && matches!(state.intent, Intent::Committed { token: 2 })
    })
    .await;

    let anchor = state.position.expect("anchor during the fade");
    assert!(anchor.playing, "a client keeps counting through the fade");
    assert!(
        anchor.ms >= 4_500,
        "the anchor is the outgoing track's position near its end, not the incoming one's start: {anchor:?}"
    );
}

#[tokio::test]
async fn a_queued_gapless_track_leaves_the_outgoing_anchor_running() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    let queued = drive_until(&harness, "gapless queued", |state| {
        state.queue.index == Some(0) && matches!(state.intent, Intent::Committed { token: 2 })
    })
    .await;
    assert!(queued.fading.is_none());
    assert_eq!(
        queued.track.as_ref().map(|track| track.title.as_str()),
        Some("track-0")
    );
    assert!(
        queued.position.expect("anchor while queued").playing,
        "a client keeps counting the outgoing track"
    );

    let switched = drive_until(&harness, "gapless switch", |state| {
        state.queue.index == Some(1)
    })
    .await;
    assert!(switched.position.expect("anchor after the switch").playing);
}

#[tokio::test]
async fn seek_during_crossfade_is_guarded_to_the_visible_token() {
    let harness = harness(|config| config.playback.crossfade_seconds = 1);
    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    drive_until(&harness, "running crossfade", |state| {
        state.fading.is_some() && matches!(state.intent, Intent::Committed { token: 2 })
    })
    .await;

    harness
        .api
        .player_command(PlayerCommand::Seek { position_ms: 1_500 })
        .await
        .expect("seek visible track");
    let state = wait_state(&harness.api, "outgoing session restored", |state| {
        state.fading.is_none()
            && state.queue.index == Some(0)
            && matches!(state.intent, Intent::Committed { token: 1 })
    })
    .await;
    assert_eq!(state.position.map(|position| position.ms), Some(1_500));
}

#[tokio::test]
async fn radio_tracks_reject_seek_commands() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["radio:station:main"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    let error = harness
        .api
        .player_command(PlayerCommand::Seek { position_ms: 1_000 })
        .await
        .expect_err("radio seek rejected");
    assert_eq!(error.code, ErrorCode::InvalidInput);

    let pauses_before = harness.sink.pause_calls();
    harness
        .api
        .player_command(PlayerCommand::Pause)
        .await
        .expect("pause radio");
    let state = wait_state(&harness.api, "radio stopped", |state| {
        state.phase == ApiPhase::Idle
    })
    .await;
    assert_eq!(state.intent, Intent::Committed { token: 1 });
    assert_eq!(harness.sink.pause_calls(), pauses_before);
}

#[test]
fn radio_sentinel_becomes_wire_kind() {
    let track = test_track(&"radio:station:main".to_string());
    let now = track_info(&track, &crate::offline::OfflineIndex::default());
    assert_eq!(now.kind, TrackKind::Radio);
    assert_eq!(now.duration_ms, None);
    assert!(!now.seekable);
}

/// A failed crossfade and its retry count the outgoing track once, by playtime.
#[tokio::test]
async fn failed_crossfade_preparation_can_retry_and_counts_the_outgoing_track_once() {
    let recorder = Arc::new(MemoryRecorder {
        recents: Mutex::new(Vec::new()),
        listens: Mutex::new(Vec::new()),
    });
    let failure_gate = Arc::new((Mutex::new(true), Condvar::new()));
    let target_attempts = Arc::new(AtomicUsize::new(0));
    let provider_attempts = target_attempts.clone();
    let provider_gate = failure_gate.clone();
    let provider: FactoryOverride = Arc::new(move |track| {
        Some(
            if track.title == "track-1" && provider_attempts.fetch_add(1, Ordering::Relaxed) == 0 {
                gated_failing_factory(provider_gate.clone())
            } else {
                wav_factory(track.duration.min(6))
            },
        )
    });
    let harness = harness_with_services(
        |config| config.playback.crossfade_seconds = 1,
        provider,
        Some(recorder.clone()),
    );

    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    // Past the six-second track's three-second threshold before driving on;
    // the fake sink only advances when pulled, so this is playing time.
    tokio::time::sleep(Duration::from_millis(3_400)).await;
    drive_until(&harness, "first crossfade attempt", |state| {
        matches!(
            state.intent,
            Intent::Loading {
                token: 2,
                from_token: Some(1)
            }
        )
    })
    .await;
    {
        *failure_gate.0.lock().expect("gate lock") = false;
        failure_gate.1.notify_all();
    }
    wait_state(&harness.api, "failed crossfade restored", |state| {
        matches!(state.intent, Intent::Committed { token: 1 }) && state.error.is_some()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        recorder.listens.lock().expect("lock").as_slice(),
        ["track-0"]
    );

    drive_until(&harness, "retried crossfade committed", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { token: 3 })
    })
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        recorder.listens.lock().expect("lock").as_slice(),
        ["track-0"]
    );
}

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

#[tokio::test]
async fn gapless_switches_on_the_last_sample_of_the_outgoing_track() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["short-a", "short-b"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    let mut audible_before_switch = 0;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut samples = Vec::new();
    loop {
        let block = harness.sink.pull(2048);
        samples.extend_from_slice(&block);
        let state = harness.api.player_state().await.expect("player state");
        if state.queue.index == Some(1) {
            assert!(matches!(state.intent, Intent::Committed { token: 2 }));
            assert!(state.fading.is_none());
            break;
        }
        assert_eq!(
            state.track.as_ref().map(|track| track.title.as_str()),
            Some("short-a")
        );
        audible_before_switch = samples.iter().filter(|sample| **sample != 0.0).count();
        assert!(
            tokio::time::Instant::now() < deadline,
            "no switch: {state:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The queue only moves once all of the first track has been heard.
    let one_second = TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels;
    assert!(
        audible_before_switch >= one_second - 2 * 2048,
        "switched after {audible_before_switch} samples"
    );
    let (_, tail) = record_until(&harness, "second track audible", 10, |_| true).await;
    samples.extend(tail);
    assert_eq!(longest_inner_silence(&samples), 0);
}

#[tokio::test]
async fn failed_gapless_preload_retries_only_after_the_outgoing_track_ends() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let provider_attempts = attempts.clone();
    let mut harness = harness_with_provider(
        |_| {},
        Arc::new(move |track| {
            Some(
                if track.title == "track-b"
                    && provider_attempts.fetch_add(1, Ordering::Relaxed) == 0
                {
                    Box::new(|| Err(std::io::Error::other("preload failed")))
                } else {
                    wav_factory(track.duration)
                },
            )
        }),
    );
    harness
        .api
        .set_queue(replace(&["track-a", "track-b"]))
        .await
        .unwrap();
    wait_state(&harness.api, "preload failed", |state| {
        state.error.is_some() && state.intent == Intent::Committed { token: 1 }
    })
    .await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            harness.sink.pull(2048);
            while let Ok(event) = harness.engine_events.try_recv() {
                if matches!(event, EngineEvent::Position { token: 1, position } if position >= Duration::from_secs(2)) {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(attempts.load(Ordering::Relaxed), 1);

    drive_until(&harness, "retry after outgoing track ends", |state| {
        state.queue.index == Some(1) && state.intent == Intent::Committed { token: 3 }
    })
    .await;
    assert_eq!(attempts.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn late_failed_gapless_preload_stops_and_can_retry_the_next_track() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let provider_gate = gate.clone();
    let attempts = Arc::new(AtomicUsize::new(0));
    let provider_attempts = attempts.clone();
    let recorder = Arc::new(MemoryRecorder {
        recents: Mutex::new(Vec::new()),
        listens: Mutex::new(Vec::new()),
    });
    let mut harness = harness_with_services(
        |_| {},
        Arc::new(move |track| {
            Some(
                if track.title == "track-b"
                    && provider_attempts.fetch_add(1, Ordering::Relaxed) == 0
                {
                    gated_failing_factory(provider_gate.clone())
                } else {
                    wav_factory(track.duration)
                },
            )
        }),
        Some(recorder.clone()),
    );
    harness
        .api
        .set_queue(replace(&["short-a", "track-b"]))
        .await
        .unwrap();
    // Let the outgoing track play past its one-second listen threshold.
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    finish_track_during_preload(&mut harness).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    *gate.0.lock().unwrap() = false;
    gate.1.notify_all();

    let failed = wait_state(&harness.api, "late preload failed", |state| {
        state.error.is_some()
    })
    .await;
    assert_eq!(failed.intent, Intent::Stopped);
    assert_eq!(failed.phase, ApiPhase::Ended);
    assert_eq!(failed.queue.index, Some(1));
    assert_eq!(
        failed.position.map(|anchor| (anchor.ms, anchor.playing)),
        Some((0, false))
    );
    assert_eq!(attempts.load(Ordering::Relaxed), 1);
    assert!(harness.sink.pull(2048).iter().all(|sample| *sample == 0.0));

    harness
        .api
        .player_command(PlayerCommand::Play)
        .await
        .unwrap();
    wait_committed(&harness.api).await;
    assert_eq!(attempts.load(Ordering::Relaxed), 2);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(harness.sink.pull(2048).iter().any(|sample| *sample != 0.0));
    assert_eq!(recorder.listens.lock().unwrap().as_slice(), ["short-a"]);
    assert_eq!(
        recorder.recents.lock().unwrap().as_slice(),
        ["short-a", "track-b"]
    );
}

#[tokio::test]
async fn late_successful_gapless_preload_commits_history_and_seek_duration() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let provider_gate = gate.clone();
    let attempts = Arc::new(AtomicUsize::new(0));
    let provider_attempts = attempts.clone();
    let recorder = Arc::new(MemoryRecorder {
        recents: Mutex::new(Vec::new()),
        listens: Mutex::new(Vec::new()),
    });
    let mut harness = harness_with_services(
        |_| {},
        Arc::new(move |track| {
            Some(if track.title == "track-b" {
                provider_attempts.fetch_add(1, Ordering::Relaxed);
                gated_factory(track.duration, provider_gate.clone())
            } else {
                wav_factory(track.duration)
            })
        }),
        Some(recorder.clone()),
    );
    harness
        .api
        .set_queue(replace(&["short-a", "track-b"]))
        .await
        .unwrap();
    // Let the outgoing track play past its one-second listen threshold.
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    finish_track_during_preload(&mut harness).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let waiting = harness.api.player_state().await.unwrap();
    *gate.0.lock().unwrap() = false;
    gate.1.notify_all();
    assert_eq!(waiting.phase, ApiPhase::Ended);
    assert_eq!(waiting.position.map(|anchor| anchor.playing), Some(false));

    wait_state(&harness.api, "late preload committed", |state| {
        state.queue.index == Some(1)
            && state.phase == ApiPhase::Playing
            && matches!(state.intent, Intent::Committed { token: 2 })
    })
    .await;
    assert_eq!(attempts.load(Ordering::Relaxed), 1);
    harness
        .api
        .player_command(PlayerCommand::Seek { position_ms: 3_000 })
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(event) = harness.engine_events.recv().await {
            if matches!(event, EngineEvent::Position { token: 2, position } if position >= Duration::from_secs(3)) {
                return;
            }
        }
        panic!("engine events closed before the seek");
    })
    .await
    .expect("seek uses the incoming duration rather than the outgoing one-second track");
    assert_eq!(recorder.listens.lock().unwrap().as_slice(), ["short-a"]);
    assert_eq!(
        recorder.recents.lock().unwrap().as_slice(),
        ["short-a", "track-b"]
    );
}

#[tokio::test]
async fn late_gapless_preload_can_be_cancelled_after_the_queue_advances() {
    for command in [PlayerCommand::Pause, PlayerCommand::Next] {
        let gate = Arc::new((Mutex::new(true), Condvar::new()));
        let provider_gate = gate.clone();
        let mut harness = harness_with_provider(
            |_| {},
            Arc::new(move |track| {
                Some(if track.title == "track-b" {
                    gated_factory(track.duration, provider_gate.clone())
                } else {
                    wav_factory(track.duration)
                })
            }),
        );
        harness
            .api
            .set_queue(replace(&["short-a", "track-b", "track-c"]))
            .await
            .unwrap();
        finish_track_during_preload(&mut harness).await;
        wait_state(&harness.api, "queue advanced while preloading", |state| {
            state.queue.index == Some(1) && state.phase == ApiPhase::Ended
        })
        .await;
        harness.api.player_command(command).await.unwrap();
        *gate.0.lock().unwrap() = false;
        gate.1.notify_all();
        if command == PlayerCommand::Next {
            wait_committed(&harness.api).await;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        let state = harness.api.player_state().await.unwrap();
        if command == PlayerCommand::Pause {
            assert_eq!(state.intent, Intent::Stopped);
            assert_eq!(state.queue.index, Some(1));
            assert!(harness.sink.pull(2048).iter().all(|sample| *sample == 0.0));
        } else {
            assert_eq!(state.intent, Intent::Committed { token: 3 });
            assert_eq!(state.queue.index, Some(2));
            assert!(harness.sink.pull(2048).iter().any(|sample| *sample != 0.0));
        }
    }
}

#[tokio::test]
async fn a_queue_edit_after_gapless_arming_rearms_the_next_track() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["short-a", "short-b"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    wait_state(&harness.api, "gapless armed", |state| {
        state.queue.index == Some(0) && matches!(state.intent, Intent::Committed { token: 2 })
    })
    .await;

    harness
        .api
        .set_queue(enqueue(QueueMode::PlayNext, &["short-c"]))
        .await
        .expect("play next after arming");
    assert_eq!(
        queue_titles(&harness.api).await,
        vec!["short-a", "short-c", "short-b"]
    );
    wait_state(&harness.api, "re-armed", |state| {
        state.queue.index == Some(0) && matches!(state.intent, Intent::Committed { token: 3 })
    })
    .await;

    let (state, samples) = record_until(&harness, "edited next track playing", 10, |state| {
        state.queue.index == Some(1)
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("short-c")
    );
    assert_eq!(longest_inner_silence(&samples), 0);
}

#[tokio::test]
async fn repeat_one_loops_the_track_gapless() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["short-a", "short-b"]))
        .await
        .expect("set queue");
    harness
        .api
        .player_command(PlayerCommand::SetMode {
            shuffle: None,
            loop_mode: Some(LoopMode::Track),
        })
        .await
        .expect("repeat one");
    wait_committed(&harness.api).await;

    let (state, samples) = record_until(&harness, "track replayed", 10, |state| {
        matches!(state.intent, Intent::Committed { token } if token >= 3)
            && state.queue.index == Some(0)
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("short-a")
    );
    assert_eq!(longest_inner_silence(&samples), 0);
}

#[tokio::test]
async fn crossfade_above_zero_still_fades_instead_of_queueing() {
    let harness = harness(|config| config.playback.crossfade_seconds = 1);
    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    // Nothing is armed until the crossfade window, unlike the gapless preload.
    let early = harness.api.player_state().await.expect("state");
    assert!(matches!(early.intent, Intent::Committed { token: 1 }));

    let state = drive_until(&harness, "crossfade running", |state| {
        state.fading.is_some()
    })
    .await;
    assert_eq!(state.queue.index, Some(0));
    assert!(matches!(state.intent, Intent::Committed { token: 2 }));
    drive_until(&harness, "crossfade committed", |state| {
        state.queue.index == Some(1) && state.fading.is_none()
    })
    .await;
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

#[tokio::test]
async fn upcoming_edits_during_a_crossfade_spare_the_track_fading_in() {
    let harness = harness(|config| config.playback.crossfade_seconds = 1);
    harness
        .api
        .set_queue(replace(&["track-0", "track-1", "track-2", "track-3"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    armed_crossfade(&harness).await;

    harness
        .api
        .queue_edit(QueueEdit::ReplaceUpcoming {
            keys: vec!["later".into()],
        })
        .await
        .expect("replace upcoming mid-crossfade");
    assert_eq!(
        queue_titles(&harness.api).await,
        vec!["track-0", "track-1", "later"]
    );

    let state = drive_until(&harness, "crossfade committed", |state| {
        state.queue.index == Some(1) && state.fading.is_none()
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("track-1")
    );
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

#[tokio::test]
async fn a_planned_mix_arms_ahead_and_enters_where_it_plans() {
    let harness = planned_harness(PLAN_START).await;

    let (_, pulled) = drive_timed(&harness, "mix armed", crossfade_armed).await;
    assert!(
        pulled < Duration::from_secs(1),
        "armed {pulled:?} in, not in the last second"
    );

    let (state, pulled) = drive_timed(&harness, "mix played", |state| {
        state.queue.index == Some(1) && state.fading.is_none()
    })
    .await;
    assert!(
        pulled >= Duration::from_secs_f64(PLAN_START),
        "track-0 played {pulled:?} into its mix"
    );
    let entered = state
        .position
        .map(|position| position.ms)
        .unwrap_or_default();
    assert!(
        entered >= ((PLAN_ENTRY + PLAN_LENGTH / 2.0) * 1000.0) as u64,
        "track-1 carries on from its entry point, at {entered} ms"
    );
}

#[tokio::test]
async fn a_plan_too_late_to_install_leaves_the_crossfade_window() {
    let harness = planned_harness(2.0).await;

    let (_, pulled) = drive_timed(&harness, "crossfade armed", crossfade_armed).await;
    assert!(
        pulled >= Duration::from_secs(4),
        "armed in the last second, not at {pulled:?}"
    );
}

#[tokio::test]
async fn a_missed_mix_is_not_armed_again() {
    let harness = planned_harness(PLAN_START).await;
    drive_until(&harness, "mix fading", |state| state.fading.is_some()).await;

    // A seek drops the engine's plan and reverts the transition.
    harness
        .api
        .player_command(PlayerCommand::Seek { position_ms: 200 })
        .await
        .expect("seek");
    wait_state(&harness.api, "outgoing session restored", |state| {
        state.fading.is_none()
            && state.queue.index == Some(0)
            && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    let (_, pulled) = drive_timed(&harness, "crossfade armed again", crossfade_armed).await;
    assert!(
        pulled >= Duration::from_secs(4),
        "armed in the crossfade window, not at {pulled:?}"
    );
}

#[tokio::test]
async fn a_mix_the_engine_refuses_plays_on_without_an_error() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let harness = planned_harness_gated(gate.clone(), false).await;
    drive_until(&harness, "mix armed", crossfade_armed).await;

    // track-1 opens once track-0 has played to just short of the mix start;
    // while it loads, the state carries no position, so count the audio.
    let rounds = AtomicUsize::new(0);
    let short_of_start = (PLAN_START - 0.1) * f64::from(TEST_CONFIG.sample_rate);
    drive_until(&harness, "short of the mix start", |_| {
        let pulled = rounds.fetch_add(1, Ordering::Relaxed) as u32 * DRIVE_FRAMES;
        f64::from(pulled) >= short_of_start
    })
    .await;
    open_gate(&gate);

    let error = Mutex::new(None);
    let state = drive_until(&harness, "track-1 plays", |state| {
        if state.error.is_some() {
            *error.lock().expect("error slot") = state.error.clone();
        }
        state.queue.index == Some(1) && state.fading.is_none()
    })
    .await;
    assert_eq!(*error.lock().expect("error slot"), None);
    // The ordinary 1 s crossfade has played that much of track-1 when it
    // ends; from the plan's entry it would be past entry and fade.
    let from_entry = ((PLAN_ENTRY + 1.0) * 1000.0) as u64;
    assert!(
        position_ms(&state) < from_entry,
        "track-1 starts from its beginning, at {} ms",
        position_ms(&state)
    );
}

#[tokio::test]
async fn a_plan_past_the_track_end_leaves_the_crossfade_window() {
    let harness = planned_harness(7.0).await;

    let (_, pulled) = drive_timed(&harness, "crossfade armed", crossfade_armed).await;
    assert!(
        pulled >= Duration::from_secs(4),
        "armed in the last second, not at {pulled:?}"
    );
}

#[tokio::test]
async fn a_mix_refused_after_the_outgoing_track_ended_starts_the_next_one() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let harness = planned_harness_gated(gate.clone(), false).await;
    drive_until(&harness, "mix armed", crossfade_armed).await;

    // The plan ends track-0 while track-1 still opens; the queue moves on.
    drive_until(&harness, "track-0 ended into track-1", |state| {
        state.phase == ApiPhase::Ended && state.queue.index == Some(1)
    })
    .await;
    open_gate(&gate);

    let state = drive_until(&harness, "track-1 plays", |state| {
        state.phase == ApiPhase::Playing
            && state.queue.index == Some(1)
            && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    let from_entry = (PLAN_ENTRY * 1000.0) as u64;
    assert!(
        position_ms(&state) < from_entry,
        "track-1 starts from its beginning, at {} ms",
        position_ms(&state)
    );
}

#[tokio::test]
async fn a_refused_mix_starts_the_next_track_where_the_queue_moved_it() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let harness = planned_harness_gated(gate.clone(), false).await;
    drive_until(&harness, "mix armed", crossfade_armed).await;
    drive_until(&harness, "track-0 ended into track-1", |state| {
        state.phase == ApiPhase::Ended && state.queue.index == Some(1)
    })
    .await;

    // track-1 is still opening when the ended track-0 is removed.
    harness
        .api
        .queue_edit(QueueEdit::Remove { index: 0 })
        .await
        .expect("remove the ended track");
    open_gate(&gate);

    let state = drive_until(&harness, "track-1 plays", |state| {
        state.phase == ApiPhase::Playing
            && state.queue.index == Some(0)
            && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    assert_eq!(state.queue.length, 1);
}
