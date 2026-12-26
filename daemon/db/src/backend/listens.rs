//! The per-listen log: recording plays, deduplicated batch imports, and sync cursors.

use config::Source;
use sqlx::SqlitePool;

use crate::{DbError, Listen, ListenRow};

/// Upper bound (exclusive) for valid Unix timestamps that SQLite's `strftime`
/// can safely format (`9999-12-31T23:59:59Z`).
const MAX_VALID_PLAYED_AT: i64 = 253_402_300_800;
const MAX_UTC_OFFSET_SECS: i64 = 64_800;

/// Count one listen and log it with a single captured Unix timestamp and real local offset.
pub async fn record(pool: &SqlitePool, source: &Source, listen: &Listen) -> Result<(), DbError> {
    let now = utils::unix_now();
    let mut tx = super::begin_immediate(pool).await?;
    sqlx::query(super::cfg_store::BUMP_LISTEN_COUNT_AT)
        .bind(source.as_str())
        .bind(&listen.track_key)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO listen_events (source, track_key, played_at) VALUES (?1, ?2, ?3)")
        .bind(source.as_str())
        .bind(&listen.track_key)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO listens (source, track_key, played_at, utc_offset, duration_ms, \
                              title, artist, artist_key, album, album_artist, album_id, \
                              origin, source_label, undated) \
         VALUES (?1, ?2, ?3, unixepoch(datetime(?3, 'unixepoch', 'localtime')) - ?3, \
                 ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'local', '', 0)",
    )
    .bind(source.as_str())
    .bind(&listen.track_key)
    .bind(now)
    .bind(i64::try_from(listen.duration_ms).unwrap_or(i64::MAX))
    .bind(&listen.title)
    .bind(&listen.artist)
    .bind(listen.artist_key.as_deref())
    .bind(&listen.album)
    .bind(&listen.album_artist)
    .bind(&listen.album_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Insert remote, imported, or Kopuzer-synced listens with origin-aware deduplication:
/// - `undated`: deduplicated by `(source, track_key)` against prior undated plays or
///   recent local plays, and never written to dated `listen_events`.
/// - dated `remote`: deduplicated by exact `(source, track_key, played_at)` AND against
///   existing `local` plays within `±max(duration_s + 60, 300)` seconds so plays heard
///   in Kopuz are not double-counted when a cloud endpoint reports a finish timestamp.
/// - `import` / `sync`: deduplicated by exact `(source, track_key, played_at)`.
pub async fn import_batch(pool: &SqlitePool, listens: &[ListenRow]) -> Result<usize, DbError> {
    if listens.is_empty() {
        return Ok(0);
    }
    let mut tx = super::begin_immediate(pool).await?;
    let mut inserted = 0usize;
    for row in listens {
        if !row.undated && !(1..MAX_VALID_PLAYED_AT).contains(&row.played_at) {
            continue;
        }
        let origin = if row.origin.is_empty() {
            "remote"
        } else {
            row.origin.as_str()
        };
        let duration = i64::try_from(row.duration_ms).unwrap_or(i64::MAX);
        let utc_offset = row
            .utc_offset
            .clamp(-MAX_UTC_OFFSET_SECS, MAX_UTC_OFFSET_SECS);
        let tolerance = i64::try_from(row.duration_ms / 1000)
            .unwrap_or(0)
            .saturating_add(60)
            .max(300);
        let res = if row.undated {
            sqlx::query(
                "INSERT OR IGNORE INTO listens (source, track_key, played_at, utc_offset, \
                                                duration_ms, title, artist, artist_key, album, \
                                                album_artist, album_id, origin, source_label, undated) \
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 1 \
                  WHERE NOT EXISTS ( \
                    SELECT 1 FROM listens \
                     WHERE source = ?1 AND track_key = ?2 \
                       AND (undated = 1 OR (origin IN ('local', 'sync') AND ABS(played_at - ?3) <= 86400)))",
            )
            .bind(&row.source)
            .bind(&row.track_key)
            .bind(row.played_at)
            .bind(utc_offset)
            .bind(duration)
            .bind(&row.title)
            .bind(&row.artist)
            .bind(row.artist_key.as_deref())
            .bind(&row.album)
            .bind(&row.album_artist)
            .bind(&row.album_id)
            .bind(origin)
            .bind(&row.source_label)
            .execute(&mut *tx)
            .await?
        } else if origin == "remote" {
            sqlx::query(
                "INSERT OR IGNORE INTO listens (source, track_key, played_at, utc_offset, \
                                                duration_ms, title, artist, artist_key, album, \
                                                album_artist, album_id, origin, source_label, undated) \
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0 \
                  WHERE NOT EXISTS ( \
                    SELECT 1 FROM listens \
                     WHERE source = ?1 AND track_key = ?2 AND undated = 0 \
                       AND (played_at = ?3 OR (origin IN ('local', 'sync', 'import') AND ABS(played_at - ?3) <= ?14)))",
            )
            .bind(&row.source)
            .bind(&row.track_key)
            .bind(row.played_at)
            .bind(utc_offset)
            .bind(duration)
            .bind(&row.title)
            .bind(&row.artist)
            .bind(row.artist_key.as_deref())
            .bind(&row.album)
            .bind(&row.album_artist)
            .bind(&row.album_id)
            .bind(origin)
            .bind(&row.source_label)
            .bind(tolerance)
            .execute(&mut *tx)
            .await?
        } else if origin == "import" {
            sqlx::query(
                "INSERT OR IGNORE INTO listens (source, track_key, played_at, utc_offset, \
                                                duration_ms, title, artist, artist_key, album, \
                                                album_artist, album_id, origin, source_label, undated) \
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0 \
                  WHERE NOT EXISTS ( \
                    SELECT 1 FROM listens \
                     WHERE source = ?1 AND track_key = ?2 AND undated = 0 \
                       AND (played_at = ?3 OR (origin IN ('local', 'remote', 'sync') AND ABS(played_at - ?3) <= ?14)))",
            )
            .bind(&row.source)
            .bind(&row.track_key)
            .bind(row.played_at)
            .bind(utc_offset)
            .bind(duration)
            .bind(&row.title)
            .bind(&row.artist)
            .bind(row.artist_key.as_deref())
            .bind(&row.album)
            .bind(&row.album_artist)
            .bind(&row.album_id)
            .bind(origin)
            .bind(&row.source_label)
            .bind(tolerance)
            .execute(&mut *tx)
            .await?
        } else if origin == "sync" {
            sqlx::query(
                "INSERT OR IGNORE INTO listens (source, track_key, played_at, utc_offset, \
                                                duration_ms, title, artist, artist_key, album, \
                                                album_artist, album_id, origin, source_label, undated) \
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0 \
                  WHERE NOT EXISTS ( \
                    SELECT 1 FROM listens \
                     WHERE source = ?1 AND track_key = ?2 AND undated = 0 \
                       AND (played_at = ?3 OR (origin IN ('remote', 'import') AND ABS(played_at - ?3) <= ?14)))",
            )
            .bind(&row.source)
            .bind(&row.track_key)
            .bind(row.played_at)
            .bind(utc_offset)
            .bind(duration)
            .bind(&row.title)
            .bind(&row.artist)
            .bind(row.artist_key.as_deref())
            .bind(&row.album)
            .bind(&row.album_artist)
            .bind(&row.album_id)
            .bind(origin)
            .bind(&row.source_label)
            .bind(tolerance)
            .execute(&mut *tx)
            .await?
        } else {
            sqlx::query(
                "INSERT OR IGNORE INTO listens (source, track_key, played_at, utc_offset, \
                                                duration_ms, title, artist, artist_key, album, \
                                                album_artist, album_id, origin, source_label, undated) \
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0 \
                  WHERE NOT EXISTS ( \
                    SELECT 1 FROM listens \
                     WHERE source = ?1 AND track_key = ?2 AND undated = 0 AND played_at = ?3)",
            )
            .bind(&row.source)
            .bind(&row.track_key)
            .bind(row.played_at)
            .bind(utc_offset)
            .bind(duration)
            .bind(&row.title)
            .bind(&row.artist)
            .bind(row.artist_key.as_deref())
            .bind(&row.album)
            .bind(&row.album_artist)
            .bind(&row.album_id)
            .bind(origin)
            .bind(&row.source_label)
            .execute(&mut *tx)
            .await?
        };
        let affected = usize::try_from(res.rows_affected()).unwrap_or(0);
        // Avoid duplicating `listen_events` already written by `merge_remote_play_history`
        // (for `sync` or server sync `remote` snapshots).
        if affected > 0 && !row.undated && origin != "sync" {
            sqlx::query(
                "INSERT INTO listen_events (source, track_key, played_at) \
                 SELECT ?1, ?2, ?3 \
                  WHERE NOT EXISTS ( \
                    SELECT 1 FROM listen_events \
                     WHERE source = ?1 AND track_key = ?2 AND ABS(played_at - ?3) <= ?4)",
            )
            .bind(&row.source)
            .bind(&row.track_key)
            .bind(row.played_at)
            .bind(tolerance)
            .execute(&mut *tx)
            .await?;
        }
        inserted += affected;
    }
    tx.commit().await?;
    Ok(inserted)
}

type RawListenRow = (
    i64,
    String,
    String,
    i64,
    i64,
    i64,
    String,
    String,
    Option<String>,
    String,
    String,
    String,
    String,
    String,
    i64,
);

/// Chronological listening log (`source = None` unifies every source), newest first.
pub async fn recent(
    pool: &SqlitePool,
    source: Option<&Source>,
    limit: u32,
    offset: u32,
) -> Result<Vec<ListenRow>, DbError> {
    let limit = i64::from(limit.clamp(1, 500));
    let offset = i64::from(offset);
    let rows: Vec<RawListenRow> = sqlx::query_as(
        "SELECT id, source, track_key, played_at, utc_offset, duration_ms, \
                title, artist, artist_key, album, album_artist, album_id, \
                origin, source_label, undated \
           FROM listens \
          WHERE (?1 IS NULL OR source = ?1) \
          ORDER BY undated ASC, played_at DESC, id DESC \
          LIMIT ?2 OFFSET ?3",
    )
    .bind(source.map(Source::as_str))
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(row_from_tuple).collect())
}

