//! Reads, commands, errors and events map the same over both transports.

use super::*;

#[tokio::test]
async fn plugins_are_not_installed_or_removed_over_tcp() {
    let pair = spawn_pair().await;
    let refused = |error: ApiError| {
        assert_eq!(error.code, ErrorCode::Unsupported);
        assert!(
            error.message.contains("only from this computer"),
            "{error:?}"
        );
    };
    refused(
        pair.tcp
            .install_plugin("internet-archive".into(), vec!["archive.org".into()])
            .await
            .expect_err("install over tcp"),
    );
    refused(
        pair.tcp
            .uninstall_plugin("internet-archive".into())
            .await
            .expect_err("uninstall over tcp"),
    );
}

#[tokio::test]
async fn reads_agree_between_local_and_wire() {
    let pair = spawn_pair().await;
    let ack = pair
        .wire
        .set_queue(replace(&["/a.wav", "/b.wav", "/c.wav"]))
        .await
        .expect("set queue over http");
    assert!(ack.rev > 0);
    wait_state(&pair.local, "committed", |state| {
        state.phase == Phase::Playing && matches!(state.intent, Intent::Committed { .. })
    })
    .await;

    let local_state = normalized(pair.local.player_state().await.expect("local state"));
    let wire_state = normalized(pair.wire.player_state().await.expect("wire state"));
    assert_eq!(local_state, wire_state);

    let local_window = pair
        .local
        .queue_window(Page::default())
        .await
        .expect("local window");
    let wire_window = pair
        .wire
        .queue_window(Page::default())
        .await
        .expect("wire window");
    assert_eq!(local_window, wire_window);
    assert_eq!(wire_window.total, 3);
}

#[tokio::test]
async fn commands_and_errors_map_identically() {
    let pair = spawn_pair().await;
    pair.wire
        .set_queue(replace(&["/a.wav", "/b.wav"]))
        .await
        .expect("set queue");
    wait_state(&pair.local, "committed", |state| {
        matches!(state.intent, Intent::Committed { .. })
    })
    .await;

    pair.wire
        .player_command(PlayerCommand::SetMode {
            shuffle: None,
            loop_mode: Some(LoopMode::Queue),
        })
        .await
        .expect("set mode over the wire");
    let state = pair.local.player_state().await.expect("state");
    assert_eq!(state.queue.loop_mode, LoopMode::Queue);

    let local_err = pair
        .local
        .queue_edit(QueueEdit::Remove { index: 0 })
        .await
        .expect_err("guarded locally");
    let wire_err = pair
        .wire
        .queue_edit(QueueEdit::Remove { index: 0 })
        .await
        .expect_err("guarded over http");
    assert_eq!(local_err.code, ErrorCode::InvalidInput);
    assert_eq!(wire_err.code, local_err.code);
    assert_eq!(wire_err.message, local_err.message);

    let local_page = pair
        .local
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("tracks locally");
    let wire_page = pair
        .wire
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("tracks over the wire");
    assert_eq!(local_page, wire_page);
    assert_eq!(wire_page.total, 2);
}

#[tokio::test]
async fn subscribe_stream_delivers_typed_events() {
    use futures_util::StreamExt;
    let pair = spawn_pair().await;
    let mut events = pair.wire.events();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut saw_queue_changed = false;
    let mut saw_player_state = false;
    while !(saw_queue_changed && saw_player_state) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for Subscribe events"
        );
        pair.wire
            .player_command(PlayerCommand::SetMode {
                shuffle: Some(true),
                loop_mode: None,
            })
            .await
            .expect("set mode");
        while let Ok(Some(event)) =
            tokio::time::timeout(Duration::from_millis(500), events.next()).await
        {
            match event {
                ApiEvent::QueueChanged { .. } => saw_queue_changed = true,
                ApiEvent::PlayerState(state) if state.queue.shuffle => saw_player_state = true,
                _ => {}
            }
            if saw_queue_changed && saw_player_state {
                break;
            }
        }
    }
}

/// The TCP transport is the same API with no credentials: a client that
/// presents nothing is served, and reads agree with the socket.
#[tokio::test]
async fn the_tcp_transport_serves_a_client_without_a_token() {
    let pair = spawn_pair().await;

    let over_socket = pair.wire.player_state().await.expect("socket");
    let over_tcp = pair.tcp.player_state().await.expect("tcp without a token");
    assert_eq!(over_socket, over_tcp);
}

/// The other half of the UNAVAILABLE split: tonic raises that code itself
/// when it cannot reach the socket, and the daemon sends it for a media
/// server that did not answer. A frontend has to tell those apart to know
/// whether to show "kopuzd is not running" or "your server is down".
#[tokio::test]
async fn a_missing_daemon_is_not_reported_as_a_dead_media_server() {
    let dir = tempfile::tempdir().expect("tempdir");
    let never_bound = dir.path().join("kopuzd.sock");
    let api = client::GrpcApi::new(&never_bound).expect("client builds");

    let error = api.player_state().await.expect_err("nothing is listening");
    assert_eq!(
        error.code,
        ErrorCode::DaemonGone,
        "a socket with no daemon behind it is DaemonGone, not SourceUnreachable"
    );
}

#[tokio::test]
async fn both_transports_shake_hands_on_this_revision() {
    let pair = spawn_pair().await;

    for handshake in [pair.local.handshake().await, pair.wire.handshake().await] {
        match handshake.expect("status") {
            api::Handshake::Ready(status) => assert_eq!(status.proto_revision, api::WIRE_REVISION),
            mismatched => panic!("{mismatched:?}"),
        }
    }
}
