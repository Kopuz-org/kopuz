//! Offline mode and the songs fetched ahead for it.

use super::*;

/// Records what a prefetch asked for, and answers with a few bytes.
#[derive(Default)]
struct AskedFor(Mutex<Vec<String>>);

#[async_trait::async_trait]
impl crate::offline_cache::Fetch for AskedFor {
    async fn fetch(
        &self,
        request: &crate::offline_cache::PrefetchRequest,
    ) -> Result<server::stream::stream_buffer::Captured, String> {
        self.0.lock().expect("asked").push(request.item_id.clone());
        Ok(server::stream::stream_buffer::Captured {
            bytes: b"audio".to_vec(),
            content_type: Some("audio/webm".into()),
        })
    }
}

/// The network is gone, so every prefetch fails.
struct Unreachable;

#[async_trait::async_trait]
impl crate::offline_cache::Fetch for Unreachable {
    async fn fetch(
        &self,
        _: &crate::offline_cache::PrefetchRequest,
    ) -> Result<server::stream::stream_buffer::Captured, String> {
        Err("unreachable".into())
    }
}

async fn cached_harness(
    fetcher: Arc<dyn crate::offline_cache::Fetch>,
) -> (Harness, crate::OfflineIndex, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = db::init(&dir.path().join("cache.db")).await.expect("db");
    let cache = crate::offline_cache::OfflineCache::load_with(
        &db,
        dir.path().join("cache"),
        &config::Settings::default(),
        fetcher,
    )
    .await
    .expect("cache");
    let offline = crate::OfflineIndex::default().with_cache(cache);
    let mut services = PlaybackServices {
        offline: offline.clone(),
        ..Default::default()
    };
    services.settings.playback.crossfade_seconds = 0;
    let harness = spawn_harness(
        services,
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    harness
        .api
        .session
        .set_sources(active_on(config::Source::Server("yt".into())));
    (harness, offline, dir)
}

#[tokio::test]
async fn the_song_after_this_one_in_shuffled_play_order_is_fetched_ahead() {
    let fetcher = Arc::new(AskedFor::default());
    let (harness, offline, _dir) = cached_harness(fetcher.clone()).await;
    let keys = ["ytm-a", "ytm-b", "ytm-c", "ytm-d", "ytm-e", "ytm-f"];
    harness
        .api
        .set_queue(SetQueueRequest {
            shuffle: Some(true),
            ..replace(&keys)
        })
        .await
        .expect("queue");
    wait_committed(&harness.api).await;
    let snapshot = harness.api.queue_snapshot().await.expect("snapshot");
    assert!(snapshot.shuffle);
    let position = snapshot.position.expect("a position") as usize;
    let next = snapshot.items[position + 1].key.clone();

    let changed = offline.cache().changed();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !offline.cache().contains(&next) {
            changed.notified().await;
        }
    })
    .await
    .expect("the next song is kept");

    assert_eq!(
        *fetcher.0.lock().expect("asked"),
        std::slice::from_ref(&next)
    );
    let current = &snapshot.items[position].key;
    assert!(
        !offline.cache().contains(current),
        "nothing fetched it twice"
    );
    let rows = harness.api.queue_snapshot().await.expect("snapshot");
    assert!(rows.items[position + 1].cached, "its row says so");
}

#[tokio::test]
async fn offline_mode_queues_only_what_plays_offline_and_refuses_the_rest() {
    let (harness, offline, _dir) = cached_harness(Arc::new(AskedFor::default())).await;
    offline
        .cache()
        .store(
            "ytm-kept",
            "yt",
            server::stream::stream_buffer::Captured {
                bytes: b"audio".to_vec(),
                content_type: Some("audio/webm".into()),
            },
        )
        .await
        .expect("cached");
    offline.set_offline_mode(true);

    harness
        .api
        .set_queue(SetQueueRequest {
            start_index: Some(1),
            ..replace(&["ytm-gone", "ytm-kept", "/music/file.flac", "ytm-lost"])
        })
        .await
        .expect("queue");
    let queued: Vec<String> = harness
        .api
        .queue_snapshot()
        .await
        .expect("snapshot")
        .items
        .into_iter()
        .map(|row| row.key)
        .collect();
    assert_eq!(queued, ["ytm-kept", "/music/file.flac"]);

    let refused = harness
        .api
        .set_queue(replace(&["ytm-gone", "ytm-lost"]))
        .await
        .expect_err("nothing plays offline");
    assert_eq!(refused.reason, Some(api::ErrorReason::OfflineMode));
    assert_eq!(refused.code, ErrorCode::SourceUnreachable);

    offline.set_offline_mode(false);
    harness
        .api
        .set_queue(replace(&["ytm-gone", "ytm-lost"]))
        .await
        .expect("online again, everything queues");
}