/// Local listens with `id > after_id` for E2EE Kopuzer sync.
/// Bulk file imports (`origin = 'import'`) stay local-only so they never flood the E2EE outbox.
pub async fn since_id(
    pool: &SqlitePool,
    after_id: i64,
    limit: u32,
) -> Result<Vec<ListenRow>, DbError> {
    let limit = i64::from(limit.clamp(1, 500));
    let rows: Vec<RawListenRow> = sqlx::query_as(
        "SELECT id, source, track_key, played_at, utc_offset, duration_ms, \
                title, artist, artist_key, album, album_artist, album_id, \
                origin, source_label, undated \
           FROM listens \
          WHERE id > ?1 AND origin = 'local' AND undated = 0 \
          ORDER BY id ASC \
          LIMIT ?2",
    )
    .bind(after_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(row_from_tuple).collect())
}

fn row_from_tuple(
    (
        id,
        source,
        track_key,
        played_at,
        utc_offset,
        duration_ms,
        title,
        artist,
        artist_key,
        album,
        album_artist,
        album_id,
        origin,
        source_label,
        undated,
    ): RawListenRow,
) -> ListenRow {
    ListenRow {
        id,
        source,
        track_key,
        played_at,
        utc_offset,
        duration_ms: count(duration_ms),
        title,
        artist,
        artist_key,
        album,
        album_artist,
        album_id,
        origin,
        source_label,
        undated: undated != 0,
    }
}

