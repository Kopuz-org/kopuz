//! The per-listen log, and the recap read over a window of it.

use config::Source;
use sqlx::SqlitePool;

use crate::{
    DbError, Listen, ListenRow, ListeningRecap, RecapBucket, RecapEntry, RecapPeak, RecapPoint,
    RecapSourceShare, RecapWindow,
};

const DAY: i64 = 86_400;

/// Window filter for totals, rankings, and source breakdown: bounded windows (`?4 = 0`)
/// exclude undated cloud plays so old undated history never floods recent windows, while
/// all-time (`?4 = 1`) includes undated rows.
const IN_WINDOW_ALL: &str = "(?1 IS NULL OR source = ?1) AND \
    ((?4 = 1 AND undated = 1) OR (undated = 0 AND played_at >= ?2 AND played_at < ?3))";

/// Window filter for clock/calendar charts (`by_hour`, `by_weekday`, `timeline`, `peak`,
/// `active_days`, `longest_streak_days`): always excludes undated plays so they never
/// fabricate fake hourly peaks or streaks, and guards against out-of-range timestamps
/// that would make SQLite `strftime` return NULL.
const IN_WINDOW_DATED: &str = "(?1 IS NULL OR source = ?1) AND undated = 0 \
    AND played_at >= ?2 AND played_at < ?3 \
    AND (played_at + utc_offset) >= 0 AND (played_at + utc_offset) < 253402300800";

const ALBUM_ARTIST_EXPR: &str = "COALESCE(NULLIF(album_artist, ''), artist)";

// Require a non-empty album title so blank-title rows never enter `top_albums`.
// Within one source, prefer `album_id` so multi-artist compilations never split by track artist.
const ALBUM_GROUP_SINGLE: &str = "CASE WHEN album != '' AND album_id != '' THEN 'id:' || album_id \
     WHEN album != '' THEN 'name:' || lower(album) || char(31) || lower(COALESCE(NULLIF(album_artist, ''), artist)) END";

// Across sources, unify albums by title + album artist (falling back to track artist).
const ALBUM_GROUP_UNIFIED: &str = "CASE WHEN album != '' \
     THEN 'name:' || lower(album) || char(31) || lower(COALESCE(NULLIF(album_artist, ''), artist)) END";

const TRACK_GROUP_UNIFIED: &str = "CASE WHEN title != '' THEN lower(title) || char(31) || lower(artist) \
     ELSE source || char(31) || track_key END";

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

