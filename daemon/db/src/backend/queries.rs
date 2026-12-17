//! Read queries backing the UI's query hooks (issue #347, step 6).
//!
//! Track listings are sorted + filtered + windowed in SQL (only the visible
//! slice is materialized), so a 20k-row library scrolls without ever holding
//! the whole list in memory. The track query is built at runtime (dynamic
//! `ORDER BY`/`WHERE` from the filter) rather than via the `query!` macro;
//! sort/search clauses are fixed strings, values are always bound.

use reader::models::{Album, CoverRef, Track};
use sqlx::SqlitePool;

use super::rows::{AlbumRow, CreditRow, TrackRow};
use super::server_stats::PLAY_COUNTS;
use crate::{AlbumQuery, ArtistQuery, DbError, Listing, Page, Source, TrackFilter, TrackSort};

/// Track columns for a `TrackRow`, `t.`-aliased and read via [`TRACKS_FROM`] so a
/// local track's `cover_path` (NULL on the row — the cover is owned by the album)
/// falls back to its album's cover. The track self-resolves its cover with no
/// caller-side album lookup.
///
/// The album fallback is gated to local tracks: their `a.cover_path` is a
/// filesystem path the cover resolver uses directly. A server row's `a.cover_path`
/// is instead a service-encoded ref (e.g. `jellyfin:{albumId}:{tag}`) that the
/// resolver would misread as the *track's* own image tag — so server rows keep
/// their own `t.cover_path` and fall back to the album via `album_id` at resolve
/// time (`server::cover::track`), where the encoding is understood.
const TRACK_COLUMNS: &str = "t.rowid_pk, t.track_key, t.service, \
    COALESCE(t.cover_path, CASE WHEN t.service IS NULL THEN a.cover_path END) AS cover_path, \
    t.source_album_id, t.title, \
    t.artist, t.album, t.duration, t.khz, t.bitrate, t.bit_depth, t.bpm, t.track_number, t.disc_number, \
    mb.release_id AS mb_release_id, mb.recording_id AS mb_recording_id, mb.track_id AS mb_track_id, \
    t.rg_track_gain, t.rg_track_peak, t.rg_album_gain, t.rg_album_peak, t.explicit, t.plays";

/// The rows as tracks, their credits read in one query for the lot.
async fn with_credits(pool: &SqlitePool, rows: Vec<TrackRow>) -> Result<Vec<Track>, DbError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let pks: Vec<i64> = rows.iter().map(|row| row.rowid_pk).collect();
    let pks = serde_json::to_string(&pks)?;
    let credits = sqlx::query_as!(
        CreditRow,
        r#"SELECT c.track_pk, c.name, ar.key AS artist_key, ar.source, ar.source_artist_id
             FROM track_credits c JOIN artists ar ON ar.id = c.artist_pk
            WHERE c.track_pk IN (SELECT value FROM json_each(?1))
            ORDER BY c.track_pk, c.position"#,
        pks
    )
    .fetch_all(pool)
    .await?;
    let mut by_track: std::collections::HashMap<i64, Vec<reader::ArtistCredit>> =
        std::collections::HashMap::new();
    for credit in credits {
        by_track
            .entry(credit.track_pk)
            .or_default()
            .push(credit.into());
    }
    Ok(rows
        .into_iter()
        .map(|row| {
            let credits = by_track.remove(&row.rowid_pk).unwrap_or_default();
            row.into_track(credits)
        })
        .collect())
}

/// `FROM tracks t` + the album join that backs the `COALESCE` in [`TRACK_COLUMNS`].
/// LEFT so a track whose album row is missing still returns (cover → NULL → default).
/// `albums` shares column names with `tracks` (`artist`/`title`/`cover_path`/…), so
/// every query using this must `t.`-qualify its WHERE/ORDER BY columns.
const TRACKS_FROM: &str = "FROM tracks t LEFT JOIN albums a \
    ON a.source = t.source AND a.source_album_id = t.source_album_id \
    LEFT JOIN track_musicbrainz mb ON mb.track_pk = t.rowid_pk";

