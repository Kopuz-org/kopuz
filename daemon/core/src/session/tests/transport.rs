//! Queue windows, transport commands and the races around a load.

use super::*;

#[tokio::test]
async fn set_queue_then_window_round_trips() {
    let harness = harness(|_| {});
    let ack = harness
        .api
        .set_queue(replace(&["track-0", "track-1", "track-2"]))
        .await
        .expect("set queue");
    assert!(ack.rev > 0);

    let window = harness
        .api
        .queue_window(Page::default())
        .await
        .expect("window");
    assert_eq!(window.total, 3);
    assert_eq!(window.items[0].track.title, "track-0");
    assert_eq!(window.rev, ack.rev);
}

/// A frontend opens the artist and album off the state's row, so it must be the queue's own.
#[tokio::test]
async fn the_playing_row_is_the_one_the_queue_holds() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["credited-0", "track-1"]))
        .await
        .expect("set queue");
    let state = wait_state(&harness.api, "a track to show", |state| {
        state.track.is_some()
    })
    .await;
    let queue = harness.api.queue_snapshot().await.expect("queue");
    let playing = state.track.expect("track");

    assert_eq!(
        playing,
        queue.items[queue.position.expect("position") as usize]
    );
    assert_eq!(playing.credits[0].name, "Ada");
}

