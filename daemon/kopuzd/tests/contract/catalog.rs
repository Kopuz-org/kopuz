//! Catalog pages, discover rows, radio and search on both transports.

use super::*;

/// Neither service is configured in this harness, so both transports must
/// agree on saying so rather than one erroring and the other answering
/// empty -- the failure mode a second implementation would inherit.
#[tokio::test]
async fn catalog_and_radio_report_absence_identically() {
    let pair = spawn_pair().await;

    assert_eq!(
        pair.local.catalog(None).await.err().map(|e| e.code),
        pair.wire.catalog(None).await.err().map(|e| e.code),
    );

    let request = api::CatalogDetailRequest::new(api::CatalogItemKind::Album, "MPRE1");
    assert_eq!(
        pair.local
            .catalog_detail(request.clone())
            .await
            .err()
            .map(|e| e.code),
        pair.wire
            .catalog_detail(request)
            .await
            .err()
            .map(|e| e.code),
    );

    assert_eq!(
        pair.local.radio_stations().await.err().map(|e| e.code),
        pair.wire.radio_stations().await.err().map(|e| e.code),
    );
    assert_eq!(
        pair.local
            .pin_radio_station("st-1".into(), true)
            .await
            .err()
            .map(|e| e.code),
        pair.wire
            .pin_radio_station("st-1".into(), true)
            .await
            .err()
            .map(|e| e.code),
    );

    let url = "file:///nonexistent/registry.json".to_string();
    assert_eq!(
        pair.local
            .validate_radio_registry(url.clone())
            .await
            .err()
            .map(|e| e.code),
        pair.wire
            .validate_radio_registry(url)
            .await
            .err()
            .map(|e| e.code),
    );
}

/// A folder library starts no radio, so "For you" is unavailable rather than an error, on both transports.
#[tokio::test]
async fn for_you_without_track_radio_hides_the_row_on_both_transports() {
    let pair = spawn_pair().await;
    pair.local
        .set_favorite("/lib/seed-0.flac".into(), true)
        .await
        .expect("a like to seed from");
    let hidden = api::ForYou::Unavailable(api::ForYouUnavailable::NoTrackRadio);

    assert_eq!(pair.local.for_you().await, Ok(hidden.clone()));
    assert_eq!(pair.wire.for_you().await, Ok(hidden.clone()));
    assert_eq!(pair.local.refresh_for_you().await, Ok(hidden.clone()));
    assert_eq!(pair.wire.refresh_for_you().await, Ok(hidden));
}

/// A folder library's Discover rows agree on both transports and hold until a refresh, even past a play.
#[tokio::test]
async fn discover_rows_agree_across_transports_and_hold_until_refreshed() {
    let pair = spawn_pair().await;
    let local = config::Source::default();
    let names: Vec<String> = (0..30).map(|n| format!("al-{n}")).collect();
    let tracks: Vec<Track> = names
        .iter()
        .map(|name| Track {
            album_id: name.clone(),
            ..track(&format!("/lib/{name}.flac"))
        })
        .collect();
    pair.database.upsert_tracks(&local, &tracks).await.unwrap();
    let albums: Vec<reader::Album> = names
        .iter()
        .map(|name| reader::Album {
            id: name.clone(),
            title: name.clone(),
            artist: "Ada".into(),
            genre: String::new(),
            year: 0,
            cover_path: None,
            manual_cover: false,
            artist_id: None,
            artist_key: None,
        })
        .collect();
    pair.database.upsert_albums(&local, &albums).await.unwrap();
    let active = pair
        .wire
        .sources()
        .await
        .unwrap()
        .into_iter()
        .find(|source| source.active)
        .expect("an active source");
    assert!(active.capabilities.complete_play_history);

    let first = pair.local.discover_rows().await.unwrap();
    assert_eq!(pair.wire.discover_rows().await, Ok(first.clone()));
    assert!(first.mixes.is_empty());
    assert!(!first.never_played.is_empty());
    let picked = first.never_played[0].id.clone();
    pair.database
        .bump_listen_count(&local, &format!("/lib/{picked}.flac"))
        .await
        .unwrap();

    assert_eq!(
        pair.wire.discover_rows().await,
        Ok(first),
        "held until refreshed"
    );
    let refreshed = pair.wire.refresh_discover_rows().await.unwrap();
    assert!(
        refreshed
            .never_played
            .iter()
            .all(|album| album.id != picked),
        "a played album leaves the row once it is picked again"
    );
    assert_eq!(pair.local.discover_rows().await, Ok(refreshed));
}

/// Opening a page the source does not have fails the same way on both transports.
#[tokio::test]
async fn catalog_pages_agree_across_transports() {
    let pair = spawn_pair().await;

    let active = |sources: Vec<api::SourceInfo>| {
        sources
            .into_iter()
            .find(|source| source.active)
            .expect("an active source")
            .capabilities
    };
    let local = active(pair.local.sources().await.expect("local sources"));
    let wire = active(pair.wire.sources().await.expect("wire sources"));
    assert_eq!(local, wire);
    assert!(local.pages.is_empty(), "a local library declares no pages");

    let request = api::CatalogDetailRequest::page("FEmusic_home");
    let local = pair.local.catalog_detail(request.clone()).await;
    let wire = pair.wire.catalog_detail(request).await;
    assert_eq!(
        local.as_ref().err().map(|e| e.code),
        Some(ErrorCode::Unsupported)
    );
    assert_eq!(local.err().map(|e| e.code), wire.err().map(|e| e.code));
}

/// An unknown filter fails the same way on both transports, not empty on one.
#[tokio::test]
async fn search_filters_agree_across_transports() {
    let pair = spawn_pair().await;

    let plain = api::SearchRequest::new("seed");
    let local = pair
        .local
        .search(plain.clone())
        .await
        .expect("local search");
    let wire = pair.wire.search(plain).await.expect("wire search");
    assert_eq!(local, wire);
    assert!(
        !local.tracks.is_empty(),
        "the plain search still finds rows"
    );
    assert!(local.shelves.is_empty() && local.continuation.is_none());

    let caps = pair
        .wire
        .sources()
        .await
        .expect("sources")
        .into_iter()
        .find(|source| source.active)
        .expect("an active source")
        .capabilities;
    assert!(caps.search_filters.is_empty());

    let filtered = api::SearchRequest::filtered("seed", "songs");
    assert_eq!(
        pair.local
            .search(filtered.clone())
            .await
            .err()
            .map(|e| e.code),
        pair.wire.search(filtered).await.err().map(|e| e.code),
    );
    let local = pair.local.search_suggestions("se".into()).await;
    let wire = pair.wire.search_suggestions("se".into()).await;
    assert_eq!(local.map_err(|e| e.code), wire.map_err(|e| e.code));
}