/// A column to order by, and whether it runs high to low.
type Term = (&'static str, bool);

fn order_terms(sort: &TrackSort) -> Vec<Term> {
    const TITLE: Term = ("t.title COLLATE LOCALE", false);
    const ARTIST: Term = ("t.artist COLLATE LOCALE", false);
    const ALBUM: Term = ("t.album COLLATE LOCALE", false);
    const DISC: Term = ("t.disc_number", false);
    const TRACK: Term = ("t.track_number", false);
    match sort {
        TrackSort::ArtistAlbum => vec![ARTIST, ALBUM, DISC, TRACK, TITLE],
        TrackSort::Title => vec![TITLE],
        TrackSort::Artist => vec![ARTIST, ALBUM, TRACK],
        TrackSort::Album => vec![ALBUM, DISC, TRACK],
        TrackSort::DateAdded => vec![("t.added_at", true), ("t.rowid_pk", true)],
        TrackSort::PlayCount => vec![("COALESCE(lc.count, 0)", true), TITLE],
        TrackSort::TrackNumber => vec![DISC, TRACK, TITLE],
        // A new like takes a rank below every other, so ascending rank is newest first.
        TrackSort::Liked => vec![
            (
                "COALESCE((SELECT f.rank FROM favorites f \
                 WHERE f.server_id = t.source AND f.ref = t.track_key AND f.dirty != 2), 9223372036854775807)",
                false,
            ),
            (
                "(SELECT f.rowid FROM favorites f \
                 WHERE f.server_id = t.source AND f.ref = t.track_key AND f.dirty != 2)",
                false,
            ),
            TITLE,
        ],
        TrackSort::Fields(criteria) => {
            if criteria.is_empty() {
                return order_terms(&TrackSort::ArtistAlbum);
            }
            let mut terms = Vec::new();
            for criterion in criteria {
                let desc = criterion.direction == config::SortDirection::Desc;
                // Date added falls back to insertion order, and each column needs its own direction.
                let fields: &[&'static str] = match criterion.field {
                    config::TrackSortField::Title => &["t.title COLLATE LOCALE"],
                    config::TrackSortField::Artist => &["t.artist COLLATE LOCALE"],
                    config::TrackSortField::Album => &["t.album COLLATE LOCALE"],
                    config::TrackSortField::Duration => &["t.duration"],
                    config::TrackSortField::DateAdded => &["t.added_at", "t.rowid_pk"],
                };
                terms.extend(fields.iter().map(|col| (*col, desc)));
            }
            // Stable tail so rows equal on every criterion keep album order.
            terms.extend([DISC, TRACK, TITLE]);
            terms
        }
    }
}

fn order_by(sort: &TrackSort, reverse: bool) -> String {
    order_terms(sort)
        .into_iter()
        .map(|(col, desc)| format!("{col} {}", if desc != reverse { "DESC" } else { "ASC" }))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A value bound to a dynamically built query.
enum Arg {
    Text(String),
    Int(i64),
}

/// A `WHERE` tail and its binds, numbered after `?1`, which every listing spends on the source.
#[derive(Default)]
struct Clauses {
    sql: String,
    args: Vec<Arg>,
}

impl Clauses {
    /// The placeholder for `arg`.
    fn bind(&mut self, arg: Arg) -> String {
        self.args.push(arg);
        format!("?{}", self.args.len() + 1)
    }

    /// The placeholder numbers a `LIMIT`/`OFFSET` pair takes after the filter's.
    fn page_slots(&self) -> (usize, usize) {
        (self.args.len() + 2, self.args.len() + 3)
    }

    /// An inclusive year range on `col`; a year of 0 is unknown and sits in no range.
    fn year_range(&mut self, col: &str, from: Option<u16>, to: Option<u16>) -> String {
        if from.is_none() && to.is_none() {
            return String::new();
        }
        let mut sql = format!(" AND {col} > 0");
        if let Some(from) = from {
            let n = self.bind(Arg::Int(from.into()));
            sql.push_str(&format!(" AND {col} >= {n}"));
        }
        if let Some(to) = to {
            let n = self.bind(Arg::Int(to.into()));
            sql.push_str(&format!(" AND {col} <= {n}"));
        }
        sql
    }
}

fn bind_args<'q, O>(
    mut query: sqlx::query::QueryAs<'q, sqlx::Sqlite, O, sqlx::sqlite::SqliteArguments<'q>>,
    args: &'q [Arg],
) -> sqlx::query::QueryAs<'q, sqlx::Sqlite, O, sqlx::sqlite::SqliteArguments<'q>> {
    for arg in args {
        query = match arg {
            Arg::Text(text) => query.bind(text.as_str()),
            Arg::Int(int) => query.bind(*int),
        };
    }
    query
}

fn bind_scalar_args<'q, O>(
    mut query: sqlx::query::QueryScalar<'q, sqlx::Sqlite, O, sqlx::sqlite::SqliteArguments<'q>>,
    args: &'q [Arg],
) -> sqlx::query::QueryScalar<'q, sqlx::Sqlite, O, sqlx::sqlite::SqliteArguments<'q>> {
    for arg in args {
        query = match arg {
            Arg::Text(text) => query.bind(text.as_str()),
            Arg::Int(int) => query.bind(*int),
        };
    }
    query
}

/// Whether the track keyed by `key` has a downloaded or a cached copy (`true`), or neither.
fn plays_offline(key: &str, offline: bool) -> String {
    let copy = format!(
        "(EXISTS (SELECT 1 FROM offline_tracks o WHERE o.item_id = {key}) \
          OR EXISTS (SELECT 1 FROM offline_cache oc WHERE oc.track_key = {key}))"
    );
    match offline {
        true => copy,
        false => format!("NOT {copy}"),
    }
}

/// WHERE clause + ordered bind values for a filter (after the `source = ?1` bind).
fn filter_clauses(filter: &TrackFilter) -> Clauses {
    let mut c = Clauses::default();
    if let Some(album) = &filter.album {
        let n = c.bind(Arg::Text(album.clone()));
        c.sql.push_str(&format!(" AND t.source_album_id = {n}"));
    }
    if let Some(genre) = &filter.genre {
        let n = c.bind(Arg::Text(genre.clone()));
        c.sql.push_str(&format!(
            " AND EXISTS (SELECT 1 FROM albums g \
              WHERE g.source = t.source AND g.source_album_id = t.source_album_id AND g.genre = {n})"
        ));
    }
    if !filter.search.trim().is_empty() {
        let n = c.bind(Arg::Text(format!(
            "%{}%",
            escape_like(filter.search.trim())
        )));
        c.sql.push_str(&format!(
            " AND (t.title LIKE {n} ESCAPE '\\' OR t.artist LIKE {n} ESCAPE '\\' OR t.album LIKE {n} ESCAPE '\\')"
        ));
    }
    if let Some(favorite) = filter.favorite {
        // favorites.server_id holds the same string as tracks.source, and
        // favorites.ref holds the track_key, so this needs no extra bind.
        let exists = if favorite { "EXISTS" } else { "NOT EXISTS" };
        c.sql.push_str(&format!(
            " AND {exists} (SELECT 1 FROM favorites f \
              WHERE f.server_id = t.source AND f.ref = t.track_key AND f.dirty != 2)"
        ));
    }
    if let Some(downloaded) = filter.downloaded {
        // A downloaded server track is registered under its item id, which is its track_key.
        let exists = if downloaded { "EXISTS" } else { "NOT EXISTS" };
        c.sql.push_str(&format!(
            " AND {exists} (SELECT 1 FROM offline_tracks o WHERE o.item_id = t.track_key)"
        ));
    }
    if let Some(offline) = filter.offline {
        c.sql
            .push_str(&format!(" AND {}", plays_offline("t.track_key", offline)));
    }
    // A subquery rather than the album join, so the count query needs no join.
    let years = c.year_range("y.year", filter.year_from, filter.year_to);
    if !years.is_empty() {
        c.sql.push_str(&format!(
            " AND EXISTS (SELECT 1 FROM albums y \
              WHERE y.source = t.source AND y.source_album_id = t.source_album_id{years})"
        ));
    }
    c
}