#[tokio::test]
async fn next_and_previous_load_the_selected_track() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["track-0", "track-1", "track-2"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");
    let state = wait_state(&harness.api, "second track", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("track-1")
    );

    harness
        .api
        .player_command(PlayerCommand::Previous)
        .await
        .expect("previous");
    let state = wait_state(&harness.api, "first track", |state| {
        state.queue.index == Some(0) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("track-0")
    );
}

#[tokio::test]
async fn unavailable_queue_targets_do_not_replace_the_current_track() {
    let provider: FactoryOverride = Arc::new(|track| {
        (!track.title.starts_with("unavailable-server:"))
            .then(|| wav_factory(track.duration.min(6)))
    });
    let harness = harness_with_provider(|_| {}, provider);
    let mut request = replace(&[
        "unavailable-server:previous",
        "track-0",
        "unavailable-server:next",
    ]);
    request.start_index = Some(1);
    harness
        .api
        .set_queue(request)
        .await
        .expect("set initial queue");
    let before = wait_committed(&harness.api).await;

    for result in [
        harness.api.queue_edit(QueueEdit::Jump { index: 2 }).await,
        harness.api.player_command(PlayerCommand::Next).await,
        harness.api.player_command(PlayerCommand::Previous).await,
    ] {
        let error = result.expect_err("unavailable target is rejected");
        assert_eq!(error.code, ErrorCode::SourceUnreachable);
        let state = harness.api.player_state().await.expect("state");
        assert_eq!(state.queue.index, before.queue.index);
        assert_eq!(state.track, before.track);
        assert_eq!(state.intent, before.intent);
    }

    let error = harness
        .api
        .set_queue(replace(&["unavailable-server:replacement"]))
        .await
        .expect_err("unavailable replacement is rejected");
    assert_eq!(error.code, ErrorCode::SourceUnreachable);
    let state = harness.api.player_state().await.expect("state");
    assert_eq!(state.queue.length, 3);
    assert_eq!(state.queue.index, before.queue.index);
    assert_eq!(state.track, before.track);
    assert_eq!(state.intent, before.intent);
}

#[tokio::test]
async fn replacing_with_an_empty_queue_stops_playback() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["track-0"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    harness
        .api
        .set_queue(replace(&[]))
        .await
        .expect("clear queue");
    let state = harness.api.player_state().await.expect("state");
    assert_eq!(state.queue.length, 0);
    assert_eq!(state.queue.index, None);
    assert_eq!(state.track, None);
    assert_eq!(state.intent, Intent::Stopped);
    assert_eq!(state.phase, ApiPhase::Idle);
    assert_eq!(state.position.expect("position").ms, 0);
}

#[tokio::test]
async fn set_mode_and_events_flow_through() {
    let harness = harness(|_| {});
    let mut events = harness.api.events();

    assert!(matches!(events.next().await, Some(ApiEvent::Resync)));

    harness
        .api
        .set_queue(replace(&["track-0", "track-1"]))
        .await
        .expect("set queue");
    assert!(matches!(
        events.next().await,
        Some(ApiEvent::QueueChanged { length: 2, .. })
    ));

    harness
        .api
        .player_command(PlayerCommand::SetMode {
            shuffle: Some(true),
            loop_mode: Some(LoopMode::Queue),
        })
        .await
        .expect("set mode");
    let state = harness.api.player_state().await.expect("state");
    assert!(state.queue.shuffle);
    assert_eq!(state.queue.loop_mode, LoopMode::Queue);
}

#[tokio::test]
async fn transport_commands_drive_the_engine_and_position_anchors() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["track-0"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    harness
        .api
        .player_command(PlayerCommand::Pause)
        .await
        .expect("pause");
    let paused = wait_state(&harness.api, "paused engine", |state| {
        state.phase == ApiPhase::Paused
    })
    .await;
    assert_eq!(paused.position.map(|anchor| anchor.playing), Some(false));

    harness
        .api
        .player_command(PlayerCommand::Play)
        .await
        .expect("play");
    let playing = wait_state(&harness.api, "resumed engine", |state| {
        state.phase == ApiPhase::Playing
    })
    .await;
    assert_eq!(playing.position.map(|anchor| anchor.playing), Some(true));

    harness
        .api
        .player_command(PlayerCommand::Toggle)
        .await
        .expect("toggle");
    wait_state(&harness.api, "toggle paused", |state| {
        state.phase == ApiPhase::Paused
    })
    .await;

    harness
        .api
        .player_command(PlayerCommand::Stop)
        .await
        .expect("stop");
    let stopped = harness.api.player_state().await.expect("state");
    assert_eq!(stopped.intent, Intent::Stopped);
    assert_eq!(stopped.phase, ApiPhase::Idle);
    assert_eq!(stopped.position.map(|anchor| anchor.ms), Some(0));
}

#[tokio::test]
async fn engine_position_ticks_do_not_become_one_hz_api_events() {
    let harness = harness(|_| {});
    let mut events = harness.api.session.subscribe();
    harness
        .api
        .set_queue(replace(&["track-0"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;

    for _ in 0..25 {
        harness.sink.pull(8192);
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(150)).await;

    let mut anchors = Vec::new();
    loop {
        match events.try_recv() {
            Ok(ApiEvent::PlayerPosition { playing, .. }) => anchors.push(playing),
            Ok(_) | Err(broadcast::error::TryRecvError::Lagged(_)) => continue,
            Err(broadcast::error::TryRecvError::Empty | broadcast::error::TryRecvError::Closed) => {
                break;
            }
        }
    }
    // A slow runner can starve the decoder under these pulls; the stall and
    // its resume each re-anchor, which is not a position tick.
    let mut ticks = Vec::new();
    let mut flags = anchors.iter().copied();
    while let Some(playing) = flags.next() {
        if playing {
            ticks.push(playing);
        } else {
            // The last pull may stall with nothing after it to resume on.
            assert!(
                matches!(flags.next(), Some(true) | None),
                "a stall anchor is followed by its resume: {anchors:?}"
            );
        }
    }
    assert_eq!(
        ticks,
        [true],
        "only the initial play anchor is emitted: {anchors:?}"
    );
}

#[tokio::test]
async fn pause_mid_load_cannot_restart_a_cancelled_session() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let provider_gate = gate.clone();
    let provider: FactoryOverride = Arc::new(move |track| {
        Some(if track.title == "slow" {
            gated_factory(6, provider_gate.clone())
        } else {
            wav_factory(6)
        })
    });
    let harness = harness_with_provider(|_| {}, provider);
    harness
        .api
        .set_queue(replace(&["slow"]))
        .await
        .expect("set queue");
    wait_state(&harness.api, "loading intent", |state| {
        matches!(state.intent, Intent::Loading { .. })
    })
    .await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    harness
        .api
        .player_command(PlayerCommand::Pause)
        .await
        .expect("pause");
    {
        *gate.0.lock().expect("gate lock") = false;
        gate.1.notify_all();
    }
    tokio::time::sleep(Duration::from_millis(250)).await;
    let state = harness.api.player_state().await.expect("state");
    assert_eq!(state.intent, Intent::Stopped);
    assert_ne!(state.phase, ApiPhase::Playing);
}

#[tokio::test]
async fn resume_re_adopts_the_live_engine_token_after_mid_load_pause() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let provider_gate = gate.clone();
    let provider: FactoryOverride = Arc::new(move |track| {
        Some(if track.title == "long-slow" {
            gated_factory(6, provider_gate.clone())
        } else {
            wav_factory(6)
        })
    });
    let harness = harness_with_provider(|_| {}, provider);
    harness
        .api
        .set_queue(replace(&["long-fast", "long-slow"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");
    wait_state(&harness.api, "second load resolving", |state| {
        matches!(state.intent, Intent::Loading { token: 2, .. })
    })
    .await;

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
    let state = wait_state(&harness.api, "live token re-adopted", |state| {
        state.phase == ApiPhase::Playing && matches!(state.intent, Intent::Committed { token: 1 })
    })
    .await;
    assert_eq!(state.queue.index, Some(1));

    {
        *gate.0.lock().expect("gate lock") = false;
        gate.1.notify_all();
    }
}

#[tokio::test]
async fn newer_load_wins_when_a_cancelled_decode_finishes_late() {
    let gate = Arc::new((Mutex::new(true), Condvar::new()));
    let provider_gate = gate.clone();
    let provider: FactoryOverride = Arc::new(move |track| {
        Some(if track.title == "slow" {
            gated_factory(6, provider_gate.clone())
        } else {
            wav_factory(6)
        })
    });
    let harness = harness_with_provider(|_| {}, provider);
    harness
        .api
        .set_queue(replace(&["slow", "fast"]))
        .await
        .expect("set queue");
    tokio::time::sleep(Duration::from_millis(50)).await;
    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");
    let state = wait_state(&harness.api, "newer load committed", |state| {
        state.queue.index == Some(1) && matches!(state.intent, Intent::Committed { token: 2 })
    })
    .await;
    assert_eq!(
        state.track.as_ref().map(|track| track.title.as_str()),
        Some("fast")
    );

    {
        *gate.0.lock().expect("gate lock") = false;
        gate.1.notify_all();
    }
    tokio::time::sleep(Duration::from_millis(250)).await;
    let state = harness.api.player_state().await.expect("state");
    assert!(matches!(state.intent, Intent::Committed { token: 2 }));
    assert_eq!(state.queue.index, Some(1));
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
async fn end_of_queue_pauses_the_live_engine_session() {
    let harness = harness(|_| {});
    harness
        .api
        .set_queue(replace(&["short-track"]))
        .await
        .expect("set queue");
    wait_committed(&harness.api).await;
    let pauses_before = harness.sink.pause_calls();
    let state = drive_until(&harness, "end-of-queue stop", |state| {
        state.intent == Intent::Stopped && state.phase == ApiPhase::Ended
    })
    .await;
    assert_eq!(state.queue.index, Some(0));
    assert!(harness.sink.pause_calls() > pauses_before);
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

#[tokio::test]
async fn a_track_whose_media_cannot_be_reached_says_so() {
    for (kind, code) in [
        (std::io::ErrorKind::NotFound, api::ErrorCode::NotFound),
        (
            std::io::ErrorKind::NotConnected,
            api::ErrorCode::SourceUnreachable,
        ),
    ] {
        let provider: FactoryOverride = Arc::new(move |_| {
            Some(Box::new(move || Err(std::io::Error::new(kind, "shut"))) as SourceFactory)
        });
        let harness = harness_with_provider(|_| {}, provider);
        harness
            .api
            .set_queue(replace(&["track-0"]))
            .await
            .expect("set queue");
        let state = wait_state(&harness.api, "load failed", |state| state.error.is_some()).await;
        assert_eq!(state.error.map(|error| error.code), Some(code), "{kind:?}");
    }
}
