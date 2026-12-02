//! Queue edits, anchors and seeks while a crossfade runs.

use super::*;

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