pub async fn tracks_page(
    pool: &SqlitePool,
    filter: &TrackFilter,
    page: Page,
) -> Result<Vec<Track>, DbError> {
    let c = filter_clauses(filter);
    let (limit_n, offset_n) = c.page_slots();
    let clauses = &c.sql;
    let order = order_by(&filter.sort, filter.reverse);
    // PlayCount needs the PLAY_COUNTS join; the other sorts stay join-free
    // so they read straight off the tracks indexes.
    let sql = if filter.sort == TrackSort::PlayCount {
        format!(
            "SELECT {TRACK_COLUMNS} {TRACKS_FROM} \
             LEFT JOIN {PLAY_COUNTS} lc ON lc.source = t.source AND lc.track_key = t.track_key \
             WHERE t.source = ?1{clauses} ORDER BY {order} LIMIT ?{limit_n} OFFSET ?{offset_n}",
        )
    } else {
        format!(
            "SELECT {TRACK_COLUMNS} {TRACKS_FROM} WHERE t.source = ?1{clauses} ORDER BY {order} LIMIT ?{limit_n} OFFSET ?{offset_n}",
        )
    };
    let q = sqlx::query_as::<_, TrackRow>(&sql).bind(filter.source.as_str());
    let rows = bind_args(q, &c.args)
        .bind(page.limit as i64)
        .bind(page.offset as i64)
        .fetch_all(pool)
        .await?;
    with_credits(pool, rows).await
}

pub async fn album_tracks(
    pool: &SqlitePool,
    source: &Source,
    album_id: &str,
) -> Result<Vec<Track>, DbError> {
    let sql = format!(
        "SELECT {TRACK_COLUMNS} {TRACKS_FROM} \
          WHERE t.source = ?1 AND t.source_album_id = ?2 \
          ORDER BY t.disc_number, t.track_number, t.title COLLATE LOCALE"
    );
    let rows = sqlx::query_as::<_, TrackRow>(&sql)
        .bind(source.as_str())
        .bind(album_id)
        .fetch_all(pool)
        .await?;
    with_credits(pool, rows).await
}

/// One artist's tracks: those credited to it, and those on an album a real listing bills to it; `limit` caps them.
pub async fn artist_tracks(
    pool: &SqlitePool,
    source: &Source,
    artist: &str,
    limit: Option<u32>,
) -> Result<Vec<Track>, DbError> {
    // SQLite reads a negative LIMIT as none.
    let limit = limit.map_or(-1, i64::from);
    let sql = format!(
        "SELECT {TRACK_COLUMNS} {TRACKS_FROM} \
          WHERE t.source = ?1 AND t.rowid_pk IN ( \
                SELECT track_pk FROM artist_credit_rows \
                 WHERE source = ?1 AND artist_pk = (SELECT id FROM artists WHERE source = ?1 AND key = ?2)) \
          ORDER BY t.album COLLATE LOCALE, t.disc_number, t.track_number, t.title COLLATE LOCALE \
          LIMIT ?3"
    );
    let rows = sqlx::query_as::<_, TrackRow>(&sql)
        .bind(source.as_str())
        .bind(artist)
        .bind(limit)
        .fetch_all(pool)
        .await?;
    with_credits(pool, rows).await
}

pub async fn genre_tracks(
    pool: &SqlitePool,
    source: &Source,
    genre: &str,
) -> Result<Vec<Track>, DbError> {
    let sql = format!(
        "SELECT {TRACK_COLUMNS} {TRACKS_FROM} \
          WHERE t.source = ?1 AND a.genre = ?2 \
          ORDER BY t.artist COLLATE LOCALE, t.album COLLATE LOCALE, t.disc_number, t.track_number"
    );
    let rows = sqlx::query_as::<_, TrackRow>(&sql)
        .bind(source.as_str())
        .bind(genre)
        .fetch_all(pool)
        .await?;
    with_credits(pool, rows).await
}

fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub async fn folder_tracks(
    pool: &SqlitePool,
    source: &Source,
    prefix: &str,
) -> Result<Vec<Track>, DbError> {
    let src = source.as_str();
    // Local track_key IS the path. Escape LIKE metachars so a folder named "100%" doesn't widen the match.
    let pattern = format!("{}%", escape_like(prefix));
    let rows = sqlx::query_as!(
        TrackRow,
        r#"SELECT t.rowid_pk AS "rowid_pk!", t.track_key, t.service,
                  COALESCE(t.cover_path, CASE WHEN t.service IS NULL THEN a.cover_path END) AS "cover_path?: String",
                  t.source_album_id, t.title, t.artist, t.album, t.duration, t.khz, t.bitrate, t.bit_depth, t.bpm,
                  t.track_number, t.disc_number,
                  mb.release_id AS "mb_release_id?", mb.recording_id AS "mb_recording_id?", mb.track_id AS "mb_track_id?",
                  t.rg_track_gain, t.rg_track_peak, t.rg_album_gain, t.rg_album_peak, t.explicit, t.plays
             FROM tracks t
             LEFT JOIN albums a ON a.source = t.source AND a.source_album_id = t.source_album_id
             LEFT JOIN track_musicbrainz mb ON mb.track_pk = t.rowid_pk
            WHERE t.source = ?1 AND t.track_key LIKE ?2 ESCAPE '\'
            ORDER BY t.track_key"#,
        src,
        pattern
    )
    .fetch_all(pool)
    .await?;
    with_credits(pool, rows).await
}

/// One track per billed artist, which is each track's first credit, as a tile bills it.
pub async fn artist_sample_tracks(
    pool: &SqlitePool,
    source: &Source,
    limit: u32,
) -> Result<Vec<Track>, DbError> {
    let sql = format!(
        r#"SELECT {TRACK_COLUMNS}
             FROM tracks t
             JOIN (SELECT MIN(s.rowid_pk) AS track_pk,
                          (SELECT c.artist_pk FROM track_credits c
                            WHERE c.track_pk = s.rowid_pk ORDER BY c.position LIMIT 1) AS billed
                     FROM tracks s
                    WHERE s.source = ?1
                    GROUP BY billed) first ON first.track_pk = t.rowid_pk
             JOIN artists ar ON ar.id = first.billed
             LEFT JOIN albums a ON a.source = t.source AND a.source_album_id = t.source_album_id
             LEFT JOIN track_musicbrainz mb ON mb.track_pk = t.rowid_pk
            ORDER BY ar.name COLLATE LOCALE
            LIMIT ?2"#
    );
    let rows = sqlx::query_as::<_, TrackRow>(&sql)
        .bind(source.as_str())
        .bind(i64::from(limit))
        .fetch_all(pool)
        .await?;
    with_credits(pool, rows).await
}

