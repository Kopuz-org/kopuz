use super::*;

/// Every edit variant crosses the wire, so the same batch earns the same outcomes and leaves the same view on either transport.
#[tokio::test]
async fn config_view_and_edits_agree_across_transports() {
    let pair = spawn_pair().await;

    let local_view = pair.local.config().await.expect("local view");
    let wire_view = pair.wire.config().await.expect("wire view");
    // The whole config surface has to survive the proto round trip for
    // these to be equal, so this is the guard on every field mapping.
    assert_eq!(local_view, wire_view);

    let edits = config::edit_samples();
    let wire = pair
        .wire
        .edit_config(edits.clone())
        .await
        .expect("wire edit");
    let local = pair
        .local
        .edit_config(edits.clone())
        .await
        .expect("local edit");
    assert_eq!(wire.outcomes.len(), edits.len());
    assert_eq!(local.outcomes, wire.outcomes);
    for (edit, outcome) in edits.iter().zip(&wire.outcomes) {
        let owned = config::SettingKey::of(edit).daemon_owned();
        assert_eq!(
            matches!(outcome, api::EditOutcome::Invalid { .. }),
            owned,
            "{edit:?}: {outcome:?}"
        );
    }
    assert_eq!(
        local.view, wire.view,
        "a no-op repeat leaves the view as is"
    );
    assert_eq!(pair.wire.config().await.expect("wire view"), local.view);
    assert_eq!(pair.tcp.config().await.expect("tcp view"), local.view);
}

#[tokio::test]
async fn edit_config_touches_only_named_keys_across_transports() {
    let pair = spawn_pair().await;
    let mut events = pair.session.subscribe();
    let stale = pair.wire.config().await.expect("wire view");

    let other = pair
        .local
        .edit_config(vec![config::SettingsEdit::Playback(
            config::PlaybackEdit::CrossfadeSeconds(7),
        )])
        .await
        .expect("local edit");
    assert_eq!(other.view.settings.playback.crossfade_seconds, 7);
    assert!(other.view.revision > stale.revision);

    // The wire client never saw the crossfade change; its edits must not undo it.
    let written = pair
        .wire
        .edit_config(vec![
            config::SettingsEdit::Ui(config::UiEdit::Theme("nord".into())),
            config::SettingsEdit::Library(config::LibraryEdit::OfflineQuality(
                config::OfflineQuality::Kbps160,
            )),
        ])
        .await
        .expect("wire edit")
        .view;
    assert_eq!(written.settings.ui.theme, "nord");
    assert_eq!(written.settings.playback.crossfade_seconds, 7);
    assert_eq!(
        written.settings.library.offline_quality,
        config::OfflineQuality::Kbps160
    );
    assert_eq!(
        written.revision,
        other.view.revision + 1,
        "one batch, one save"
    );
    assert_eq!(pair.local.config().await.expect("local view"), written);
    assert_eq!(pair.tcp.config().await.expect("tcp view"), written);

    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(ApiEvent::ConfigChanged { revision }) = events.recv().await
                && revision == written.revision
            {
                break;
            }
        }
    })
    .await
    .expect("config-changed event carries the view revision");

    let refused = vec![
        config::SettingsEdit::Playback(config::PlaybackEdit::CrossfadeSeconds(13)),
        config::SettingsEdit::Lyrics(config::LyricsEdit::LyricsDepthBlurStrength(5)),
        config::SettingsEdit::Spotify(config::SpotifyEdit::SpotifyBrowser(Some("x".into()))),
        config::SettingsEdit::Downloads(config::DownloadsEdit::DownloaderOutputDir("/x".into())),
    ];
    let local = pair
        .local
        .edit_config(refused.clone())
        .await
        .expect("local answers");
    let wire = pair.wire.edit_config(refused).await.expect("wire answers");
    assert_eq!(local.outcomes, wire.outcomes);
    assert!(
        local
            .outcomes
            .iter()
            .all(|outcome| matches!(outcome, api::EditOutcome::Invalid { .. })),
        "{:?}",
        local.outcomes
    );
    assert_eq!(local.view, written, "refused edits change nothing");
    assert_eq!(wire.view, written);
}

