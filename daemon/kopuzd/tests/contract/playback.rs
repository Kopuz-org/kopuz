//! Mixes, mute and version switches on both transports.

use super::*;

#[tokio::test]
async fn a_mix_reports_how_it_was_picked_on_both_transports() {
    let pair = spawn_pair().await;
    let request = SetQueueRequest {
        mode: QueueMode::Replace,
        context: QueueContext::MixRadio {
            keys: vec!["/a.wav".into(), "/b.wav".into()],
        },
        start_index: None,
        shuffle: None,
    };

    let local = pair.local.set_queue(request.clone()).await.expect("local");
    let wire = pair.wire.set_queue(request).await.expect("wire");

    assert_eq!(local.basis, Some(api::MixBasis::Metadata));
    assert_eq!(wire.basis, Some(api::MixBasis::Metadata));
    let plain = pair
        .wire
        .set_queue(replace(&["/a.wav"]))
        .await
        .expect("plain queue");
    assert_eq!(plain.basis, None);
}

#[tokio::test]
async fn mute_round_trips_across_transports_and_keeps_the_volume() {
    let pair = spawn_pair().await;
    pair.wire
        .player_command(PlayerCommand::SetVolume { volume: 0.6 })
        .await
        .expect("set volume over the wire");
    pair.wire
        .player_command(PlayerCommand::SetMuted { muted: true })
        .await
        .expect("mute over the wire");
    let local = normalized(pair.local.player_state().await.expect("local state"));
    let wire = normalized(pair.wire.player_state().await.expect("wire state"));
    assert!(wire.muted);
    assert_eq!(wire.volume, 0.6);
    assert_eq!(local, wire);

    pair.local
        .player_command(PlayerCommand::SetMuted { muted: false })
        .await
        .expect("unmute locally");
    let wire = pair.wire.player_state().await.expect("wire state");
    assert!(!wire.muted);
    assert_eq!(wire.volume, 0.6);
}

#[tokio::test]
async fn version_switches_and_their_errors_map_identically() {
    let pair = spawn_pair().await;
    pair.wire
        .set_queue(replace(&["ytm-song:a", "/b.wav"]))
        .await
        .expect("set queue");
    wait_state(&pair.local, "committed", |state| {
        matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    let local = pair.local.player_state().await.expect("local state");
    let wire = pair.wire.player_state().await.expect("wire state");
    let song = local.track.clone().expect("the song plays");
    assert_eq!(song.version(), Some(api::TrackVersion::Song));
    assert_eq!(wire.track, local.track, "the pairing crosses the wire");

    pair.wire
        .player_command(PlayerCommand::SetVersion {
            version: api::TrackVersion::Video,
        })
        .await
        .expect("switch over the wire");
    let state = wait_state(&pair.local, "the video committed", |state| {
        state
            .track
            .as_ref()
            .is_some_and(|t| t.key == "ytm-song:a-video")
            && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    let video = state.track.expect("the video plays");
    assert_eq!(video.version(), Some(api::TrackVersion::Video));
    assert_eq!(
        video.counterpart.as_ref().map(|other| other.key.as_str()),
        Some("ytm-song:a")
    );
    assert_eq!(state.queue.length, 2);
    let queue = pair
        .wire
        .queue_snapshot()
        .await
        .expect("queue over the wire");
    assert_eq!(queue.items[0].key, "ytm-song:a-video");
    assert_eq!(queue.items[1].key, "/b.wav");

    // This pair serves no pictures, and says so the same way on both sides.
    let request = api::VideoRequest {
        key: "ytm-song:a-video".into(),
        start: 0,
        length: Some(1024),
    };
    let local_err = pair
        .local
        .video(request.clone())
        .await
        .expect_err("no video locally");
    let wire_err = pair
        .wire
        .video(request)
        .await
        .expect_err("no video over the wire");
    assert_eq!(local_err.code, ErrorCode::Unsupported);
    assert_eq!(
        (wire_err.code, wire_err.message),
        (local_err.code, local_err.message)
    );

    pair.wire
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");
    wait_state(&pair.local, "the plain track", |state| {
        state.track.as_ref().is_some_and(|t| t.key == "/b.wav")
            && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    let switch = PlayerCommand::SetVersion {
        version: api::TrackVersion::Video,
    };
    let local_err = pair
        .local
        .player_command(switch)
        .await
        .expect_err("no pair locally");
    let wire_err = pair
        .wire
        .player_command(switch)
        .await
        .expect_err("no pair over the wire");
    assert_eq!(local_err.code, ErrorCode::InvalidInput);
    assert_eq!(
        (wire_err.code, wire_err.message),
        (local_err.code, local_err.message)
    );
}

/// Mute is the daemon's: either transport sets it, both read it, and the level to return to is untouched.
#[tokio::test]
async fn mute_is_the_same_on_both_transports() {
    use futures_util::StreamExt;
    let pair = spawn_pair().await;
    let level = pair.local.player_state().await.expect("state").volume;
    assert!(!pair.wire.player_state().await.expect("state").muted);

    pair.wire
        .player_command(PlayerCommand::SetMuted { muted: true })
        .await
        .expect("mute over the wire");
    for state in [
        pair.local.player_state().await.expect("local"),
        pair.wire.player_state().await.expect("wire"),
    ] {
        assert!(state.muted);
        assert_eq!(state.volume, level);
    }
    assert_eq!(
        normalized(pair.local.player_state().await.expect("local")),
        normalized(pair.wire.player_state().await.expect("wire"))
    );

    // Setting a level unmutes, whichever transport asks.
    pair.local
        .player_command(PlayerCommand::SetVolume { volume: 0.25 })
        .await
        .expect("set volume");
    let state = pair.wire.player_state().await.expect("wire");
    assert!((state.muted, state.volume) == (false, 0.25));

    pair.local
        .set_queue(SetQueueRequest {
            mode: QueueMode::Replace,
            context: QueueContext::Album { id: "a".into() },
            start_index: None,
            shuffle: None,
        })
        .await
        .expect("set queue");
    let mut events = pair.wire.events();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut heard = false;
    while !heard {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for a player_state event with the mute and origin"
        );
        pair.wire
            .player_command(PlayerCommand::SetMuted { muted: true })
            .await
            .expect("mute");
        while let Ok(Some(event)) =
            tokio::time::timeout(Duration::from_millis(500), events.next()).await
        {
            if let ApiEvent::PlayerState(state) = event
                && state.muted
                && state.volume == 0.25
                && state.queue.context.is_some()
            {
                heard = true;
                break;
            }
        }
    }
}