pub async fn top_genre(pool: &SqlitePool, source: &Source) -> Result<Option<String>, DbError> {
    let src = source.as_str();
    let sql = format!(
        "SELECT a.genre FROM tracks t \
           JOIN albums a ON a.source = t.source AND a.source_album_id = t.source_album_id \
           JOIN {PLAY_COUNTS} lc ON lc.source = t.source AND lc.track_key = t.track_key \
          WHERE t.source = ?1 AND TRIM(a.genre) != '' AND lc.count > 0 \
          GROUP BY a.genre ORDER BY SUM(lc.count) DESC LIMIT 1"
    );
    Ok(sqlx::query_scalar(&sql)
        .bind(src)
        .fetch_optional(pool)
        .await?)
}

/// The one whole-source read: full-text search needs the corpus because its
/// Unicode-aware matching can't be SQLite `LIKE` (ASCII-only case folding).
/// Runs only when a query is typed — never on page mount.
pub async fn search_corpus(pool: &SqlitePool, source: &Source) -> Result<Vec<Track>, DbError> {
    let sql = format!(
        "SELECT {TRACK_COLUMNS} {TRACKS_FROM} WHERE t.source = ?1 \
          ORDER BY t.artist COLLATE LOCALE, t.album COLLATE LOCALE, t.disc_number, t.track_number"
    );
    let rows = sqlx::query_as::<_, TrackRow>(&sql)
        .bind(source.as_str())
        .fetch_all(pool)
        .await?;
    with_credits(pool, rows).await
}

pub async fn tracks_count(pool: &SqlitePool, filter: &TrackFilter) -> Result<u32, DbError> {
    let c = filter_clauses(filter);
    let sql = format!("SELECT COUNT(*) FROM tracks t WHERE t.source = ?1{}", c.sql);
    let q = sqlx::query_scalar::<_, i64>(&sql).bind(filter.source.as_str());
    Ok(bind_scalar_args(q, &c.args).fetch_one(pool).await?.max(0) as u32)
}

pub async fn tracks_by_keys(
    pool: &SqlitePool,
    source: &Source,
    keys: &[String],
) -> Result<Vec<Track>, DbError> {
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let src = source.as_str();
    let keys_json = serde_json::to_string(keys)?;
    let rows = sqlx::query_as!(
        TrackRow,
        r#"SELECT t.rowid_pk AS "rowid_pk!", t.track_key, t.service,
                  COALESCE(t.cover_path, CASE WHEN t.service IS NULL THEN a.cover_path END) AS "cover_path?: String",
                  t.source_album_id, t.title, t.artist, t.album, t.duration, t.khz, t.bitrate, t.bit_depth, t.bpm,
                  t.track_number, t.disc_number,
                  mb.release_id AS "mb_release_id?", mb.recording_id AS "mb_recording_id?", mb.track_id AS "mb_track_id?",
                  t.rg_track_gain, t.rg_track_peak, t.rg_album_gain, t.rg_album_peak, t.explicit, t.plays
             FROM tracks t
             LEFT JOIN albums a ON a.source = t.source AND a.source_album_id = t.source_album_id
             LEFT JOIN track_musicbrainz mb ON mb.track_pk = t.rowid_pk
            WHERE t.source = ?1 AND t.track_key IN (SELECT value FROM json_each(?2))"#,
        src,
        keys_json
    )
    .fetch_all(pool)
    .await?;
    let by_key: std::collections::HashMap<String, Track> = with_credits(pool, rows)
        .await?
        .into_iter()
        .map(|t| (t.id.key().into_owned(), t))
        .collect();
    // get(), not remove(): a playlist can hold the same track twice.
    Ok(keys.iter().filter_map(|k| by_key.get(k).cloned()).collect())
}

/// Swap each queued track for its library row where one exists, so a restore shows what a sync since wrote.
pub(crate) async fn refresh_from_library(
    pool: &SqlitePool,
    source: &Source,
    queue: Vec<Track>,
) -> Result<Vec<Track>, DbError> {
    if queue.is_empty() {
        return Ok(queue);
    }
    let src = source.as_str();
    let keys: Vec<String> = queue.iter().map(|t| t.id.key().into_owned()).collect();
    let keys_json = serde_json::to_string(&keys)?;
    let rows = sqlx::query_as!(
        TrackRow,
        r#"SELECT t.rowid_pk AS "rowid_pk!", t.track_key, t.service,
                  COALESCE(t.cover_path, CASE WHEN t.service IS NULL THEN a.cover_path END) AS "cover_path?: String",
                  t.source_album_id, t.title, t.artist, t.album, t.duration, t.khz, t.bitrate, t.bit_depth, t.bpm,
                  t.track_number, t.disc_number,
                  mb.release_id AS "mb_release_id?", mb.recording_id AS "mb_recording_id?", mb.track_id AS "mb_track_id?",
                  t.rg_track_gain, t.rg_track_peak, t.rg_album_gain, t.rg_album_peak, t.explicit, t.plays
             FROM tracks t
             LEFT JOIN albums a ON a.source = t.source AND a.source_album_id = t.source_album_id
             LEFT JOIN track_musicbrainz mb ON mb.track_pk = t.rowid_pk
            WHERE t.source = ?1 AND t.track_key IN (SELECT value FROM json_each(?2))"#,
        src,
        keys_json
    )
    .fetch_all(pool)
    .await?;
    let library = with_credits(pool, rows).await?;
    Ok(queue
        .into_iter()
        .map(
            |queued| match library.iter().find(|row| row.id == queued.id) {
                // The playlist entry is the queued row's own; the library row has none.
                Some(row) => Track {
                    playlist_item_id: queued.playlist_item_id,
                    ..row.clone()
                },
                None => queued,
            },
        )
        .collect())
}

