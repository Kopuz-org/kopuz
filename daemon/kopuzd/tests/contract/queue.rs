//! The queue snapshot, its edits and its origin on both transports.

use super::*;

/// The queue snapshot is what a frontend mirrors: the rows in play order plus
/// the permutation behind them. `Insert` and `JumpPhysical` are the two edits
/// a queue view makes that a paged window cannot express.
#[tokio::test]
async fn queue_snapshot_and_edits_agree_across_transports() {
    let pair = spawn_pair().await;

    pair.local
        .set_queue(SetQueueRequest {
            mode: QueueMode::Replace,
            context: QueueContext::Tracks {
                keys: vec!["/lib/a.flac".into(), "/lib/b.flac".into()],
            },
            start_index: Some(0),
            shuffle: Some(false),
        })
        .await
        .expect("seed the queue");

    let local = pair.local.queue_snapshot().await.expect("local snapshot");
    let wire = pair.wire.queue_snapshot().await.expect("wire snapshot");
    assert_eq!(local.items.len(), 2);
    assert_eq!(local.position, Some(0));
    assert_eq!(
        local.items.iter().map(|item| &item.key).collect::<Vec<_>>(),
        wire.items.iter().map(|item| &item.key).collect::<Vec<_>>(),
    );

    pair.wire
        .queue_edit(QueueEdit::Insert {
            index: 1,
            keys: vec!["/lib/c.flac".into()],
        })
        .await
        .expect("insert over the wire");
    let snapshot = pair.local.queue_snapshot().await.expect("snapshot");
    assert_eq!(
        snapshot
            .items
            .iter()
            .map(|item| item.key.as_str())
            .collect::<Vec<_>>(),
        vec!["/lib/a.flac", "/lib/c.flac", "/lib/b.flac"],
    );
    assert_eq!(snapshot.position, Some(0), "the playing track did not move");

    pair.wire
        .queue_edit(QueueEdit::JumpPhysical { index: 2 })
        .await
        .expect("jump over the wire");
    let snapshot = pair.wire.queue_snapshot().await.expect("snapshot");
    assert_eq!(snapshot.position, Some(2));

    let edit = QueueEdit::JumpPhysical { index: 99 };
    assert_eq!(
        pair.local
            .queue_edit(edit.clone())
            .await
            .err()
            .map(|error| error.code),
        pair.wire
            .queue_edit(edit)
            .await
            .err()
            .map(|error| error.code),
    );
}

/// Neither transport may queue nothing and answer success.
#[tokio::test]
async fn a_queue_from_an_unresolved_id_is_refused_identically() {
    let pair = spawn_pair().await;

    for context in [
        QueueContext::Album {
            id: "MPREunknown".into(),
        },
        QueueContext::Playlist {
            id: "PLunsaved".into(),
        },
    ] {
        let request = SetQueueRequest {
            mode: QueueMode::Replace,
            context: context.clone(),
            start_index: Some(0),
            shuffle: Some(false),
        };
        let local = pair.local.set_queue(request.clone()).await.err();
        let wire = pair.wire.set_queue(request).await.err();
        assert!(local.is_some(), "{context:?}");
        assert_eq!(local.map(|e| e.code), wire.map(|e| e.code), "{context:?}");
    }
    let snapshot = pair.local.queue_snapshot().await.expect("snapshot");
    assert!(snapshot.items.is_empty(), "nothing was queued");
}

/// With shuffle on, both transports list the rows in play order and `shuffle_order` maps them back.
#[tokio::test]
async fn shuffled_snapshot_is_play_order_on_both_transports() {
    let pair = spawn_pair().await;
    let keys: Vec<String> = (0..8).map(|i| format!("/lib/s{i}.flac")).collect();
    pair.local
        .set_queue(SetQueueRequest {
            mode: QueueMode::Replace,
            context: QueueContext::Tracks { keys: keys.clone() },
            start_index: Some(0),
            shuffle: Some(true),
        })
        .await
        .expect("seed a shuffled queue");

    let local = pair.local.queue_snapshot().await.expect("local snapshot");
    let wire = pair.wire.queue_snapshot().await.expect("wire snapshot");
    assert!(local.shuffle);
    assert_eq!(local, wire);
    assert_eq!(local.shuffle_order.len(), keys.len());
    for (position, physical) in local.shuffle_order.iter().enumerate() {
        assert_eq!(local.items[position].key, keys[*physical as usize]);
    }
    let window = pair
        .wire
        .queue_window(Page::default())
        .await
        .expect("window");
    assert_eq!(
        window
            .items
            .iter()
            .map(|i| &i.track.key)
            .collect::<Vec<_>>(),
        wire.items.iter().map(|t| &t.key).collect::<Vec<_>>(),
        "the window and the snapshot agree on play order"
    );
}

