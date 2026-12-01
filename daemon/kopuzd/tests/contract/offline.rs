//! The internet going down, offline mode and the offline cache.

use super::*;

/// A source across the internet going quiet while the checks fail too is the internet down, on both transports, and a switch back to it is refused.
#[tokio::test]
async fn the_internet_going_down_reaches_both_transports_and_refuses_a_switch() {
    use futures_util::StreamExt;
    let pair = spawn_pair().await;
    for api in [&pair.local as &dyn KopuzApi, &pair.wire] {
        assert_eq!(
            api.network_status().await,
            Ok(api::NetworkStatus::default())
        );
    }
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        format!("http://{}/", listener.local_addr().expect("address"))
    };
    let report = pair
        .wire
        .edit_config(vec![config::SettingsEdit::System(
            config::SystemEdit::ConnectivityCheckUrls(vec![closed]),
        )])
        .await
        .expect("edit");
    assert_eq!(report.outcomes, [api::EditOutcome::Applied]);
    let far = pair
        .wire
        .upsert_source(api::SourceDraft {
            name: "Far away".into(),
            service: "jellyfin".into(),
            values: vec![api::FieldValue::new("url", "https://jellyfin.invalid")],
            ..Default::default()
        })
        .await
        .expect("add");
    pair.wire
        .provision_credentials(api::CredentialProvision {
            server_id: far.id.clone(),
            secret: "token".into(),
            user_id: Some("ada".into()),
            browser: None,
        })
        .await
        .expect("sign in");
    let mut events = pair.wire.events();

    assert_eq!(
        pair.wire.validate_source(far.id.clone()).await,
        Ok(api::SourceState::Offline)
    );

    let down = tokio::time::timeout(Duration::from_secs(20), async {
        while let Some(event) = events.next().await {
            if let ApiEvent::NetworkStatus(status) = event {
                return status;
            }
        }
        panic!("the event stream ended");
    })
    .await
    .expect("the check ran");
    assert!(down.internet_down);
    assert_eq!(
        down.left_source, None,
        "the active folder library needs no move"
    );
    assert_eq!(pair.local.network_status().await, Ok(down));
    let refused = pair
        .wire
        .switch_source(far.id)
        .await
        .expect_err("the internet is down");
    assert_eq!(refused.reason, Some(api::ErrorReason::NetworkDown));
}

/// Offline mode is the same daemon state on both transports: entered and left by either, heard by both.
#[tokio::test]
async fn offline_mode_is_set_and_heard_on_both_transports() {
    use futures_util::StreamExt;
    let pair = spawn_pair().await;
    let mut events = pair.local.events();

    let on = pair.wire.set_offline(true).await.expect("enter");
    assert_eq!(on.offline_mode, api::OfflineMode::Requested);
    for api in [&pair.local as &dyn KopuzApi, &pair.wire] {
        assert_eq!(api.network_status().await, Ok(on.clone()));
    }
    let heard = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(event) = events.next().await {
            if let ApiEvent::NetworkStatus(status) = event {
                return status;
            }
        }
        panic!("the event stream ended");
    })
    .await
    .expect("published");
    assert_eq!(heard, on);

    let off = pair.local.set_offline(false).await.expect("leave");
    assert_eq!(off, api::NetworkStatus::default());
    assert_eq!(pair.wire.network_status().await, Ok(off));
}

/// The offline cache's status and its clearing answer alike on both transports, and neither touches a download.
#[tokio::test]
async fn the_offline_cache_answers_alike_on_both_transports() {
    let pair = spawn_pair().await;
    let local = pair.local.offline_cache_status().await.expect("local");
    assert_eq!(pair.wire.offline_cache_status().await, Ok(local));
    assert_eq!(local.used_bytes, 0);
    assert_eq!(local.max_bytes, config::DEFAULT_OFFLINE_CACHE_MAX_BYTES);

    pair.wire.clear_offline_cache().await.expect("wire clear");
    pair.local.clear_offline_cache().await.expect("local clear");
    assert_eq!(pair.wire.offline_cache_status().await, Ok(local));
}

/// The `offline` filter rides the wire and keeps to rows with a copy, a downloaded one included.
#[tokio::test]
async fn the_offline_filter_agrees_on_both_transports() {
    let pair = spawn_pair().await;
    let copy = pair._dir.path().join("seed-0.flac");
    std::fs::write(&copy, b"audio").expect("a copy");
    pair.database
        .set_offline_track("/lib/seed-0.flac", Some(&copy.to_string_lossy()))
        .await
        .expect("registered");
    let everything = Page {
        offset: 0,
        limit: 100,
    };
    for offline in [Some(true), Some(false)] {
        let filter = TrackFilter {
            offline,
            ..Default::default()
        };
        let local = pair
            .local
            .tracks(filter.clone(), everything)
            .await
            .expect("local");
        let wire = pair.wire.tracks(filter, everything).await.expect("wire");
        assert_eq!(local, wire, "{offline:?}");
        let keys: Vec<&str> = wire.items.iter().map(|row| row.key.as_str()).collect();
        match offline {
            Some(true) => assert_eq!(keys, ["/lib/seed-0.flac"]),
            _ => assert_eq!(keys, ["/lib/seed-1.flac"]),
        }
    }
    let albums = api::AlbumQuery {
        offline: Some(true),
        ..Default::default()
    };
    assert_eq!(
        pair.local.albums(albums.clone(), everything).await,
        pair.wire.albums(albums, everything).await
    );
    let artists = api::ArtistQuery {
        offline: Some(true),
        ..Default::default()
    };
    assert_eq!(
        pair.local.artists(artists.clone(), everything).await,
        pair.wire.artists(artists, everything).await
    );
}