/// Every artist a track of `source` credits, one row per artist key.
pub async fn artists(pool: &SqlitePool, source: &Source) -> Result<Vec<crate::ArtistRow>, DbError> {
    let src = source.as_str();
    let rows = sqlx::query!(
        r#"SELECT ar.key, ar.source_artist_id, ar.name, COUNT(*) AS "tracks!: i64",
                  (SELECT COUNT(*) FROM albums al
                    WHERE al.source = ?1 AND al.artist_pk = ar.id) AS "albums!: i64"
             FROM artist_credit_rows cr
             JOIN artists ar ON ar.id = cr.artist_pk
            WHERE cr.source = ?1
            GROUP BY ar.id"#,
        src
    )
    .fetch_all(pool)
    .await?;
    let mut artists: Vec<crate::ArtistRow> = rows
        .into_iter()
        .map(|row| crate::ArtistRow {
            key: row.key,
            source_id: row.source_artist_id,
            name: row.name,
            tracks: row.tracks.max(0) as u32,
            albums: row.albums.max(0) as u32,
        })
        .collect();
    artists.sort_by_cached_key(|artist| (artist.name.to_lowercase(), artist.key.clone()));
    Ok(artists)
}

#[derive(sqlx::FromRow)]
struct ArtistListRow {
    key: String,
    source_artist_id: Option<String>,
    name: String,
    n_tracks: i64,
    n_albums: i64,
}

/// The `WHERE` tail an artist listing filters by, shared by its pages and its letter index.
fn artist_filter(query: &ArtistQuery) -> Clauses {
    let mut c = Clauses::default();
    if !query.search.trim().is_empty() {
        let n = c.bind(Arg::Text(format!("%{}%", escape_like(query.search.trim()))));
        c.sql
            .push_str(&format!(" AND ar.name LIKE {n} ESCAPE '\\'"));
    }
    if let Some(downloaded) = query.downloaded {
        let exists = if downloaded { "EXISTS" } else { "NOT EXISTS" };
        c.sql.push_str(&format!(
            " AND {exists} (SELECT 1 FROM artist_credit_rows dc \
                JOIN tracks dt ON dt.rowid_pk = dc.track_pk \
                JOIN offline_tracks o ON o.item_id = dt.track_key \
               WHERE dc.source = ?1 AND dc.artist_pk = ar.id)"
        ));
    }
    if let Some(offline) = query.offline {
        let exists = if offline { "EXISTS" } else { "NOT EXISTS" };
        c.sql.push_str(&format!(
            " AND {exists} (SELECT 1 FROM artist_credit_rows fc \
                JOIN tracks ft ON ft.rowid_pk = fc.track_pk \
               WHERE fc.source = ?1 AND fc.artist_pk = ar.id AND {})",
            plays_offline("ft.track_key", true)
        ));
    }
    c
}

/// Every artist name `query` selects, in its order, for the jump rail's letter offsets.
pub async fn artist_sort_names(
    pool: &SqlitePool,
    query: &ArtistQuery,
) -> Result<Vec<String>, DbError> {
    let c = artist_filter(query);
    let dir = query
        .sort
        .first()
        .map_or("ASC", |sort| direction(sort.direction));
    let sql = format!(
        "SELECT ar.name FROM artist_credit_rows cr JOIN artists ar ON ar.id = cr.artist_pk \
          WHERE cr.source = ?1{} GROUP BY ar.id \
          ORDER BY ar.name COLLATE LOCALE {dir}, ar.name COLLATE LOCALE ASC, ar.key ASC",
        c.sql
    );
    Ok(bind_scalar_args(
        sqlx::query_scalar::<_, String>(&sql).bind(query.source.as_str()),
        &c.args,
    )
    .fetch_all(pool)
    .await?)
}

/// One window of [`artists`]: the name search, the order and the cut all run in SQL.
pub async fn artists_page(
    pool: &SqlitePool,
    query: &ArtistQuery,
    page: Page,
) -> Result<Listing<crate::ArtistRow>, DbError> {
    let c = artist_filter(query);
    let src = query.source.as_str();
    let from = "FROM artist_credit_rows cr JOIN artists ar ON ar.id = cr.artist_pk";

    let count_sql = format!(
        "SELECT COUNT(DISTINCT cr.artist_pk) {from} WHERE cr.source = ?1{}",
        c.sql
    );
    let total = bind_scalar_args(sqlx::query_scalar::<_, i64>(&count_sql).bind(src), &c.args)
        .fetch_one(pool)
        .await?;

    let mut order: Vec<String> = query
        .sort
        .iter()
        .map(|sort| {
            let col = match sort.field {
                config::ArtistSortField::Name => "ar.name COLLATE LOCALE",
                config::ArtistSortField::Tracks => "n_tracks",
                config::ArtistSortField::Albums => "n_albums",
            };
            format!("{col} {}", direction(sort.direction))
        })
        .collect();
    order.push("ar.name COLLATE LOCALE ASC".into());
    order.push("ar.key ASC".into());
    let (limit_n, offset_n) = c.page_slots();
    let sql = format!(
        "SELECT ar.key, ar.source_artist_id, ar.name, COUNT(*) AS n_tracks, \
                (SELECT COUNT(*) FROM albums al \
                  WHERE al.source = ?1 AND al.artist_pk = ar.id) AS n_albums \
           {from} WHERE cr.source = ?1{} GROUP BY ar.id \
          ORDER BY {} LIMIT ?{limit_n} OFFSET ?{offset_n}",
        c.sql,
        order.join(", "),
    );
    let rows = bind_args(sqlx::query_as::<_, ArtistListRow>(&sql).bind(src), &c.args)
        .bind(i64::from(page.limit))
        .bind(i64::from(page.offset))
        .fetch_all(pool)
        .await?;
    Ok(Listing {
        total: total.max(0) as u32,
        rows: rows
            .into_iter()
            .map(|row| crate::ArtistRow {
                key: row.key,
                source_id: row.source_artist_id,
                name: row.name,
                tracks: row.n_tracks.max(0) as u32,
                albums: row.n_albums.max(0) as u32,
            })
            .collect(),
    })
}

fn direction(direction: config::SortDirection) -> &'static str {
    match direction {
        config::SortDirection::Asc => "ASC",
        config::SortDirection::Desc => "DESC",
    }
}

pub async fn artist_keys_unnamed_by_source(
    pool: &SqlitePool,
    source: &Source,
) -> Result<std::collections::HashSet<String>, DbError> {
    let src = source.as_str();
    let keys = sqlx::query_scalar!(
        "SELECT key FROM artists \
          WHERE source = ?1 AND source_artist_id IS NOT NULL AND named_by_source = 0",
        src
    )
    .fetch_all(pool)
    .await?;
    Ok(keys.into_iter().collect())
}