/// A description the source cannot keep is refused whole, not half-applied as a rename.
#[tokio::test]
async fn a_playlist_edit_needs_details_to_push_them() {
    let pair = spawn_pair().await;
    let id = pair
        .wire
        .create_playlist("Edited".into(), Vec::new())
        .await
        .expect("create");

    pair.wire
        .edit_playlist(
            id.clone(),
            api::PlaylistEdit {
                name: Some("Edited over the wire".into()),
                ..Default::default()
            },
        )
        .await
        .expect("a name alone is a rename");
    for side in [&pair.local as &dyn KopuzApi, &pair.wire] {
        let refused = side
            .edit_playlist(
                id.clone(),
                api::PlaylistEdit {
                    name: Some("Never applied".into()),
                    description: Some("notes".into()),
                    privacy: Some(api::PlaylistPrivacy::Private),
                },
            )
            .await
            .expect_err("a local playlist has no details");
        assert_eq!(refused.code, ErrorCode::Unsupported);
    }

    let catalog = pair.local.playlists().await.expect("catalog");
    let playlist = catalog
        .playlists
        .iter()
        .find(|playlist| playlist.id == id)
        .expect("still there");
    assert_eq!(playlist.name, "Edited over the wire");
}

/// A tag edit files what a rescan of the file would, splits no names, and leaves no emptied album or artist behind.
#[tokio::test]
async fn a_tag_edit_files_what_a_rescan_would() {
    let pair = spawn_pair().await;
    let music = pair._dir.path().join("music");
    std::fs::create_dir_all(&music).expect("music dir");
    std::fs::write(music.join("one.wav"), wav_bytes(1)).expect("write wav");
    pair.wire
        .set_source_settings(
            "local".into(),
            vec![api::FieldValue::new(
                "directories",
                api::encode_directories(&[music.to_string_lossy().into_owned()]),
            )],
        )
        .await
        .expect("point the library at the temp dir");
    run_scan(&pair).await;
    let key = pair
        .wire
        .tracks(TrackFilter::default(), Page::default())
        .await
        .expect("tracks")
        .items
        .into_iter()
        .find(|track| track.title.contains("one"))
        .expect("the scanned file")
        .key;

    pair.wire
        .update_track_metadata(api::TrackMetadataPatch {
            key,
            artist: Some("Ada, Bob".into()),
            album: Some("Edited".into()),
            ..Default::default()
        })
        .await
        .expect("edit the tags");

    let edited = shelves(&pair.local).await;
    assert_eq!(
        edited,
        (vec!["Ada, Bob".to_string()], vec!["Edited".to_string()]),
        "one artist, no split, and the emptied album and its artist are gone"
    );
    assert_eq!(shelves(&pair.wire).await, edited);
    run_scan(&pair).await;
    assert_eq!(
        shelves(&pair.local).await,
        edited,
        "a rescan of the edited file files the same"
    );
}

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

#[tokio::test]
async fn undo_replace_agrees_across_transports() {
    let pair = spawn_pair().await;
    let replace = |keys: &[&str]| SetQueueRequest {
        mode: QueueMode::Replace,
        context: QueueContext::Tracks {
            keys: keys.iter().map(|key| (*key).to_string()).collect(),
        },
        start_index: Some(0),
        shuffle: Some(false),
    };

    pair.local
        .set_queue(replace(&["/lib/a.flac", "/lib/b.flac"]))
        .await
        .expect("queue A");
    pair.local
        .set_queue(replace(&["/lib/c.flac"]))
        .await
        .expect("queue B");

    pair.wire
        .queue_edit(QueueEdit::UndoReplace)
        .await
        .expect("undo over the wire");
    let snapshot = pair.local.queue_snapshot().await.expect("snapshot");
    assert_eq!(
        snapshot
            .items
            .iter()
            .map(|item| item.key.as_str())
            .collect::<Vec<_>>(),
        vec!["/lib/a.flac", "/lib/b.flac"],
    );

    let error = pair
        .wire
        .queue_edit(QueueEdit::UndoReplace)
        .await
        .expect_err("nothing left to put back");
    assert_eq!(error.code, api::ErrorCode::NotFound);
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
