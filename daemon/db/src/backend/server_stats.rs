//! What a source's server reports per track: plays and star ratings. The
//! [`PLAY_COUNTS`] merges the plays with kopuz's own `listen_counts`.

use std::collections::HashMap;

use sqlx::SqlitePool;

use crate::{DbError, ServerTrackStats, Source};

/// Plays as kopuz shows them, a table expression to read in place of `listen_counts`: its
/// own count or the server's plus kopuz's plays since it was read, whichever is higher,
/// never the two cumulative counts summed. Not a view, so a migration that rebuilds
/// `listen_counts` needs no knowledge of it.
pub(crate) const PLAY_COUNTS: &str = "(SELECT source, track_key, MAX(count) AS count, \
       MAX(last_played_at) AS last_played_at \
  FROM (SELECT source, track_key, count, last_played_at FROM listen_counts \
        UNION ALL \
        SELECT s.source, s.track_key, \
               COALESCE(s.play_count, 0) + MAX(COALESCE(l.count, 0) - s.local_base, 0), \
               s.last_played_at \
          FROM server_track_stats s \
          LEFT JOIN listen_counts l ON l.source = s.source AND l.track_key = s.track_key \
         WHERE s.play_count IS NOT NULL OR s.last_played_at IS NOT NULL) \
 GROUP BY source, track_key)";

/// A sync's report replaces the last one whole, so a track the server stopped rating loses its
/// stars, except those kopuz set at or after `fetched_at` (unix seconds): the report predates them.
/// `local_plays` is kopuz's count per track as of that read, the baseline the report's plays
/// already include; a play recorded since is not in it and adds to the server's count.
pub async fn replace(
    pool: &SqlitePool,
    source: &Source,
    stats: &[ServerTrackStats],
    fetched_at: i64,
    local_plays: &HashMap<String, i64>,
) -> Result<(), DbError> {
    let mut tx = super::begin_immediate(pool).await?;
    let newer: Vec<(String, Option<i64>, i64)> = sqlx::query_as(
        "SELECT track_key, rating, rated_at FROM server_track_stats \
          WHERE source = ?1 AND rated_at >= ?2",
    )
    .bind(source.as_str())
    .bind(fetched_at)
    .fetch_all(&mut *tx)
    .await?;
    // A report that omits a track's plays says nothing about them, so its stored count stays.
    let kept: HashMap<String, (u32, i64)> = sqlx::query_as::<_, (String, u32, i64)>(
        "SELECT track_key, play_count, local_base FROM server_track_stats \
          WHERE source = ?1 AND play_count IS NOT NULL",
    )
    .bind(source.as_str())
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|(key, plays, base)| (key, (plays, base)))
    .collect();
    sqlx::query("DELETE FROM server_track_stats WHERE source = ?1")
        .bind(source.as_str())
        .execute(&mut *tx)
        .await?;

    for stat in stats {
        let (play_count, local_base) = match (stat.play_count, kept.get(&stat.track_key)) {
            (None, Some(&(plays, base))) => (Some(plays), base),
            (plays, _) => (
                plays,
                local_plays.get(&stat.track_key).copied().unwrap_or(0),
            ),
        };
        let empty = play_count.is_none() && stat.last_played_at.is_none() && stat.rating.is_none();
        if empty {
            continue;
        }
        sqlx::query(
            "INSERT OR REPLACE INTO server_track_stats \
             (source, track_key, play_count, last_played_at, rating, local_base) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(source.as_str())
        .bind(&stat.track_key)
        .bind(play_count)
        .bind(stat.last_played_at)
        .bind(stat.rating)
        .bind(local_base)
        .execute(&mut *tx)
        .await?;
    }

    for (track_key, rating, rated_at) in newer {
        sqlx::query(
            "INSERT INTO server_track_stats (source, track_key, rating, rated_at) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(source, track_key) DO UPDATE SET rating = ?3, rated_at = ?4",
        )
        .bind(source.as_str())
        .bind(track_key)
        .bind(rating)
        .bind(rated_at)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(())
}

pub async fn local_counts(
    pool: &SqlitePool,
    source: &Source,
) -> Result<HashMap<String, i64>, DbError> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT track_key, count FROM listen_counts WHERE source = ?1")
            .bind(source.as_str())
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().collect())
}

pub async fn local_records(
    pool: &SqlitePool,
    source: &Source,
) -> Result<Vec<(String, i64, Option<i64>)>, DbError> {
    let rows: Vec<(String, i64, Option<i64>)> = sqlx::query_as(
        "SELECT track_key, count, last_played_at FROM listen_counts WHERE source = ?1",
    )
    .bind(source.as_str())
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn set_rating(
    pool: &SqlitePool,
    source: &Source,
    track_key: &str,
    rating: Option<u8>,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO server_track_stats (source, track_key, rating, rated_at) \
         VALUES (?1, ?2, ?3, CAST(strftime('%s', 'now') AS INTEGER)) \
         ON CONFLICT(source, track_key) DO UPDATE SET rating = excluded.rating, \
           rated_at = excluded.rated_at",
    )
    .bind(source.as_str())
    .bind(track_key)
    .bind(rating)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn ratings(pool: &SqlitePool, source: &Source) -> Result<HashMap<String, u8>, DbError> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT track_key, rating FROM server_track_stats \
          WHERE source = ?1 AND rating BETWEEN 1 AND 5",
    )
    .bind(source.as_str())
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(key, rating)| (key, rating as u8))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rating committed after `replace` read its saved ratings but before it
    /// wrote used to fail the write: the transaction began deferred, so its
    /// snapshot was stale (SQLITE_BUSY_SNAPSHOT) despite the busy timeout.
    #[tokio::test]
    async fn replace_waits_for_a_concurrent_rating_instead_of_failing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let pool = super::super::open_pool(&dir.path().join("t.db"))
            .await
            .expect("pool");
        super::super::migrations::run_migrations(&pool, None)
            .await
            .expect("migrate");
        let source = Source::default();

        // Another writer holds the lock while `replace` starts and reads.
        let mut holder = super::super::begin_immediate(&pool)
            .await
            .expect("begin immediate");
        sqlx::query(
            "INSERT INTO server_track_stats (source, track_key, rating, rated_at) \
             VALUES (?1, 'late', 4, 4102444800)",
        )
        .bind(source.as_str())
        .execute(&mut *holder)
        .await
        .expect("insert");

        let replacing = tokio::spawn({
            let (pool, source) = (pool.clone(), source.clone());
            async move { replace(&pool, &source, &[], 0, &HashMap::new()).await }
        });
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        holder.commit().await.expect("commit");

        replacing.await.expect("join").expect("replace");
        assert_eq!(
            ratings(&pool, &source).await.expect("ratings").get("late"),
            Some(&4),
            "the rating newer than the report survives"
        );
    }
}