/// "Playing from" is the daemon's: whoever built the queue, every transport reads the same origin, and a raw track list has none.
#[tokio::test]
async fn a_queue_origin_is_the_same_on_both_transports() {
    let pair = spawn_pair().await;
    let from = |mode, context| SetQueueRequest {
        mode,
        context,
        start_index: None,
        shuffle: None,
    };
    let origin = async |api: &LocalApi| api.player_state().await.expect("state").queue.context;

    let album = QueueContext::Album { id: "a".into() };
    pair.wire
        .set_queue(from(QueueMode::Replace, album.clone()))
        .await
        .expect("set queue over the wire");
    assert_eq!(origin(&pair.local).await, Some(album.clone()));
    assert_eq!(
        pair.wire.player_state().await.expect("state").queue.context,
        Some(album.clone())
    );
    let local = pair.local.queue_snapshot().await.expect("local snapshot");
    let wire = pair.wire.queue_snapshot().await.expect("wire snapshot");
    assert_eq!(local.context, Some(album.clone()));
    assert_eq!(local, wire);

    // Edits and appended tracks leave it alone, whichever transport made them.
    pair.wire
        .set_queue(from(
            QueueMode::Append,
            QueueContext::Tracks {
                keys: vec!["/lib/extra.flac".into()],
            },
        ))
        .await
        .expect("append over the wire");
    pair.local
        .queue_edit(QueueEdit::Move { from: 2, to: 0 })
        .await
        .expect("move");
    assert_eq!(
        pair.wire.queue_snapshot().await.expect("snapshot").context,
        Some(album)
    );

    let playlist = QueueContext::Playlist { id: "p".into() };
    pair.local
        .set_queue(from(QueueMode::Replace, playlist.clone()))
        .await
        .expect("set queue");
    assert_eq!(
        pair.wire.queue_snapshot().await.expect("snapshot").context,
        Some(playlist)
    );

    let radio = QueueContext::Radio {
        station_id: "s".into(),
        stream_id: "st".into(),
    };
    pair.wire
        .set_queue(from(QueueMode::Replace, radio.clone()))
        .await
        .expect("set queue");
    assert_eq!(
        pair.local.queue_snapshot().await.expect("snapshot").context,
        Some(radio)
    );

    pair.wire
        .set_queue(replace(&["/lib/raw-0", "/lib/raw-1"]))
        .await
        .expect("set queue");
    assert_eq!(origin(&pair.local).await, None);
    wait_state(&pair.local, "committed", |state| {
        matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    let local = normalized(pair.local.player_state().await.expect("state"));
    assert_eq!(
        local,
        normalized(pair.wire.player_state().await.expect("state"))
    );
}

/// The upcoming edits are one daemon command each; both transports must land them on the same queue.
#[tokio::test]
async fn upcoming_edits_agree_across_transports() {
    let pair = spawn_pair().await;
    let keys: Vec<String> = (0..12).map(|i| format!("/lib/u{i:02}.flac")).collect();
    pair.local
        .set_queue(SetQueueRequest {
            mode: QueueMode::Replace,
            context: QueueContext::Tracks { keys: keys.clone() },
            start_index: Some(0),
            shuffle: Some(false),
        })
        .await
        .expect("seed the queue");
    pair.wire
        .queue_edit(QueueEdit::Jump { index: 2 })
        .await
        .expect("jump over the wire");

    let mut events = pair.session.subscribe();
    pair.wire
        .queue_edit(QueueEdit::ShuffleUpcoming)
        .await
        .expect("shuffle over the wire");
    pair.local
        .queue_edit(QueueEdit::ShuffleUpcoming)
        .await
        .expect("shuffle locally");
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut queue_changes = 0;
    while let Ok(event) = events.try_recv() {
        if matches!(event, api::ApiEvent::QueueChanged { .. }) {
            queue_changes += 1;
        }
    }
    assert_eq!(queue_changes, 2, "each edit publishes the queue once");
    let local = pair.local.queue_snapshot().await.expect("local snapshot");
    let wire = pair.wire.queue_snapshot().await.expect("wire snapshot");
    for snapshot in [&local, &wire] {
        let got: Vec<String> = snapshot.items.iter().map(|i| i.key.clone()).collect();
        assert_eq!(
            got[..3],
            keys[..3],
            "history and the playing track stay put"
        );
        assert_eq!(snapshot.position, Some(2));
        let mut rest = got[3..].to_vec();
        rest.sort();
        assert_eq!(rest, keys[3..], "the same tracks, reordered");
    }
    assert_eq!(
        local.items.iter().map(|i| &i.key).collect::<Vec<_>>(),
        wire.items.iter().map(|i| &i.key).collect::<Vec<_>>(),
    );

    pair.wire
        .queue_edit(QueueEdit::ReplaceUpcoming {
            keys: vec!["/lib/x.flac".into(), "/lib/y.flac".into()],
        })
        .await
        .expect("replace over the wire");
    let mut expected = keys[..3].to_vec();
    expected.extend(["/lib/x.flac".to_string(), "/lib/y.flac".to_string()]);
    for snapshot in [
        pair.local.queue_snapshot().await.expect("local snapshot"),
        pair.wire.queue_snapshot().await.expect("wire snapshot"),
    ] {
        let got: Vec<String> = snapshot.items.iter().map(|i| i.key.clone()).collect();
        assert_eq!(got, expected);
    }

    pair.wire
        .queue_edit(QueueEdit::ClearUpcoming)
        .await
        .expect("clear over the wire");
    let snapshot = pair.local.queue_snapshot().await.expect("snapshot");
    assert_eq!(snapshot.items.len(), 3);
    assert_eq!(snapshot.position, Some(2));

    // With nothing upcoming both transports accept the edit and neither publishes.
    let rev = pair.local.player_state().await.expect("state").rev;
    for edit in [
        QueueEdit::ClearUpcoming,
        QueueEdit::ShuffleUpcoming,
        QueueEdit::ReplaceUpcoming { keys: Vec::new() },
    ] {
        let local = pair
            .local
            .queue_edit(edit.clone())
            .await
            .expect("local no-op");
        let wire = pair.wire.queue_edit(edit).await.expect("wire no-op");
        assert_eq!((local.rev, wire.rev), (rev, rev));
    }
}