/// The key of each linked artist of `source`, by the id the source issued.
pub async fn linked_artist_keys(
    pool: &SqlitePool,
    source: &Source,
) -> Result<std::collections::HashMap<String, String>, DbError> {
    let src = source.as_str();
    let rows = sqlx::query!(
        r#"SELECT source_artist_id AS "source_artist_id!: String", key FROM artists
            WHERE source = ?1 AND source_artist_id IS NOT NULL"#,
        src
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.source_artist_id, r.key))
        .collect())
}

/// The key of each unlinked artist of `source`, by folded name.
pub async fn unlinked_artist_keys(
    pool: &SqlitePool,
    source: &Source,
) -> Result<std::collections::HashMap<String, String>, DbError> {
    let src = source.as_str();
    let rows = sqlx::query!(
        "SELECT name_key, key FROM artists WHERE source = ?1 AND source_artist_id IS NULL",
        src
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|r| (r.name_key, r.key)).collect())
}

pub async fn artist_keys_by_name(
    pool: &SqlitePool,
    source: &Source,
) -> Result<std::collections::HashMap<String, String>, DbError> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT name_key, key FROM artists WHERE source = ?1")
            .bind(source.as_str())
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().collect())
}

/// One artist of `source` by its key, counted as [`artists`] counts it.
pub async fn artist(
    pool: &SqlitePool,
    source: &Source,
    artist: &str,
) -> Result<Option<crate::ArtistRow>, DbError> {
    let src = source.as_str();
    let row = sqlx::query!(
        r#"SELECT ar.key, ar.source_artist_id, ar.name,
                  (SELECT COUNT(*) FROM artist_credit_rows cr
                    WHERE cr.source = ?1 AND cr.artist_pk = ar.id) AS "tracks!: i64",
                  (SELECT COUNT(*) FROM albums al
                    WHERE al.source = ?1 AND al.artist_pk = ar.id) AS "albums!: i64"
             FROM artists ar WHERE ar.source = ?1 AND ar.key = ?2"#,
        src,
        artist
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|row| crate::ArtistRow {
        key: row.key,
        source_id: row.source_artist_id,
        name: row.name,
        tracks: row.tracks.max(0) as u32,
        albums: row.albums.max(0) as u32,
    }))
}

/// What each artist of `source` (or just `one`) shows without a photo, by key: its first covered album, else its first credited track's cover.
pub async fn artist_fallback_covers(
    pool: &SqlitePool,
    source: &Source,
    one: Option<&str>,
) -> Result<std::collections::HashMap<String, CoverRef>, DbError> {
    // Ordered by ids and stored fields only, so the listing's ref and the fetched bytes name the same picture.
    let albums: Vec<(String, String)> = sqlx::query_as(
        "SELECT key, cover_path FROM ( \
            SELECT ar.key AS key, al.cover_path AS cover_path, \
                   ROW_NUMBER() OVER (PARTITION BY ar.id \
                       ORDER BY al.year = 0, al.year, al.title, al.rowid_pk) AS n \
              FROM artists ar JOIN albums al ON al.source = ar.source AND al.artist_pk = ar.id \
             WHERE ar.source = ?1 AND (?2 IS NULL OR ar.key = ?2) \
               AND al.cover_path IS NOT NULL AND al.cover_path != '') \
          WHERE n = 1",
    )
    .bind(source.as_str())
    .bind(one)
    .fetch_all(pool)
    .await?;
    let mut covers: std::collections::HashMap<String, CoverRef> = albums
        .into_iter()
        .map(|(key, cover)| (key, CoverRef::parse(&cover)))
        .filter(|(_, cover)| *cover != CoverRef::None)
        .collect();

    let firsts: Vec<(String, String)> = sqlx::query_as(
        "SELECT key, track_key FROM ( \
            SELECT ar.key AS key, t.track_key AS track_key, \
                   ROW_NUMBER() OVER (PARTITION BY ar.id \
                       ORDER BY COALESCE(t.cover_path, al.cover_path) IS NULL, t.rowid_pk) AS n \
              FROM artists ar \
              JOIN track_credits c ON c.artist_pk = ar.id \
              JOIN tracks t ON t.rowid_pk = c.track_pk \
              LEFT JOIN albums al ON al.source = t.source AND al.source_album_id = t.source_album_id \
             WHERE ar.source = ?1 AND (?2 IS NULL OR ar.key = ?2)) \
          WHERE n = 1",
    )
    .bind(source.as_str())
    .bind(one)
    .fetch_all(pool)
    .await?;
    let firsts: Vec<(String, String)> = firsts
        .into_iter()
        .filter(|(artist, _)| !covers.contains_key(artist))
        .collect();
    let keys: Vec<String> = firsts.iter().map(|(_, track)| track.clone()).collect();
    let tracks: std::collections::HashMap<String, Track> = tracks_by_keys(pool, source, &keys)
        .await?
        .into_iter()
        .map(|track| (track.id.key().into_owned(), track))
        .collect();
    for (artist, key) in firsts {
        let cover = tracks.get(&key).map_or(CoverRef::None, CoverRef::for_track);
        if cover != CoverRef::None {
            covers.insert(artist, cover);
        }
    }
    Ok(covers)
}

pub async fn genres(pool: &SqlitePool, source: &Source) -> Result<Vec<String>, DbError> {
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT DISTINCT genre FROM albums WHERE source = ?1 AND genre != '' \
         ORDER BY genre COLLATE LOCALE",
    )
    .bind(source.as_str())
    .fetch_all(pool)
    .await?)
}

pub async fn album(
    pool: &SqlitePool,
    source: &Source,
    album_id: &str,
) -> Result<Option<Album>, DbError> {
    let src = source.as_str();
    let row = sqlx::query_as!(
        AlbumRow,
        r#"SELECT al.source_album_id, al.title, al.artist, al.genre, al.year, al.cover_path, al.manual_cover,
                  ar.key AS "artist_key?", ar.source_artist_id AS "artist_source_id?"
             FROM albums al LEFT JOIN artists ar ON ar.id = al.artist_pk
            WHERE al.source = ?1 AND al.source_album_id = ?2"#,
        src,
        album_id
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(Into::into))
}