pub async fn recap(
    pool: &SqlitePool,
    source: Option<&Source>,
    window: RecapWindow,
    top: u32,
) -> Result<ListeningRecap, DbError> {
    let unified = source.is_none();
    let include_undated = i64::from(window.since.is_none());
    let span = Span {
        source: source.map(Source::as_str),
        since: window.since.unwrap_or(i64::MIN),
        until: window.until,
        include_undated,
    };
    let track_group = if unified {
        TRACK_GROUP_UNIFIED
    } else {
        "track_key"
    };
    let album_group = if unified {
        ALBUM_GROUP_UNIFIED
    } else {
        ALBUM_GROUP_SINGLE
    };

    let totals = format!(
        "SELECT COUNT(*), COALESCE(SUM(duration_ms), 0), COUNT(DISTINCT {track_group}), \
                COUNT(DISTINCT CASE WHEN artist != '' THEN lower(artist) END), \
                COUNT(DISTINCT {album_group}) \
           FROM listens WHERE {IN_WINDOW_ALL}"
    );
    let (plays, listened_ms, tracks, artists, albums): (i64, i64, i64, i64, i64) = span
        .bind_all(sqlx::query_as(&totals))
        .fetch_one(pool)
        .await?;

    let top_tracks = format!(
        "SELECT track_key, title, artist, plays, ms, source, source_label FROM ( \
           SELECT {track_group} AS grp, track_key, title, artist, source, source_label, \
                  COUNT(*) AS plays, COALESCE(SUM(duration_ms), 0) AS ms, MAX(played_at) AS last \
             FROM listens WHERE {IN_WINDOW_ALL} AND title != '' GROUP BY grp) \
          ORDER BY plays DESC, ms DESC, lower(title), track_key LIMIT ?5"
    );
    let top_artists = format!(
        "WITH ranked_artists AS ( \
           SELECT lower(artist) AS name_key, artist, source, source_label, \
                  COUNT(*) AS plays, COALESCE(SUM(duration_ms), 0) AS ms, MAX(played_at) AS last \
             FROM listens WHERE {IN_WINDOW_ALL} AND artist != '' GROUP BY name_key \
            ORDER BY plays DESC, ms DESC, name_key LIMIT ?5 \
         ), \
         resolved AS ( \
           SELECT g.*, \
                  COALESCE( \
                    (SELECT l.id FROM listens l \
                      WHERE l.source = g.source AND lower(l.artist) = g.name_key \
                        AND l.artist_key IS NOT NULL AND l.artist_key != '' \
                      ORDER BY l.played_at DESC, l.id DESC LIMIT 1), \
                    (SELECT l.id FROM listens l \
                      WHERE (?1 IS NULL OR l.source = ?1) AND lower(l.artist) = g.name_key \
                        AND l.artist_key IS NOT NULL AND l.artist_key != '' \
                      ORDER BY l.played_at DESC, l.id DESC LIMIT 1) \
                  ) AS key_row_id \
             FROM ranked_artists g \
         ) \
         SELECT k.artist_key, r.artist, '', r.plays, r.ms, \
                COALESCE(k.source, r.source), \
                CASE WHEN k.id IS NOT NULL THEN k.source_label ELSE r.source_label END \
           FROM resolved r \
           LEFT JOIN listens k ON k.id = r.key_row_id \
          ORDER BY r.plays DESC, r.ms DESC, r.name_key"
    );
    let top_albums = format!(
        "SELECT COALESCE(NULLIF(album_id, ''), fallback_album_id, ''), \
                album, alb_artist, plays, ms, source, source_label FROM ( \
           SELECT {album_group} AS grp, album_id, MAX(NULLIF(album_id, '')) AS fallback_album_id, \
                  album, {ALBUM_ARTIST_EXPR} AS alb_artist, \
                  source, source_label, COUNT(*) AS plays, \
                  COALESCE(SUM(duration_ms), 0) AS ms, MAX(played_at) AS last \
             FROM listens WHERE {IN_WINDOW_ALL} AND album != '' \
            GROUP BY grp HAVING grp IS NOT NULL) \
          ORDER BY plays DESC, ms DESC, lower(album), grp LIMIT ?5"
    );
    let top = i64::from(top);
    let top_tracks = span.ranked(pool, &top_tracks, top).await?;
    let top_artists = span.ranked(pool, &top_artists, top).await?;
    let top_albums = span.ranked(pool, &top_albums, top).await?;

    // Absolute local hour bucket prevents yesterday's hour merging with today's across midnight.
    let bucket_key = match window.bucket {
        RecapBucket::Hour => "strftime('%Y-%m-%d %H', local, 'unixepoch')",
        RecapBucket::Day => "strftime('%Y-%m-%d', local, 'unixepoch')",
        RecapBucket::Month => "strftime('%Y-%m', local, 'unixepoch')",
    };
    let peak = format!(
        "SELECT CAST(strftime('%Y', local, 'unixepoch') AS INTEGER), \
                CAST(strftime('%m', local, 'unixepoch') AS INTEGER), \
                CAST(strftime('%d', local, 'unixepoch') AS INTEGER), \
                CAST(strftime('%H', local, 'unixepoch') AS INTEGER), COUNT(*) AS plays \
           FROM (SELECT played_at + utc_offset AS local, duration_ms FROM listens \
                  WHERE {IN_WINDOW_DATED}) \
          GROUP BY {bucket_key} ORDER BY plays DESC, SUM(duration_ms) DESC, MAX(local) DESC LIMIT 1"
    );
    let peak: Option<(i64, i64, i64, i64, i64)> = span
        .bind_dated(sqlx::query_as(&peak))
        .fetch_optional(pool)
        .await?;

    // `IN_WINDOW_DATED` guarantees `played_at + utc_offset >= 0`, so integer division is exact floor division.
    let days = format!(
        "SELECT DISTINCT (played_at + utc_offset) / {DAY} AS day \
           FROM listens WHERE {IN_WINDOW_DATED} ORDER BY day"
    );
    let days: Vec<i64> = span
        .bind_dated_scalar(sqlx::query_scalar(&days))
        .fetch_all(pool)
        .await?;

    let hour_sql = format!(
        "SELECT CAST(strftime('%H', played_at + utc_offset, 'unixepoch') AS INTEGER) AS hr, \
                COUNT(*) AS plays \
           FROM listens WHERE {IN_WINDOW_DATED} GROUP BY hr"
    );
    let hour_rows: Vec<(i64, i64)> = span
        .bind_dated(sqlx::query_as(&hour_sql))
        .fetch_all(pool)
        .await?;
    let mut by_hour = vec![0u64; 24];
    for (hr, plays) in hour_rows {
        if let Ok(idx) = usize::try_from(hr)
            && idx < 24
        {
            by_hour[idx] = count(plays);
        }
    }

    let weekday_sql = format!(
        "SELECT CAST(strftime('%w', played_at + utc_offset, 'unixepoch') AS INTEGER) AS dow, \
                COUNT(*) AS plays \
           FROM listens WHERE {IN_WINDOW_DATED} GROUP BY dow"
    );
    let weekday_rows: Vec<(i64, i64)> = span
        .bind_dated(sqlx::query_as(&weekday_sql))
        .fetch_all(pool)
        .await?;
    // SQLite `%w` is 0=Sunday..6=Saturday; map to Monday=0..Sunday=6.
    let mut by_weekday = vec![0u64; 7];
    for (dow, plays) in weekday_rows {
        if let Ok(d) = usize::try_from(dow)
            && d < 7
        {
            let idx = (d + 6) % 7;
            by_weekday[idx] = count(plays);
        }
    }

    let timeline_label = match window.bucket {
        RecapBucket::Hour => "strftime('%H:00', local, 'unixepoch')",
        RecapBucket::Day => "strftime('%Y-%m-%d', local, 'unixepoch')",
        RecapBucket::Month => "strftime('%Y-%m', local, 'unixepoch')",
    };
    let timeline_sql = format!(
        "SELECT {bucket_key} AS bk, {timeline_label} AS lbl, COUNT(*) AS plays, \
                COALESCE(SUM(duration_ms), 0) AS ms \
           FROM (SELECT played_at + utc_offset AS local, duration_ms FROM listens \
                  WHERE {IN_WINDOW_DATED}) \
          GROUP BY bk ORDER BY bk ASC"
    );
    let timeline_rows: Vec<(String, String, i64, i64)> = span
        .bind_dated(sqlx::query_as(&timeline_sql))
        .fetch_all(pool)
        .await?;
    let timeline: Vec<RecapPoint> = timeline_rows
        .into_iter()
        .map(|(_, label, plays, ms)| RecapPoint {
            label,
            plays: count(plays),
            listened_ms: count(ms),
        })
        .collect();

    let source_sql = format!(
        "SELECT source, COALESCE(MAX(NULLIF(source_label, '')), ''), \
                COUNT(*) AS plays, COALESCE(SUM(duration_ms), 0) AS ms \
           FROM listens WHERE {IN_WINDOW_ALL} \
          GROUP BY source ORDER BY plays DESC, ms DESC, source ASC"
    );
    let source_rows: Vec<(String, String, i64, i64)> = span
        .bind_all(sqlx::query_as(&source_sql))
        .fetch_all(pool)
        .await?;
    let by_source: Vec<RecapSourceShare> = source_rows
        .into_iter()
        .map(|(source, source_label, plays, ms)| RecapSourceShare {
            source,
            source_label,
            plays: count(plays),
            listened_ms: count(ms),
        })
        .collect();

    Ok(ListeningRecap {
        listened_ms: count(listened_ms),
        plays: count(plays),
        tracks: count(tracks),
        artists: count(artists),
        albums: count(albums),
        top_tracks,
        top_artists,
        top_albums,
        peak: peak.map(|(year, month, day, hour, plays)| RecapPeak {
            year: i32::try_from(year).unwrap_or_default(),
            month: u8::try_from(month).unwrap_or_default(),
            day: u8::try_from(day).unwrap_or_default(),
            hour: u8::try_from(hour).unwrap_or_default(),
            plays: count(plays),
        }),
        longest_streak_days: longest_streak(&days),
        active_days: u32::try_from(days.len()).unwrap_or(u32::MAX),
        by_hour,
        by_weekday,
        timeline,
        by_source,
    })
}

