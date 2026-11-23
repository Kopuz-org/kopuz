//! A server's play counts and ratings beside kopuz's own counts.

use db::{ServerTrackStats, Source};

/// The directory lives as long as the returned guard.
fn unique_db() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kopuz.db");
    (dir, path)
}

fn stat(key: &str, plays: Option<u32>, last: Option<i64>, rating: Option<u8>) -> ServerTrackStats {
    ServerTrackStats {
        track_key: key.into(),
        play_count: plays,
        last_played_at: last,
        rating,
    }
}

async fn bump(db: &db::Db, source: &Source, key: &str, times: usize) {
    for _ in 0..times {
        db.bump_listen_count(source, key).await.unwrap();
    }
}

#[tokio::test]
async fn the_higher_count_wins_and_counts_are_never_summed() {
    let (_dir, path) = unique_db();
    let db = db::init(&path).await.unwrap();
    let source = Source::Server("nav".into());

    // `a`: the server saw more (other clients). `b`: kopuz played it since the last sync.
    bump(&db, &source, "a", 2).await;
    bump(&db, &source, "b", 4).await;
    db.replace_server_track_stats(
        &source,
        &[
            stat("a", Some(9), Some(100), None),
            stat("b", Some(3), Some(50), None),
            stat("c", Some(5), Some(70), None),
        ],
    )
    .await
    .unwrap();

    let history = db.play_history(&source).await.unwrap();
    let count = |key: &str| history.iter().find(|r| r.track_key == key).map(|r| r.count);
    assert_eq!(count("a"), Some(9));
    assert_eq!(count("b"), Some(4));
    assert_eq!(
        count("c"),
        Some(5),
        "a track only the server played counts too"
    );
    assert_eq!(history.first().map(|r| r.track_key.as_str()), Some("a"));
}

#[tokio::test]
async fn a_play_after_the_sync_counts_beside_a_higher_server_count() {
    let (_dir, path) = unique_db();
    let db = db::init(&path).await.unwrap();
    let source = Source::Server("nav".into());

    bump(&db, &source, "a", 2).await;
    db.replace_server_track_stats(&source, &[stat("a", Some(9), Some(100), None)])
        .await
        .unwrap();
    bump(&db, &source, "a", 3).await;

    let history = db.play_history(&source).await.unwrap();
    let count = history.iter().find(|r| r.track_key == "a").map(|r| r.count);
    assert_eq!(count, Some(12), "the server's 9 and the 3 plays since");
}

#[tokio::test]
async fn ratings_are_replaced_by_a_sync_and_set_one_by_one() {
    let (_dir, path) = unique_db();
    let db = db::init(&path).await.unwrap();
    let source = Source::Server("nav".into());

    db.replace_server_track_stats(
        &source,
        &[
            stat("a", None, None, Some(4)),
            stat("b", Some(1), None, Some(2)),
        ],
    )
    .await
    .unwrap();
    db.set_server_rating(&source, "c", Some(5)).await.unwrap();
    db.set_server_rating(&source, "b", None).await.unwrap();

    let ratings = db.server_ratings(&source).await.unwrap();
    assert_eq!(ratings.get("a"), Some(&4));
    assert_eq!(ratings.get("b"), None, "cleared");
    assert_eq!(ratings.get("c"), Some(&5));

    db.replace_server_track_stats(&source, &[stat("a", None, None, Some(1))])
        .await
        .unwrap();
    let ratings = db.server_ratings(&source).await.unwrap();
    assert_eq!(ratings.len(), 1, "a sync's report replaces the last one");
    assert_eq!(ratings.get("a"), Some(&1));
    assert!(
        db.server_ratings(&Source::Server("other".into()))
            .await
            .unwrap()
            .is_empty()
    );
}