fn count(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;
    const HOUR: i64 = 3600;
    const NOW: i64 = 1_773_144_000;

    async fn mem_pool() -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        crate::backend::migrations::run_migrations(&pool, None)
            .await
            .unwrap();
        pool
    }

    #[tokio::test]
    async fn a_recorded_listen_is_counted_and_logged_with_single_timestamp() {
        let pool = mem_pool().await;
        let source = Source::default();
        let listen = Listen {
            track_key: "/a.flac".into(),
            title: "A".into(),
            artist: "Artist".into(),
            artist_key: Some("artist".into()),
            album: "Album".into(),
            album_artist: "Album Artist".into(),
            album_id: "al-1".into(),
            duration_ms: 180_000,
        };
        record(&pool, &source, &listen).await.unwrap();
        record(&pool, &source, &listen).await.unwrap();

        let history = super::super::cfg_store::play_history(&pool, &source)
            .await
            .unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].count, 2);

        let (listen_ts,): (i64,) =
            sqlx::query_as("SELECT MAX(played_at) FROM listens WHERE track_key = '/a.flac'")
                .fetch_one(&pool)
                .await
                .unwrap();
        let (event_ts,): (i64,) =
            sqlx::query_as("SELECT MAX(played_at) FROM listen_events WHERE track_key = '/a.flac'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(history[0].last_played_at, Some(listen_ts));
        assert_eq!(event_ts, listen_ts);

        let rows = recent(&pool, Some(&source), 10, 0).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].album_artist, "Album Artist");
    }

    #[tokio::test]
    async fn spotify_remote_dedup_suppresses_local_echo_but_keeps_genuine_repeats() {
        let pool = mem_pool().await;
        let src = "server:spotify-1";
        let local_play = ListenRow {
            source: src.into(),
            track_key: "sp-track".into(),
            played_at: NOW - 1000,
            utc_offset: -5 * HOUR,
            duration_ms: 200_000,
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            origin: "local".into(),
            ..Default::default()
        };
        assert_eq!(import_batch(&pool, &[local_play]).await.unwrap(), 1);

        let echo = ListenRow {
            source: src.into(),
            track_key: "sp-track".into(),
            played_at: NOW - 790,
            utc_offset: -5 * HOUR,
            duration_ms: 200_000,
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            origin: "remote".into(),
            ..Default::default()
        };
        assert_eq!(import_batch(&pool, &[echo]).await.unwrap(), 0);

        let repeat = ListenRow {
            source: src.into(),
            track_key: "sp-track".into(),
            played_at: NOW - 100,
            utc_offset: -5 * HOUR,
            duration_ms: 200_000,
            title: "Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            origin: "remote".into(),
            ..Default::default()
        };
        assert_eq!(
            import_batch(&pool, std::slice::from_ref(&repeat))
                .await
                .unwrap(),
            1
        );
        assert_eq!(import_batch(&pool, &[repeat]).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn undated_cloud_plays_never_reinsert() {
        let pool = mem_pool().await;
        let src = Source::Server("apple-1".into());
        let day1 = ListenRow {
            source: src.as_str().into(),
            track_key: "am-1".into(),
            played_at: NOW - 10 * DAY,
            utc_offset: 3 * HOUR,
            duration_ms: 180_000,
            title: "Undated Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            origin: "remote".into(),
            undated: true,
            ..Default::default()
        };
        assert_eq!(import_batch(&pool, &[day1]).await.unwrap(), 1);

        let day10 = ListenRow {
            source: src.as_str().into(),
            track_key: "am-1".into(),
            played_at: NOW - DAY,
            utc_offset: 3 * HOUR,
            duration_ms: 180_000,
            title: "Undated Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            origin: "remote".into(),
            undated: true,
            ..Default::default()
        };
        assert_eq!(import_batch(&pool, &[day10]).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn since_id_excludes_bulk_imports_from_hub_sync() {
        let pool = mem_pool().await;
        let rows = vec![
            ListenRow {
                source: "local".into(),
                track_key: "imp-1".into(),
                played_at: NOW - 500,
                utc_offset: 0,
                duration_ms: 120_000,
                title: "Imported".into(),
                artist: "A".into(),
                origin: "import".into(),
                ..Default::default()
            },
            ListenRow {
                source: "local".into(),
                track_key: "loc-1".into(),
                played_at: NOW - 400,
                utc_offset: 0,
                duration_ms: 120_000,
                title: "Local".into(),
                artist: "A".into(),
                origin: "local".into(),
                ..Default::default()
            },
        ];
        assert_eq!(import_batch(&pool, &rows).await.unwrap(), 2);
        let synced = since_id(&pool, 0, 50).await.unwrap();
        assert_eq!(synced.len(), 1);
        assert_eq!(synced[0].track_key, "loc-1");
    }
}