/// The bind values every recap query opens with.
struct Span<'a> {
    source: Option<&'a str>,
    since: i64,
    until: i64,
    include_undated: i64,
}

type Args<'q> = sqlx::sqlite::SqliteArguments<'q>;

type RawRankedRow = (Option<String>, String, String, i64, i64, String, String);

impl<'a> Span<'a> {
    fn bind_all<'q, O>(
        &self,
        query: sqlx::query::QueryAs<'q, sqlx::Sqlite, O, Args<'q>>,
    ) -> sqlx::query::QueryAs<'q, sqlx::Sqlite, O, Args<'q>>
    where
        'a: 'q,
    {
        query
            .bind(self.source)
            .bind(self.since)
            .bind(self.until)
            .bind(self.include_undated)
    }

    fn bind_dated<'q, O>(
        &self,
        query: sqlx::query::QueryAs<'q, sqlx::Sqlite, O, Args<'q>>,
    ) -> sqlx::query::QueryAs<'q, sqlx::Sqlite, O, Args<'q>>
    where
        'a: 'q,
    {
        query.bind(self.source).bind(self.since).bind(self.until)
    }

    fn bind_dated_scalar<'q, O>(
        &self,
        query: sqlx::query::QueryScalar<'q, sqlx::Sqlite, O, Args<'q>>,
    ) -> sqlx::query::QueryScalar<'q, sqlx::Sqlite, O, Args<'q>>
    where
        'a: 'q,
    {
        query.bind(self.source).bind(self.since).bind(self.until)
    }

    async fn ranked(
        &self,
        pool: &SqlitePool,
        sql: &str,
        top: i64,
    ) -> Result<Vec<RecapEntry>, DbError> {
        let rows: Vec<RawRankedRow> = self
            .bind_all(sqlx::query_as(sql))
            .bind(top)
            .fetch_all(pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(
                |(key, title, subtitle, plays, listened_ms, source, source_label)| RecapEntry {
                    key: key.filter(|key| !key.is_empty()),
                    title,
                    subtitle,
                    plays: count(plays),
                    listened_ms: count(listened_ms),
                    source,
                    source_label,
                },
            )
            .collect())
    }
}