#[tokio::test]
async fn offline_mode_refuses_a_jump_to_a_queued_song_without_a_copy() {
    let (harness, offline, _dir) = cached_harness(Arc::new(Unreachable)).await;
    harness
        .api
        .set_queue(replace(&["/music/first.flac", "ytm-gone"]))
        .await
        .expect("queued while online");
    wait_committed(&harness.api).await;
    offline.set_offline_mode(true);
    let before = harness.api.queue_snapshot().await.expect("snapshot");

    for edit in [
        QueueEdit::Jump { index: 1 },
        QueueEdit::JumpPhysical { index: 1 },
    ] {
        let refused = harness
            .api
            .queue_edit(edit.clone())
            .await
            .expect_err("the song has no copy");
        assert_eq!(
            refused.reason,
            Some(api::ErrorReason::OfflineMode),
            "{edit:?}"
        );
    }

    let after = harness.api.queue_snapshot().await.expect("snapshot");
    assert_eq!(after.position, before.position, "the pointer stays");
    assert_eq!(harness.api.player_state().await.expect("state").error, None);
}

#[tokio::test]
async fn offline_mode_refuses_a_chosen_song_without_a_copy_rather_than_play_another() {
    let (harness, offline, _dir) = cached_harness(Arc::new(Unreachable)).await;
    offline
        .cache()
        .store(
            "ytm-kept",
            "yt",
            server::stream::stream_buffer::Captured {
                bytes: b"audio".to_vec(),
                content_type: Some("audio/webm".into()),
            },
        )
        .await
        .expect("cached");
    offline.set_offline_mode(true);
    harness
        .api
        .set_queue(SetQueueRequest {
            start_index: Some(1),
            ..replace(&["/music/first.flac", "ytm-kept"])
        })
        .await
        .expect("a song with a copy plays");
    wait_committed(&harness.api).await;
    let before = harness.api.queue_snapshot().await.expect("snapshot");

    for (keys, start) in [
        (&["ytm-kept", "ytm-gone", "/music/next.flac"][..], 1),
        (&["ytm-gone", "ytm-kept"][..], 0),
        (&["ytm-kept", "ytm-gone"][..], 1),
    ] {
        let refused = harness
            .api
            .set_queue(SetQueueRequest {
                start_index: Some(start),
                ..replace(keys)
            })
            .await
            .expect_err("the chosen song has no copy");
        assert_eq!(
            refused.reason,
            Some(api::ErrorReason::OfflineMode),
            "{keys:?}"
        );
    }

    let after = harness.api.queue_snapshot().await.expect("snapshot");
    let keys = |snapshot: &api::QueueSnapshot| -> Vec<String> {
        snapshot.items.iter().map(|row| row.key.clone()).collect()
    };
    assert_eq!(keys(&after), keys(&before), "the queue is left as it was");
    assert_eq!(after.position, before.position, "nothing else started");
}

#[tokio::test]
async fn offline_mode_steps_over_queued_songs_without_a_copy() {
    // A fetch that never lands, so no prefetch gives the skipped song a copy.
    let (harness, offline, _dir) = cached_harness(Arc::new(Unreachable)).await;
    offline
        .cache()
        .store(
            "ytm-kept",
            "yt",
            server::stream::stream_buffer::Captured {
                bytes: b"audio".to_vec(),
                content_type: Some("audio/webm".into()),
            },
        )
        .await
        .expect("cached");
    harness
        .api
        .set_queue(replace(&["/music/first.flac", "ytm-gone", "ytm-kept"]))
        .await
        .expect("queue");
    wait_committed(&harness.api).await;
    offline.set_offline_mode(true);

    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");

    let state = wait_state(&harness.api, "the cached song", |state| {
        state
            .track
            .as_ref()
            .is_some_and(|track| track.key == "ytm-kept")
    })
    .await;
    assert_eq!(state.queue.index, Some(2), "ytm-gone was stepped over");
}