pub async fn albums(pool: &SqlitePool, source: &Source) -> Result<Vec<Album>, DbError> {
    let rows = sqlx::query_as::<_, AlbumRow>(
        "SELECT al.source_album_id, al.title, al.artist, al.genre, al.year, al.cover_path, \
                al.manual_cover, ar.key AS artist_key, ar.source_artist_id AS artist_source_id \
           FROM albums al LEFT JOIN artists ar ON ar.id = al.artist_pk \
          WHERE al.source = ?1 \
          ORDER BY al.artist COLLATE LOCALE, al.title COLLATE LOCALE",
    )
    .bind(source.as_str())
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

/// The `WHERE` tail an album listing filters by, shared by its pages and its letter index.
fn album_filter(query: &AlbumQuery) -> Clauses {
    let mut c = Clauses::default();
    if !query.search.trim().is_empty() {
        let n = c.bind(Arg::Text(format!("%{}%", escape_like(query.search.trim()))));
        c.sql.push_str(&format!(
            " AND (al.title LIKE {n} ESCAPE '\\' OR al.artist LIKE {n} ESCAPE '\\')"
        ));
    }
    if let Some(genre) = &query.genre {
        let n = c.bind(Arg::Text(genre.clone()));
        c.sql.push_str(&format!(" AND al.genre = {n}"));
    }
    let years = c.year_range("al.year", query.year_from, query.year_to);
    c.sql.push_str(&years);
    if let Some(artist) = &query.artist_key {
        let n = c.bind(Arg::Text(artist.clone()));
        c.sql.push_str(&format!(" AND ar.key = {n}"));
    }
    if let Some(downloaded) = query.downloaded {
        let exists = if downloaded { "EXISTS" } else { "NOT EXISTS" };
        c.sql.push_str(&format!(
            " AND {exists} (SELECT 1 FROM tracks dt \
                JOIN offline_tracks o ON o.item_id = dt.track_key \
               WHERE dt.source = al.source AND dt.source_album_id = al.source_album_id)"
        ));
    }
    if let Some(offline) = query.offline {
        let exists = if offline { "EXISTS" } else { "NOT EXISTS" };
        c.sql.push_str(&format!(
            " AND {exists} (SELECT 1 FROM tracks ft \
               WHERE ft.source = al.source AND ft.source_album_id = al.source_album_id AND {})",
            plays_offline("ft.track_key", true)
        ));
    }
    if let Some(ids) = &query.ids {
        let slots: Vec<String> = ids.iter().map(|id| c.bind(Arg::Text(id.clone()))).collect();
        if slots.is_empty() {
            c.sql.push_str(" AND 0");
        } else {
            c.sql.push_str(&format!(
                " AND al.source_album_id IN ({})",
                slots.join(", ")
            ));
        }
    }
    c
}

/// Every album title `query` selects, in its order, for the jump rail's letter offsets.
pub async fn album_sort_titles(
    pool: &SqlitePool,
    query: &AlbumQuery,
) -> Result<Vec<String>, DbError> {
    let c = album_filter(query);
    let dir = query
        .sort
        .first()
        .map_or("ASC", |sort| direction(sort.direction));
    let sql = format!(
        "SELECT al.title FROM albums al LEFT JOIN artists ar ON ar.id = al.artist_pk \
          WHERE al.source = ?1{} \
          ORDER BY al.title COLLATE LOCALE {dir}, al.artist COLLATE LOCALE ASC, \
                   al.title COLLATE LOCALE ASC, al.rowid_pk ASC",
        c.sql
    );
    Ok(bind_scalar_args(
        sqlx::query_scalar::<_, String>(&sql).bind(query.source.as_str()),
        &c.args,
    )
    .fetch_all(pool)
    .await?)
}

/// One window of an album listing: filter, order and cut all run in SQL, and `total` counts the filtered set.
pub async fn albums_page(
    pool: &SqlitePool,
    query: &AlbumQuery,
    page: Page,
) -> Result<Listing<Album>, DbError> {
    let c = album_filter(query);
    let src = query.source.as_str();
    let from = "FROM albums al LEFT JOIN artists ar ON ar.id = al.artist_pk";

    let count_sql = format!("SELECT COUNT(*) {from} WHERE al.source = ?1{}", c.sql);
    let total = bind_scalar_args(sqlx::query_scalar::<_, i64>(&count_sql).bind(src), &c.args)
        .fetch_one(pool)
        .await?;

    // Only an order that reads the album's tracks pays for grouping them.
    let tracked = query.sort.iter().any(|sort| {
        matches!(
            sort.field,
            config::AlbumSortField::RecentlyAdded | config::AlbumSortField::TrackCount
        )
    });
    let tracks_join = if tracked {
        "LEFT JOIN (SELECT source_album_id, MAX(added_at) AS added_at, \
                           MAX(rowid_pk) AS last_pk, COUNT(*) AS n \
                      FROM tracks WHERE source = ?1 GROUP BY source_album_id) tc \
           ON tc.source_album_id = al.source_album_id"
    } else {
        ""
    };
    // An album was played when any of its tracks was, here or on the server.
    let played = query
        .sort
        .iter()
        .any(|sort| sort.field == config::AlbumSortField::LastPlayed);
    let played_join = if played {
        format!(
            "LEFT JOIN (SELECT t.source_album_id, MAX(pc.last_played_at) AS at \
                          FROM tracks t JOIN {PLAY_COUNTS} pc \
                            ON pc.source = t.source AND pc.track_key = t.track_key \
                         WHERE t.source = ?1 GROUP BY t.source_album_id) lp \
               ON lp.source_album_id = al.source_album_id"
        )
    } else {
        String::new()
    };
    let mut order: Vec<String> = Vec::new();
    for sort in &query.sort {
        let dir = direction(sort.direction);
        match sort.field {
            config::AlbumSortField::Title => order.push(format!("al.title COLLATE LOCALE {dir}")),
            config::AlbumSortField::Artist => order.push(format!("al.artist COLLATE LOCALE {dir}")),
            config::AlbumSortField::Year => order.push(format!("al.year {dir}")),
            config::AlbumSortField::Genre => order.push(format!("al.genre COLLATE LOCALE {dir}")),
            config::AlbumSortField::RecentlyAdded => {
                order.push(format!("COALESCE(tc.added_at, 0) {dir}"));
                order.push(format!("COALESCE(tc.last_pk, 0) {dir}"));
            }
            config::AlbumSortField::TrackCount => order.push(format!("COALESCE(tc.n, 0) {dir}")),
            // Never-played albums last, whichever the direction.
            config::AlbumSortField::LastPlayed => {
                order.push(format!("lp.at IS NULL, lp.at {dir}"));
            }
        }
    }
    order.push("al.artist COLLATE LOCALE ASC".into());
    order.push("al.title COLLATE LOCALE ASC".into());
    order.push("al.rowid_pk ASC".into());
    let (limit_n, offset_n) = c.page_slots();
    let sql = format!(
        "SELECT al.source_album_id, al.title, al.artist, al.genre, al.year, al.cover_path, \
                al.manual_cover, ar.key AS artist_key, ar.source_artist_id AS artist_source_id \
           {from} {tracks_join} {played_join} WHERE al.source = ?1{} \
          ORDER BY {} LIMIT ?{limit_n} OFFSET ?{offset_n}",
        c.sql,
        order.join(", "),
    );
    let rows = bind_args(sqlx::query_as::<_, AlbumRow>(&sql).bind(src), &c.args)
        .bind(i64::from(page.limit))
        .bind(i64::from(page.offset))
        .fetch_all(pool)
        .await?;
    Ok(Listing {
        total: total.max(0) as u32,
        rows: rows.into_iter().map(Into::into).collect(),
    })
}

/// Albums ordered by the newest track they hold, newest first, on the same
/// `added_at`-then-insertion order [`TrackSort::DateAdded`] uses. An album is
/// recent when its music is, not when its row happened to be written, and
/// ordering on the tracks is also what lets music added to an album Kopuz
/// already knows pull that album back up.
///
/// [`TrackSort::DateAdded`]: crate::TrackSort::DateAdded
pub async fn albums_recently_added(
    pool: &SqlitePool,
    source: &Source,
    limit: u32,
) -> Result<Vec<Album>, DbError> {
    let (_, albums) = albums_recently_added_page(pool, source, Page { offset: 0, limit }).await?;
    Ok(albums)
}

pub async fn albums_recently_added_page(
    pool: &SqlitePool,
    source: &Source,
    page: Page,
) -> Result<(u32, Vec<Album>), DbError> {
    let mut transaction = pool.begin().await?;
    let total = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM albums a WHERE a.source = ?1 AND EXISTS \
         (SELECT 1 FROM tracks t WHERE t.source = a.source AND t.source_album_id = a.source_album_id)",
    )
    .bind(source.as_str())
    .fetch_one(&mut *transaction)
    .await?;
    let rows = sqlx::query_as::<_, AlbumRow>(
        "SELECT al.source_album_id, al.title, al.artist, al.genre, al.year, al.cover_path, al.manual_cover, \
         ar.key AS artist_key, ar.source_artist_id AS artist_source_id \
         FROM albums al LEFT JOIN artists ar ON ar.id = al.artist_pk \
         JOIN tracks t ON t.source = al.source AND t.source_album_id = al.source_album_id \
         WHERE al.source = ?1 GROUP BY al.rowid_pk \
         ORDER BY MAX(t.added_at) DESC, MAX(t.rowid_pk) DESC LIMIT ?2 OFFSET ?3",
    )
    .bind(source.as_str())
    .bind(i64::from(page.limit))
    .bind(i64::from(page.offset))
    .fetch_all(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok((
        total.max(0) as u32,
        rows.into_iter().map(Into::into).collect(),
    ))
}

pub async fn favorites(pool: &SqlitePool, server_id: &str) -> Result<Vec<String>, DbError> {
    Ok(sqlx::query_scalar!(
        "SELECT ref FROM favorites WHERE server_id = ?1 AND dirty != 2 \
         ORDER BY rank, rowid",
        server_id
    )
    .fetch_all(pool)
    .await?)
}

pub async fn favorites_liked_at(
    pool: &SqlitePool,
    server_id: &str,
) -> Result<Vec<(String, i64)>, DbError> {
    Ok(sqlx::query_as(
        "SELECT ref, created_at FROM favorites WHERE server_id = ?1 AND dirty != 2 \
         ORDER BY rank, rowid",
    )
    .bind(server_id)
    .fetch_all(pool)
    .await?)
}

/// An album counts as played once any of its tracks has a play count or a place in the recent history.
pub async fn unplayed_albums(pool: &SqlitePool, source: &Source) -> Result<Vec<Album>, DbError> {
    let sql = format!(
        "SELECT al.source_album_id, al.title, al.artist, al.genre, al.year, al.cover_path, \
                al.manual_cover, ar.key AS artist_key, ar.source_artist_id AS artist_source_id \
           FROM albums al LEFT JOIN artists ar ON ar.id = al.artist_pk \
          WHERE al.source = ?1 \
            AND EXISTS (SELECT 1 FROM tracks t \
                         WHERE t.source = al.source AND t.source_album_id = al.source_album_id) \
            AND NOT EXISTS (SELECT 1 FROM tracks t \
                              JOIN {PLAY_COUNTS} lc \
                                ON lc.source = t.source AND lc.track_key = t.track_key \
                             WHERE t.source = al.source AND t.source_album_id = al.source_album_id \
                               AND lc.count > 0) \
            AND NOT EXISTS (SELECT 1 FROM tracks t \
                              JOIN recently_played rp \
                                ON rp.source = t.source AND rp.track_key = t.track_key \
                             WHERE t.source = al.source AND t.source_album_id = al.source_album_id) \
          ORDER BY al.artist COLLATE LOCALE, al.title COLLATE LOCALE",
    );
    let rows = sqlx::query_as::<_, AlbumRow>(&sql)
        .bind(source.as_str())
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

pub async fn is_favorite(pool: &SqlitePool, server_id: &str, ref_: &str) -> Result<bool, DbError> {
    let n: i64 = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM favorites WHERE server_id = ?1 AND ref = ?2 AND dirty != 2",
        server_id,
        ref_
    )
    .fetch_one(pool)
    .await?;
    Ok(n > 0)
}

#[cfg(test)]
mod tests;