fn count(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// The longest run of consecutive days in an ascending list of distinct day numbers.
fn longest_streak(days: &[i64]) -> u32 {
    let mut best = 0;
    let mut run = 0;
    let mut previous = None;
    for &day in days {
        run = match previous {
            Some(previous) if previous + 1 == day => run + 1,
            _ => 1,
        };
        best = best.max(run);
        previous = Some(day);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3600;
    // 2026-03-10 12:00 UTC.
    const NOW: i64 = 1_773_144_000;

    async fn mem_pool() -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        crate::backend::migrations::run_migrations(&pool, None)
            .await
            .unwrap();
        pool
    }

    fn window(since: Option<i64>, bucket: RecapBucket) -> RecapWindow {
        RecapWindow {
            since,
            until: NOW + 1,
            bucket,
        }
    }

    struct Heard<'a> {
        key: &'a str,
        artist: &'a str,
        album: &'a str,
        secs: u64,
    }

    fn song<'a>(key: &'a str, artist: &'a str, album: &'a str, secs: u64) -> Heard<'a> {
        Heard {
            key,
            artist,
            album,
            secs,
        }
    }

    async fn heard(
        pool: &SqlitePool,
        source: &Source,
        song: &Heard<'_>,
        played_at: i64,
        offset: i64,
    ) {
        sqlx::query(
            "INSERT INTO listens (source, track_key, played_at, utc_offset, duration_ms, \
                                  title, artist, artist_key, album, album_artist, album_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?2, ?6, ?7, ?8, '', ?8)",
        )
        .bind(source.as_str())
        .bind(song.key)
        .bind(played_at)
        .bind(offset)
        .bind((song.secs * 1000) as i64)
        .bind(song.artist)
        .bind(format!("key:{}", song.artist.to_lowercase()))
        .bind(song.album)
        .execute(pool)
        .await
        .unwrap();
    }

    fn ranking(entries: &[RecapEntry]) -> Vec<(&str, u64)> {
        entries
            .iter()
            .map(|entry| (entry.title.as_str(), entry.plays))
            .collect()
    }

    #[test]
    fn a_streak_is_the_longest_run_of_consecutive_days() {
        assert_eq!(longest_streak(&[]), 0);
        assert_eq!(longest_streak(&[5]), 1);
        assert_eq!(longest_streak(&[1, 2, 3, 5, 6]), 3);
        assert_eq!(longest_streak(&[1, 3, 4, 5, 6, 8, 9]), 4);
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

        let all_time = RecapWindow {
            since: None,
            until: i64::MAX,
            bucket: RecapBucket::Month,
        };
        let recap = recap(&pool, Some(&source), all_time, 5).await.unwrap();
        assert_eq!((recap.plays, recap.listened_ms), (2, 360_000));
        assert_eq!(recap.top_artists[0].key.as_deref(), Some("artist"));
        assert_eq!(recap.top_albums[0].key.as_deref(), Some("al-1"));
        assert_eq!(recap.top_albums[0].subtitle, "Album Artist");
        assert_eq!(recap.longest_streak_days, 1);
    }

    #[tokio::test]
    async fn a_recap_sums_one_source_and_ranks_by_plays() {
        let pool = mem_pool().await;
        let source = Source::default();
        let one = song("t1", "Alpha", "First", 200);
        let two = song("t2", "Alpha", "First", 100);
        let three = song("t3", "beta", "Second", 300);
        let four = song("t4", "Beta", "", 60);
        let at = NOW - HOUR;
        for _ in 0..3 {
            heard(&pool, &source, &two, at, 0).await;
        }
        for _ in 0..2 {
            heard(&pool, &source, &one, at, 0).await;
            heard(&pool, &source, &three, at, 0).await;
        }
        // The latest listen spells the artist's name.
        heard(&pool, &source, &four, at + 60, 0).await;
        heard(&pool, &Source::Server("srv".into()), &one, at, 0).await;

        let recap = recap(&pool, Some(&source), window(None, RecapBucket::Month), 2)
            .await
            .unwrap();

        assert_eq!(recap.plays, 8);
        assert_eq!(recap.listened_ms, (3 * 100 + 2 * 200 + 2 * 300 + 60) * 1000);
        assert_eq!((recap.tracks, recap.artists, recap.albums), (4, 2, 2));
        // Two plays each: the longer listen ranks first.
        assert_eq!(ranking(&recap.top_tracks), [("t2", 3), ("t3", 2)]);
        assert_eq!(ranking(&recap.top_artists), [("Alpha", 5), ("Beta", 3)]);
        assert_eq!(recap.top_artists[1].subtitle, "");
        assert_eq!(ranking(&recap.top_albums), [("First", 5), ("Second", 2)]);
        assert_eq!(recap.top_albums[0].subtitle, "Alpha");
        let peak = recap.peak.expect("a busiest month");
        assert_eq!((peak.year, peak.month, peak.plays), (2026, 3, 8));

        // Unified across all sources merges `srv`'s play of `t1` with local's plays.
        let unified = super::recap(&pool, None, window(None, RecapBucket::Month), 5)
            .await
            .unwrap();
        assert_eq!(unified.plays, 9);
        assert_eq!(unified.tracks, 4);
    }

    #[tokio::test]
    async fn day_timeline_orders_chronologically_across_midnight() {
        let pool = mem_pool().await;
        let source = Source::default();
        let one = song("t1", "Alpha", "First", 100);
        // Window ends at 2026-03-10 04:00 UTC (+03:00 => 07:00 local).
        // Let's use UTC+0 with window ending at 2026-03-10 04:00 UTC:
        // Plays at 2026-03-09 22:30, 2026-03-09 23:15, 2026-03-10 00:10, 2026-03-10 02:20.
        let end = NOW - 8 * HOUR; // 2026-03-10 04:00 UTC
        heard(&pool, &source, &one, end - 5 * HOUR - 1800, 0).await; // 22:30 Mar 9
        heard(&pool, &source, &one, end - 4 * HOUR - 2700, 0).await; // 23:15 Mar 9
        heard(&pool, &source, &one, end - 3 * HOUR - 3000, 0).await; // 00:10 Mar 10
        heard(&pool, &source, &one, end - HOUR - 2400, 0).await; // 02:20 Mar 10
        heard(&pool, &source, &one, end - HOUR - 1200, 0).await; // 02:40 Mar 10

        let win = RecapWindow {
            since: Some(end - DAY),
            until: end + 1,
            bucket: RecapBucket::Hour,
        };
        let recap = recap(&pool, Some(&source), win, 5).await.unwrap();
        let labels: Vec<&str> = recap.timeline.iter().map(|p| p.label.as_str()).collect();
        assert_eq!(labels, ["22:00", "23:00", "00:00", "02:00"]);
        let peak = recap.peak.expect("busiest hour");
        assert_eq!((peak.day, peak.hour, peak.plays), (10, 2, 2));
    }

    #[tokio::test]
    async fn blank_album_titles_are_excluded_and_compilations_merge_by_album_artist() {
        let pool = mem_pool().await;
        let rows = vec![
            ListenRow {
                source: "local".into(),
                track_key: "c1".into(),
                played_at: NOW - 300,
                utc_offset: 3 * HOUR,
                duration_ms: 180_000,
                title: "Track 1".into(),
                artist: "Artist One".into(),
                album: "Compilation".into(),
                album_artist: "Various Artists".into(),
                album_id: "comp-1".into(),
                origin: "import".into(),
                ..Default::default()
            },
            ListenRow {
                source: "server:sp-1".into(),
                track_key: "c2".into(),
                played_at: NOW - 200,
                utc_offset: 3 * HOUR,
                duration_ms: 180_000,
                title: "Track 2".into(),
                artist: "Artist Two".into(),
                album: "Compilation".into(),
                album_artist: "Various Artists".into(),
                album_id: "sp-comp".into(),
                origin: "import".into(),
                ..Default::default()
            },
            ListenRow {
                source: "local".into(),
                track_key: "blank".into(),
                played_at: NOW - 100,
                utc_offset: 3 * HOUR,
                duration_ms: 180_000,
                title: "Single".into(),
                artist: "Solo".into(),
                album: String::new(),
                album_artist: String::new(),
                album_id: "orphan-album-id".into(),
                origin: "import".into(),
                ..Default::default()
            },
        ];
        assert_eq!(import_batch(&pool, &rows).await.unwrap(), 3);

        let unified = recap(&pool, None, window(None, RecapBucket::Month), 10)
            .await
            .unwrap();
        assert_eq!(unified.albums, 1);
        assert_eq!(unified.top_albums.len(), 1);
        assert_eq!(unified.top_albums[0].title, "Compilation");
        assert_eq!(unified.top_albums[0].subtitle, "Various Artists");
        assert_eq!(unified.top_albums[0].plays, 2);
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

        // Spotify reports finish timestamp 210s later (within ±max(200+60, 300) = 300s).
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

        // Genuine same-day repeat 15 minutes later (outside tolerance) IS kept.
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
        // Polling the same remote play again does not duplicate it.
        assert_eq!(import_batch(&pool, &[repeat]).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn undated_cloud_plays_never_reinsert_or_fabricate_hourly_peaks() {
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

        // Polled again 9 days later with a newer anchor -> zero phantom re-insertions!
        let day10 = ListenRow {
            played_at: NOW - DAY,
            ..ListenRow {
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
            }
        };
        assert_eq!(import_batch(&pool, &[day10]).await.unwrap(), 0);

        // Excluded from 24h rolling window.
        let day_recap = recap(
            &pool,
            Some(&src),
            window(Some(NOW - DAY), RecapBucket::Hour),
            5,
        )
        .await
        .unwrap();
        assert_eq!(day_recap.plays, 0);

        // Included in all-time totals/rankings, but NOT in hourly/weekday/streak charts.
        let all_recap = recap(&pool, Some(&src), window(None, RecapBucket::Month), 5)
            .await
            .unwrap();
        assert_eq!(all_recap.plays, 1);
        assert_eq!(all_recap.top_tracks.len(), 1);
        assert_eq!(all_recap.by_hour.iter().sum::<u64>(), 0);
        assert_eq!(all_recap.by_weekday.iter().sum::<u64>(), 0);
        assert_eq!(all_recap.active_days, 0);
        assert_eq!(all_recap.peak, None);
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

    #[tokio::test]
    async fn a_window_keeps_only_the_listens_since_its_start() {
        let pool = mem_pool().await;
        let source = Source::default();
        let one = song("t1", "Alpha", "First", 100);
        heard(&pool, &source, &one, NOW - 2 * HOUR, 0).await;
        heard(&pool, &source, &one, NOW - 3 * DAY, 0).await;
        heard(&pool, &source, &one, NOW - 20 * DAY, 0).await;
        heard(&pool, &source, &one, NOW - 200 * DAY, 0).await;
        heard(&pool, &source, &one, NOW - 400 * DAY, 0).await;
        // Played after the window closes.
        heard(&pool, &source, &one, NOW + HOUR, 0).await;

        let mut plays = Vec::new();
        for days in [Some(1), Some(7), Some(30), Some(365), None] {
            let since = days.map(|days| NOW - days * DAY);
            let recap = recap(&pool, Some(&source), window(since, RecapBucket::Day), 5)
                .await
                .unwrap();
            plays.push(recap.plays);
        }
        assert_eq!(plays, [1, 2, 3, 4, 5]);

        let edge = recap(
            &pool,
            Some(&source),
            window(Some(NOW - 3 * DAY), RecapBucket::Day),
            5,
        )
        .await
        .unwrap();
        assert_eq!(edge.plays, 2, "a listen at the window's start is in it");
    }

    #[tokio::test]
    async fn the_busiest_bucket_is_read_on_the_local_clock() {
        let pool = mem_pool().await;
        let source = Source::default();
        let one = song("t1", "Alpha", "First", 100);
        // 09:00 UTC twice, which is 11:00 two hours east.
        heard(&pool, &source, &one, NOW - 3 * HOUR, 2 * HOUR).await;
        heard(&pool, &source, &one, NOW - 3 * HOUR + 60, 2 * HOUR).await;
        heard(&pool, &source, &one, NOW - 4 * HOUR, 0).await;

        let hour = recap(
            &pool,
            Some(&source),
            window(Some(NOW - DAY), RecapBucket::Hour),
            5,
        )
        .await
        .unwrap()
        .peak
        .expect("a busiest hour");
        assert_eq!((hour.hour, hour.plays), (11, 2));

        // 23:00 UTC on 8 March is 9 March an hour east.
        heard(&pool, &source, &one, NOW - DAY - 13 * HOUR, HOUR).await;
        heard(&pool, &source, &one, NOW - DAY - 13 * HOUR + 60, HOUR).await;
        heard(&pool, &source, &one, NOW - DAY - 13 * HOUR + 120, HOUR).await;
        heard(&pool, &source, &one, NOW - DAY - 13 * HOUR + 180, HOUR).await;
        let day = recap(
            &pool,
            Some(&source),
            window(Some(NOW - 7 * DAY), RecapBucket::Day),
            5,
        )
        .await
        .unwrap()
        .peak
        .expect("a busiest day");
        assert_eq!((day.year, day.month, day.day, day.plays), (2026, 3, 9, 4));

        let empty = recap(
            &pool,
            Some(&Source::Server("none".into())),
            window(None, RecapBucket::Month),
            5,
        )
        .await
        .unwrap();
        assert_eq!(
            (empty.plays, empty.peak, empty.longest_streak_days),
            (0, None, 0)
        );
        assert!(empty.top_tracks.is_empty());
    }

    #[tokio::test]
    async fn the_streak_counts_local_days_inside_the_window() {
        let pool = mem_pool().await;
        let source = Source::default();
        let one = song("t1", "Alpha", "First", 100);
        // Ten days in a row, the first six before the week began.
        for back in 0..10 {
            heard(&pool, &source, &one, NOW - HOUR - back * DAY, 0).await;
        }
        // 22:00 UTC is the next day three hours east: a second listen on the same local day.
        heard(&pool, &source, &one, NOW - DAY - 14 * HOUR, 3 * HOUR).await;

        let all = recap(&pool, Some(&source), window(None, RecapBucket::Month), 5)
            .await
            .unwrap();
        assert_eq!(all.longest_streak_days, 10);
        let week = recap(
            &pool,
            Some(&source),
            window(Some(NOW - 7 * DAY), RecapBucket::Day),
            5,
        )
        .await
        .unwrap();
        assert_eq!(week.longest_streak_days, 7);
    }

    #[tokio::test]
    async fn non_utc_offsets_shift_hour_and_weekday_buckets() {
        let pool = mem_pool().await;
        let source = Source::default();
        let one = song("t1", "Alpha", "First", 100);
        // 2026-03-10 is Tuesday. 22:30 UTC on Tuesday +03:00 => 01:30 Wednesday (index 2).
        let tue_2230_utc = NOW + 10 * HOUR + 1800;
        // 2026-03-10 02:00 UTC -05:00 => 21:00 Monday (index 0).
        let tue_0200_utc = NOW - 10 * HOUR;
        heard(&pool, &source, &one, tue_2230_utc, 3 * HOUR).await;
        heard(&pool, &source, &one, tue_0200_utc, -5 * HOUR).await;

        let win = RecapWindow {
            since: None,
            until: tue_2230_utc + 60,
            bucket: RecapBucket::Day,
        };
        let recap = recap(&pool, Some(&source), win, 5).await.unwrap();
        assert_eq!(recap.by_hour[1], 1);
        assert_eq!(recap.by_hour[21], 1);
        assert_eq!(recap.by_weekday[2], 1); // Wednesday
        assert_eq!(recap.by_weekday[0], 1); // Monday
    }
}
