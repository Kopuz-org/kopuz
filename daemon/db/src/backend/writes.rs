//! Batch upserts and scan reconciliation. Each batch commits in one transaction.

use reader::models::{Album, Track};
use sqlx::SqlitePool;

use super::rows::service_str;
use crate::{DbError, QueueSnapshot, Source};

/// Insert or refresh tracks.
#[tracing::instrument(skip_all, fields(count = tracks.len(), source = %source.as_str()))]
pub async fn upsert_tracks(
    pool: &SqlitePool,
    source: &Source,
    tracks: &[Track],
) -> Result<(), DbError> {
    let src = source.as_str();
    let mut tx = pool.begin().await?;
    for t in tracks {
        upsert_track(&mut tx, src, t).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Re-file one track a scan read back from its file, and drop the album it left if that is now empty.
pub async fn refile_track(
    pool: &SqlitePool,
    source: &Source,
    track: &Track,
    album: &Album,
    left_album: &str,
) -> Result<(), DbError> {
    let src = source.as_str();
    let mut tx = pool.begin().await?;
    upsert_track(&mut tx, src, track).await?;
    upsert_album(&mut tx, src, album).await?;
    sqlx::query!(
        "DELETE FROM albums WHERE source = ?1 AND source_album_id = ?2 \
         AND NOT EXISTS (SELECT 1 FROM tracks WHERE source = ?1 AND source_album_id = ?2)",
        src,
        left_album
    )
    .execute(&mut *tx)
    .await?;
    prune_artists(&mut tx, src).await?;
    tx.commit().await?;
    Ok(())
}

async fn upsert_track(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    src: &str,
    t: &Track,
) -> Result<(), DbError> {
    let track_key = t.id.key().into_owned();
    let path = t.id.local_path().map(|p| p.to_string_lossy().into_owned());
    let service = t.id.service().map(|s| service_str(s).to_string());
    let duration = t.duration as i64;
    let khz = t.khz as i64;
    let bitrate = t.bitrate as i64;
    let bit_depth = i64::from(t.bit_depth);
    let bpm = t.bpm.map(f64::from);
    let track_number = t.track_number.map(|n| n as i64);
    let disc_number = t.disc_number.map(|n| n as i64);
    let rg_track_gain = t.replay_gain.track_gain_db.map(f64::from);
    let rg_track_peak = t.replay_gain.track_peak.map(f64::from);
    let rg_album_gain = t.replay_gain.album_gain_db.map(f64::from);
    let rg_album_peak = t.replay_gain.album_peak.map(f64::from);
    let explicit = i64::from(t.explicit);
    // A remote row is dated when first seen; a local one takes its file's time from the scan.
    // A listing that shows no play count (a liked-songs sync) keeps the one an earlier listing gave.
    let pk = sqlx::query_scalar!(
        "INSERT INTO tracks \
               (source, track_key, path, service, source_album_id, title, artist, album, duration, \
                khz, bitrate, track_number, disc_number, cover_path, added_at, \
                rg_track_gain, rg_track_peak, rg_album_gain, rg_album_peak, explicit, plays, bit_depth, bpm) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, \
                     CASE WHEN ?4 IS NULL THEN 0 ELSE unixepoch() END, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22) \
             ON CONFLICT(source, track_key) DO UPDATE SET \
               path=?3, service=?4, \
               source_album_id=CASE WHEN ?5 != '' THEN ?5 ELSE tracks.source_album_id END, \
               title=?6, artist=?7, album=?8, duration=?9, \
               khz=?10, bitrate=?11, track_number=?12, disc_number=?13, cover_path=?14, \
               rg_track_gain=?15, rg_track_peak=?16, rg_album_gain=?17, rg_album_peak=?18, \
               explicit=MAX(tracks.explicit, ?19), plays=COALESCE(?20, tracks.plays), bit_depth=?21, bpm=?22 \
             RETURNING rowid_pk AS \"pk!: i64\"",
        src,
        track_key,
        path,
        service,
        t.album_id,
        t.title,
        t.artist,
        t.album,
        duration,
        khz,
        bitrate,
        track_number,
        disc_number,
        t.cover,
        rg_track_gain,
        rg_track_peak,
        rg_album_gain,
        rg_album_peak,
        explicit,
        t.plays,
        bit_depth,
        bpm
    )
    .fetch_one(&mut **tx)
    .await?;
    write_track_children(tx, src, pk, t).await?;
    ensure_album(tx, src, pk, t).await?;
    Ok(())
}

/// The row a track bills first, which is the one its byline stands for: chosen by credit order, never by comparing names.
pub(crate) async fn first_credit(
    conn: &mut sqlx::SqliteConnection,
    track_pk: i64,
) -> Result<Option<i64>, DbError> {
    let artist = sqlx::query_scalar::<_, i64>(
        "SELECT artist_pk FROM track_credits WHERE track_pk = ?1 ORDER BY position LIMIT 1",
    )
    .bind(track_pk)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(artist)
}

/// The album a track names gets a row, never overwriting one a library sync or scan wrote.
async fn ensure_album(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    src: &str,
    pk: i64,
    t: &Track,
) -> Result<(), DbError> {
    if t.album_id.is_empty() {
        return Ok(());
    }
    let title = match t.album.is_empty() {
        true => "Singles",
        false => t.album.as_str(),
    };
    let derived: Option<bool> =
        sqlx::query_scalar("SELECT derived FROM albums WHERE source = ?1 AND source_album_id = ?2")
            .bind(src)
            .bind(&t.album_id)
            .fetch_optional(&mut **tx)
            .await?;
    if derived == Some(false) {
        return Ok(());
    }
    // The album's first track wrote its byline, so that track's own billing is the byline's row.
    let founder = sqlx::query_scalar::<_, Option<i64>>(
        "SELECT MIN(rowid_pk) FROM tracks WHERE source = ?1 AND source_album_id = ?2",
    )
    .bind(src)
    .bind(&t.album_id)
    .fetch_one(&mut **tx)
    .await?
    .unwrap_or(pk);
    let artist_pk = match credited_album_artist(tx, src, &t.album_id).await? {
        Some(shared) => Some(shared),
        None => first_credit(tx, founder).await?,
    };
    // A derived row follows its tracks' credits as they gain ids; a synced or scanned row stays as written.
    sqlx::query!(
        "INSERT INTO albums (source, source_album_id, title, artist, cover_path, artist_pk, derived) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1) ON CONFLICT(source, source_album_id) \
         DO UPDATE SET artist_pk = COALESCE(?6, albums.artist_pk) WHERE albums.derived = 1",
        src,
        t.album_id,
        title,
        t.artist,
        t.cover,
        artist_pk
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// The artist row `name` is filed under in `src`: by the id the source issued, else by the folded name.
pub(crate) async fn file_artist(
    conn: &mut sqlx::SqliteConnection,
    src: &str,
    name: &str,
    id: Option<&str>,
) -> Result<i64, DbError> {
    let name_key = utils::artist::normalize_artist_key(name);
    let pk = match id.map(str::trim).filter(|id| !id.is_empty()) {
        Some(id) => {

            sqlx::query_scalar!(
                "INSERT INTO artists (source, source_artist_id, name, name_key, key) VALUES (?1, ?2, ?3, ?4, ?2) \
                 ON CONFLICT(source, source_artist_id) DO UPDATE SET \
                   name = CASE WHEN artists.named_by_source = 1 THEN artists.name ELSE ?3 END, \
                   name_key = CASE WHEN artists.named_by_source = 1 THEN artists.name_key ELSE ?4 END \
                 RETURNING id AS \"id!: i64\"",
                src,
                id,
                name,
                name_key
            )
            .fetch_one(&mut *conn)
            .await?
        }
        None => {

            sqlx::query_scalar!(
                "INSERT INTO artists (source, name, name_key, key) VALUES (?1, ?2, ?3, lower(hex(randomblob(16)))) \
                 ON CONFLICT(source, name_key) WHERE source_artist_id IS NULL \
                 DO UPDATE SET name = artists.name \
                 RETURNING id AS \"id!: i64\"",
                src,
                name,
                name_key
            )
            .fetch_one(&mut *conn)
            .await?
        }
    };
    Ok(pk)
}

/// Drop `src`'s artists nothing credits or bills any more.
pub(crate) async fn prune_artists(
    conn: &mut sqlx::SqliteConnection,
    src: &str,
) -> Result<(), DbError> {
    sqlx::query!(
        "DELETE FROM artists WHERE source = ?1 \
         AND NOT EXISTS (SELECT 1 FROM track_credits c WHERE c.artist_pk = artists.id) \
         AND NOT EXISTS (SELECT 1 FROM albums a WHERE a.artist_pk = artists.id)",
        src
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query!(
        "DELETE FROM artist_images WHERE source = ?1 \
         AND NOT EXISTS (SELECT 1 FROM artists a WHERE a.source = ?1 AND a.key = artist_images.artist_key)",
        src
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The `(name, id)` credits a row stores under `src`: the source's own, else its names unlinked.
fn stored_credits<'a>(t: &'a Track, src: &str) -> Vec<(&'a str, Option<&'a str>)> {
    let credits: Vec<(&str, Option<&str>)> = match t.credits.is_empty() {
        false => t
            .credits
            .iter()
            .map(|credit| {
                let id = match &credit.source {
                    Some(issuer) if issuer.as_str() != src => None,
                    _ => credit.id.as_deref(),
                };
                (credit.name.as_str(), id)
            })
            .collect(),
        true if t.artists.is_empty() => vec![(t.artist.as_str(), None)],
        true => t.artists.iter().map(|name| (name.as_str(), None)).collect(),
    };
    credits
        .into_iter()
        .map(|(name, id)| (name.trim(), id))
        .filter(|(name, _)| !name.is_empty())
        .collect()
}

/// Write a track's credits and MusicBrainz ids beside its row.
pub(crate) async fn write_track_children(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    src: &str,
    pk: i64,
    t: &Track,
) -> Result<(), DbError> {
    let linked: i64 = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM track_credits c JOIN artists a ON a.id = c.artist_pk \
         WHERE c.track_pk = ?1 AND a.source_artist_id IS NOT NULL",
        pk
    )
    .fetch_one(&mut **tx)
    .await?;
    if !t.credits.is_empty() || linked == 0 {
        sqlx::query!("DELETE FROM track_credits WHERE track_pk = ?1", pk)
            .execute(&mut **tx)
            .await?;
        for (position, (name, id)) in stored_credits(t, src).into_iter().enumerate() {
            let position = position as i64;
            let artist_pk = file_artist(tx, src, name, id).await?;
            sqlx::query!(
                "INSERT INTO track_credits (track_pk, position, artist_pk, name) \
                 VALUES (?1, ?2, ?3, ?4)",
                pk,
                position,
                artist_pk,
                name
            )
            .execute(&mut **tx)
            .await?;
        }
    }

    let (release, recording, track) = (
        &t.musicbrainz_release_id,
        &t.musicbrainz_recording_id,
        &t.musicbrainz_track_id,
    );
    if release.is_none() && recording.is_none() && track.is_none() {
        sqlx::query!("DELETE FROM track_musicbrainz WHERE track_pk = ?1", pk)
            .execute(&mut **tx)
            .await?;
    } else {
        sqlx::query!(
            "INSERT INTO track_musicbrainz (track_pk, release_id, recording_id, track_id) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(track_pk) DO UPDATE SET \
               release_id = ?2, recording_id = ?3, track_id = ?4",
            pk,
            release,
            recording,
            track
        )
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Stamp each `(track_key, unix_secs)` as the track's date added. Only rows that
/// have never been stamped are touched, so the value survives everything that
/// rewrites a file afterwards: a tag edit bumping the mtime must not make a
/// track look freshly added.
#[tracing::instrument(skip_all, fields(count = stamps.len(), source = %source.as_str()))]
pub async fn stamp_added_at(
    pool: &SqlitePool,
    source: &Source,
    stamps: &[(String, i64)],
) -> Result<(), DbError> {
    if stamps.is_empty() {
        return Ok(());
    }
    let src = source.as_str();
    let mut tx = pool.begin().await?;
    for (track_key, added_at) in stamps {
        sqlx::query!(
            "UPDATE tracks SET added_at = ?3 \
             WHERE source = ?1 AND track_key = ?2 AND added_at = 0",
            src,
            track_key,
            added_at
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[tracing::instrument(skip_all, fields(count = albums.len(), source = %source.as_str()))]
pub async fn upsert_albums(
    pool: &SqlitePool,
    source: &Source,
    albums: &[Album],
) -> Result<(), DbError> {
    let src = source.as_str();
    let mut tx = super::begin_immediate(pool).await?;
    for a in albums {
        upsert_album(&mut tx, src, a).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// The artist an unlinked album is billed to when every track credits several of the same artist rows, matched by row, never by name.
async fn credited_album_artist(
    conn: &mut sqlx::SqliteConnection,
    src: &str,
    album_id: &str,
) -> Result<Option<i64>, DbError> {
    let credits: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT c.track_pk, c.artist_pk FROM track_credits c \
         JOIN tracks t ON t.rowid_pk = c.track_pk \
         WHERE t.source = ?1 AND t.source_album_id = ?2 ORDER BY c.track_pk, c.position",
    )
    .bind(src)
    .bind(album_id)
    .fetch_all(conn)
    .await?;
    Ok(album_artist_among(&credits))
}

/// `credits` are `(track_pk, artist_pk)` rows in track then credit order.
fn album_artist_among(credits: &[(i64, i64)]) -> Option<i64> {
    use std::collections::{HashMap, HashSet};

    let first_track = credits.first()?.0;
    let mut first_artists = Vec::new();
    let mut first_seen = HashSet::new();
    let mut track_count: usize = 0;
    let mut last_track: Option<i64> = None;
    let mut per_track_seen = HashSet::new();
    let mut appearances: HashMap<i64, usize> = HashMap::new();

    for &(track, artist) in credits {
        if last_track != Some(track) {
            track_count += 1;
            last_track = Some(track);
            per_track_seen.clear();
        }
        if track == first_track && first_seen.insert(artist) {
            first_artists.push(artist);
        }
        if per_track_seen.insert(artist) {
            *appearances.entry(artist).or_insert(0) += 1;
        }
    }

    let mut shared = first_artists
        .into_iter()
        .filter(|artist| appearances.get(artist).copied().unwrap_or(0) == track_count);
    let first = shared.next()?;
    // A single shared artist may sit under someone else's byline (Various Artists over one track); several are the byline itself.
    shared.next().map(|_| first)
}

async fn upsert_album(
    conn: &mut sqlx::SqliteConnection,
    src: &str,
    a: &Album,
) -> Result<(), DbError> {
    let year = a.year as i64;
    let manual = a.manual_cover as i64;
    let cover = a
        .cover_path
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned());
    let billed = a.artist.trim();
    let artist_id = a
        .artist_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty());
    let artist_pk = match (billed.is_empty(), artist_id) {
        (true, _) => None,
        (false, Some(id)) => Some(file_artist(conn, src, billed, Some(id)).await?),
        (false, None) => match credited_album_artist(conn, src, &a.id).await? {
            Some(pk) => Some(pk),
            None => Some(file_artist(conn, src, billed, None).await?),
        },
    };

    sqlx::query!(
            "INSERT INTO albums (source, source_album_id, title, artist, genre, year, cover_path, manual_cover, artist_pk) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
             ON CONFLICT(source, source_album_id) DO UPDATE SET \
               title=?3, artist=?4, genre=?5, year=?6, \
               cover_path=COALESCE(?7, albums.cover_path), \
               manual_cover=MAX(?8, albums.manual_cover), \
               artist_pk=?9, derived=0",
            src,
            a.id,
            a.title,
            a.artist,
            a.genre,
            year,
            cover,
            manual,
            artist_pk
        )
        .execute(conn)
        .await?;
    Ok(())
}

/// Recompute `artist_pk` for albums without an explicit `artist_id` once their tracks'
/// credits have been persisted, so composite album bylines link to their first shared
/// track credit on the first scan.
pub async fn finalize_album_artists(
    pool: &SqlitePool,
    source: &Source,
    albums: &[Album],
) -> Result<(), DbError> {
    let src = source.as_str();
    let mut tx = super::begin_immediate(pool).await?;
    for a in albums {
        let billed = a.artist.trim();
        let has_artist_id = a
            .artist_id
            .as_deref()
            .is_some_and(|id| !id.trim().is_empty());
        if billed.is_empty() || has_artist_id {
            continue;
        }
        if let Some(pk) = credited_album_artist(&mut tx, src, &a.id).await? {
            sqlx::query(
                "UPDATE albums SET artist_pk = ?3 WHERE source = ?1 AND source_album_id = ?2",
            )
            .bind(src)
            .bind(&a.id)
            .bind(pk)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

#[tracing::instrument(skip_all, fields(server_id = %server_id, on))]
pub async fn set_favorite(
    pool: &SqlitePool,
    server_id: &str,
    ref_: &str,
    on: bool,
) -> Result<(), DbError> {
    if on {
        sqlx::query!(
            "INSERT INTO favorites (server_id, ref, dirty, rank) \
             SELECT ?1, ?2, 1, COALESCE(MIN(rank), 0) - 1 FROM favorites WHERE server_id = ?1 \
             ON CONFLICT(server_id, ref) DO UPDATE SET dirty = 1",
            server_id,
            ref_
        )
        .execute(pool)
        .await?;
    } else {
        let mut tx = pool.begin().await?;

        sqlx::query!(
            "DELETE FROM favorites WHERE server_id = ?1 AND ref = ?2 AND dirty = 1",
            server_id,
            ref_
        )
        .execute(&mut *tx)
        .await?;
        sqlx::query!(
            "UPDATE favorites SET dirty = 2 WHERE server_id = ?1 AND ref = ?2 AND dirty = 0",
            server_id,
            ref_
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
    }
    Ok(())
}

pub async fn dirty_favorites(pool: &SqlitePool, server_id: &str) -> Result<Vec<String>, DbError> {
    Ok(sqlx::query_scalar!(
        "SELECT ref FROM favorites WHERE server_id = ?1 AND dirty = 1",
        server_id
    )
    .fetch_all(pool)
    .await?)
}

pub async fn dirty_unlikes(pool: &SqlitePool, server_id: &str) -> Result<Vec<String>, DbError> {
    Ok(sqlx::query_scalar!(
        "SELECT ref FROM favorites WHERE server_id = ?1 AND dirty = 2",
        server_id
    )
    .fetch_all(pool)
    .await?)
}

#[tracing::instrument(skip_all, fields(server_id = %server_id))]
pub async fn discard_pending_favorites(pool: &SqlitePool, server_id: &str) -> Result<(), DbError> {
    sqlx::query("DELETE FROM favorites WHERE server_id = ?1 AND dirty != 0")
        .bind(server_id)
        .execute(pool)
        .await?;
    Ok(())
}

#[tracing::instrument(skip_all, fields(server_id = %server_id))]
pub async fn clear_favorite_dirty(
    pool: &SqlitePool,
    server_id: &str,
    ref_: &str,
) -> Result<(), DbError> {
    let mut tx = pool.begin().await?;
    sqlx::query!(
        "DELETE FROM favorites WHERE server_id = ?1 AND ref = ?2 AND dirty = 2",
        server_id,
        ref_
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "UPDATE favorites SET dirty = 0 WHERE server_id = ?1 AND ref = ?2 AND dirty = 1",
        server_id,
        ref_
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

#[tracing::instrument(skip_all, fields(server_id = %server_id, count = refs.len()))]
pub async fn replace_favorites_clean(
    pool: &SqlitePool,
    server_id: &str,
    refs: &[String],
) -> Result<(), DbError> {
    let keep_json = serde_json::to_string(refs)?;
    let mut tx = pool.begin().await?;

    sqlx::query!(
        "DELETE FROM favorites WHERE server_id = ?1 AND dirty = 0 \
         AND ref NOT IN (SELECT value FROM json_each(?2))",
        server_id,
        keep_json
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO favorites (server_id, ref, dirty, rank) \
         SELECT ?1, CAST(value AS TEXT), 0, CAST(key AS INTEGER) FROM json_each(?2) WHERE true \
         ON CONFLICT(server_id, ref) DO UPDATE SET rank = excluded.rank",
    )
    .bind(server_id)
    .bind(&keep_json)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Upsert one page of a streaming favorites sync: each ref becomes a clean row
/// at `start_rank + offset` (preserving the remote's newest-first order) and is
/// stamped with `epoch` so the end-of-stream sweep can tell what's still live.
/// Existing rows are updated in place (rank + epoch); a dirty row keeps its flag
/// (pending local toggle), it just gets re-stamped so the sweep won't drop it.
#[tracing::instrument(skip_all, fields(server_id = %server_id, count = refs.len()))]
pub async fn upsert_favorites_page(
    pool: &SqlitePool,
    server_id: &str,
    refs: &[String],
    start_rank: i64,
    epoch: i64,
) -> Result<(), DbError> {
    let refs_json = serde_json::to_string(refs)?;
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO favorites (server_id, ref, dirty, rank, epoch) \
         SELECT ?1, CAST(value AS TEXT), 0, ?3 + CAST(key AS INTEGER), ?4 \
         FROM json_each(?2) WHERE true \
         ON CONFLICT(server_id, ref) DO UPDATE SET rank = excluded.rank, epoch = excluded.epoch",
    )
    .bind(server_id)
    .bind(refs_json)
    .bind(start_rank)
    .bind(epoch)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// End-of-stream sweep: drop clean rows NOT re-stamped with the current sync's
/// `epoch` — i.e. liked items the remote no longer has. Dirty rows (pending
/// local likes/unlikes) survive, exactly as in `replace_favorites_clean`.
#[tracing::instrument(skip_all, fields(server_id = %server_id))]
pub async fn sweep_favorites(
    pool: &SqlitePool,
    server_id: &str,
    epoch: i64,
) -> Result<(), DbError> {
    sqlx::query!(
        "DELETE FROM favorites WHERE server_id = ?1 AND dirty = 0 AND epoch != ?2",
        server_id,
        epoch
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Delete tracks, and the albums they were the last tracks of. An album that
/// had none to begin with stays: some sources sync albums without their tracks.
#[tracing::instrument(skip_all, fields(count = keys.len(), source = %source.as_str()))]
pub async fn delete_tracks(
    pool: &SqlitePool,
    source: &Source,
    keys: &[String],
) -> Result<u64, DbError> {
    if keys.is_empty() {
        return Ok(0);
    }
    let keys_json = serde_json::to_string(keys)?;
    let src = source.as_str();
    let mut tx = pool.begin().await?;
    // Before the tracks go, while they still say which albums they belong to.
    sqlx::query(
        "DELETE FROM albums WHERE source = ?1 \
         AND source_album_id IN (SELECT source_album_id FROM tracks WHERE source = ?1 \
             AND track_key IN (SELECT value FROM json_each(?2))) \
         AND NOT EXISTS (SELECT 1 FROM tracks t \
             WHERE t.source = ?1 AND t.source_album_id = albums.source_album_id \
             AND t.track_key NOT IN (SELECT value FROM json_each(?2)))",
    )
    .bind(src)
    .bind(&keys_json)
    .execute(&mut *tx)
    .await?;
    let res = sqlx::query!(
        "DELETE FROM tracks WHERE source = ?1 \
         AND track_key IN (SELECT value FROM json_each(?2))",
        src,
        keys_json
    )
    .execute(&mut *tx)
    .await?;
    prune_artists(&mut tx, src).await?;
    tx.commit().await?;
    Ok(res.rows_affected())
}

/// Drop a source's tracks/albums not present in the keep-sets (post-sync
/// reconcile — the replacement for clear-and-repopulate). One transaction, so
/// a failure can't leave tracks pruned but their albums behind.
#[tracing::instrument(skip_all, fields(source = %source.as_str()))]
pub async fn prune_source(
    pool: &SqlitePool,
    source: &Source,
    keep_track_keys: &[String],
    keep_album_ids: &[String],
) -> Result<(), DbError> {
    let src = source.as_str();
    let keep_tracks = serde_json::to_string(keep_track_keys)?;
    let keep_albums = serde_json::to_string(keep_album_ids)?;
    let mut tx = pool.begin().await?;
    sqlx::query!(
        "DELETE FROM tracks WHERE source = ?1 \
         AND track_key NOT IN (SELECT value FROM json_each(?2)) \
         AND track_key NOT IN (SELECT pt.track_ref FROM playlist_tracks pt \
             JOIN playlists p ON p.rowid_pk = pt.playlist_pk WHERE p.source = ?1) \
         AND track_key NOT IN (SELECT ref FROM favorites WHERE server_id = ?1)",
        src,
        keep_tracks
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM albums WHERE source = ?1 \
         AND source_album_id NOT IN (SELECT value FROM json_each(?2)) \
         AND source_album_id NOT IN (SELECT source_album_id FROM tracks WHERE source = ?1)",
        src,
        keep_albums
    )
    .execute(&mut *tx)
    .await?;
    prune_artists(&mut tx, src).await?;
    tx.commit().await?;
    Ok(())
}

#[tracing::instrument(skip_all, fields(album_id = %album_id, source = %source.as_str()))]
pub async fn delete_album(
    pool: &SqlitePool,
    source: &Source,
    album_id: &str,
) -> Result<(), DbError> {
    let src = source.as_str();
    let mut tx = pool.begin().await?;
    sqlx::query!(
        "DELETE FROM tracks WHERE source = ?1 AND source_album_id = ?2",
        src,
        album_id
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "DELETE FROM albums WHERE source = ?1 AND source_album_id = ?2",
        src,
        album_id
    )
    .execute(&mut *tx)
    .await?;
    prune_artists(&mut tx, src).await?;
    tx.commit().await?;
    Ok(())
}

#[tracing::instrument(skip_all, fields(source = %source.as_str(), id = %id))]
pub async fn name_artist(
    pool: &SqlitePool,
    source: &Source,
    id: &str,
    name: &str,
) -> Result<bool, DbError> {
    let mut conn = pool.acquire().await?;
    rename_artist(&mut conn, source.as_str(), id, name).await
}

/// [`name_artist`] for each `(id, name)` a listing reports, in one transaction; answers how many rows changed.
#[tracing::instrument(skip_all, fields(source = %source.as_str(), count = named.len()))]
pub async fn name_artists(
    pool: &SqlitePool,
    source: &Source,
    named: &[(String, String)],
) -> Result<usize, DbError> {
    let src = source.as_str();
    let mut tx = pool.begin().await?;
    let mut changed = 0;
    for (id, name) in named {
        changed += usize::from(rename_artist(&mut tx, src, id, name).await?);
    }
    tx.commit().await?;
    Ok(changed)
}

async fn rename_artist(
    conn: &mut sqlx::SqliteConnection,
    src: &str,
    id: &str,
    name: &str,
) -> Result<bool, DbError> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(false);
    }
    let name_key = utils::artist::normalize_artist_key(name);
    let changed = sqlx::query!(
        "UPDATE artists SET name = ?3, name_key = ?4, named_by_source = 1 \
          WHERE source = ?1 AND source_artist_id = ?2 \
            AND (name IS NOT ?3 OR named_by_source = 0)",
        src,
        id,
        name,
        name_key
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok(changed > 0)
}

#[tracing::instrument(skip_all, fields(source = %source.as_str(), artist_key = %artist_key, kind = %kind))]
pub async fn set_artist_image(
    pool: &SqlitePool,
    source: &Source,
    artist_key: &str,
    kind: &str,
    image_ref: Option<&str>,
) -> Result<(), DbError> {
    let src = source.as_str();
    match image_ref {
        Some(r) => {
            sqlx::query!(
                "INSERT INTO artist_images (source, artist_key, kind, image_ref) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT(source, artist_key, kind) DO UPDATE SET image_ref = ?4",
                src,
                artist_key,
                kind,
                r
            )
            .execute(pool)
            .await?;
        }
        None => {
            sqlx::query!(
                "DELETE FROM artist_images WHERE source = ?1 AND artist_key = ?2 AND kind = ?3",
                src,
                artist_key,
                kind
            )
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

pub async fn clear_placeholder_artist_image(
    pool: &SqlitePool,
    source: &Source,
    artist_key: &str,
    kind: &str,
) -> Result<bool, DbError> {
    let result = sqlx::query(
        "DELETE FROM artist_images \
         WHERE source = ?1 AND artist_key = ?2 AND kind = ?3 \
           AND (trim(image_ref, char(9, 10, 13, 32)) = '' \
             OR instr(image_ref, '/artist//') > 0 \
             OR instr(lower(image_ref), 'd41d8cd98f00b204e9800998ecf8427e') > 0)",
    )
    .bind(source.as_str())
    .bind(artist_key)
    .bind(kind)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

#[tracing::instrument(skip_all, fields(album_id = %album_id, source = %source.as_str()))]
pub async fn update_album_cover(
    pool: &SqlitePool,
    source: &Source,
    album_id: &str,
    cover_path: Option<&str>,
    manual: bool,
) -> Result<(), DbError> {
    let src = source.as_str();
    let m = manual as i64;
    sqlx::query!(
        "UPDATE albums SET cover_path = ?3, manual_cover = ?4 \
         WHERE source = ?1 AND source_album_id = ?2",
        src,
        album_id,
        cover_path,
        m
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[tracing::instrument(skip_all, fields(album_id = %album_id, source = %source.as_str()))]
pub async fn update_album_cover_if_not_manual(
    pool: &SqlitePool,
    source: &Source,
    album_id: &str,
    cover_path: &str,
) -> Result<bool, DbError> {
    let result = sqlx::query(
        "UPDATE albums SET cover_path = ?3 \
         WHERE source = ?1 AND source_album_id = ?2 AND manual_cover = 0",
    )
    .bind(source.as_str())
    .bind(album_id)
    .bind(cover_path)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() != 0)
}

#[tracing::instrument(skip_all, fields(pl_id = %pl_id, source = %source.as_str()))]
pub async fn rename_playlist(
    pool: &SqlitePool,
    source: &Source,
    pl_id: &str,
    name: &str,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO playlists (source, source_pl_id, name) VALUES (?1, ?2, ?3) \
         ON CONFLICT(source, source_pl_id) DO UPDATE SET name = ?3",
    )
    .bind(source.as_str())
    .bind(pl_id)
    .bind(name)
    .execute(pool)
    .await?;
    Ok(())
}

#[tracing::instrument(skip_all, fields(pl_id = %pl_id, source = %source.as_str()))]
pub async fn upsert_playlist_meta(
    pool: &SqlitePool,
    source: &Source,
    pl_id: &str,
    name: &str,
    cover_path: Option<&str>,
    image_tag: Option<&str>,
) -> Result<(), DbError> {
    let src = source.as_str();
    sqlx::query!(
        "INSERT INTO playlists (source, source_pl_id, name, cover_path, image_tag) \
         VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT(source, source_pl_id) DO UPDATE SET name=?3, cover_path=?4, image_tag=?5",
        src,
        pl_id,
        name,
        cover_path,
        image_tag
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[tracing::instrument(skip_all, fields(pl_id = %pl_id, source = %source.as_str()))]
pub async fn delete_playlist(
    pool: &SqlitePool,
    source: &Source,
    pl_id: &str,
) -> Result<(), DbError> {
    let src = source.as_str();
    sqlx::query!(
        "DELETE FROM playlists WHERE source = ?1 AND source_pl_id = ?2",
        src,
        pl_id
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Resolve a playlist's `rowid_pk`, creating the playlist row (name = id) if it
/// doesn't exist yet. Shared by the membership writers below.
async fn resolve_or_create_pk(
    conn: &mut sqlx::SqliteConnection,
    src: &str,
    pl_id: &str,
) -> Result<i64, DbError> {
    let existing: Option<i64> = sqlx::query_scalar!(
        "SELECT rowid_pk FROM playlists WHERE source = ?1 AND source_pl_id = ?2",
        src,
        pl_id
    )
    .fetch_optional(&mut *conn)
    .await?
    .flatten();
    if let Some(pk) = existing {
        return Ok(pk);
    }
    let res = sqlx::query!(
        "INSERT INTO playlists (source, source_pl_id, name) VALUES (?1, ?2, ?2)",
        src,
        pl_id
    )
    .execute(&mut *conn)
    .await?;
    Ok(res.last_insert_rowid())
}

/// Replace ONE playlist's membership (creating the playlist row if absent) —
/// playlist-scoped, never the whole store. For reorders and full rebuilds.
#[tracing::instrument(skip_all, fields(count = entries.len(), source = %source.as_str(), pl_id))]
pub async fn set_playlist_tracks(
    pool: &SqlitePool,
    source: &Source,
    pl_id: &str,
    entries: &[reader::PlaylistEntry],
) -> Result<(), DbError> {
    let src = source.as_str();

    let mut tx = super::begin_immediate(pool).await?;
    let pk = resolve_or_create_pk(&mut tx, src, pl_id).await?;
    sqlx::query!("DELETE FROM playlist_tracks WHERE playlist_pk = ?1", pk)
        .execute(&mut *tx)
        .await?;
    for (pos, entry) in entries.iter().enumerate() {
        let pos = pos as i64;
        sqlx::query!(
            "INSERT INTO playlist_tracks (playlist_pk, position, track_ref, item_id) \
             VALUES (?1, ?2, ?3, ?4)",
            pk,
            pos,
            entry.key,
            entry.item_id
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// One playlist's entries in order, each with the id the source gave it.
pub async fn playlist_entries(
    pool: &SqlitePool,
    source: &Source,
    pl_id: &str,
) -> Result<Vec<reader::PlaylistEntry>, DbError> {
    let src = source.as_str();
    let rows = sqlx::query!(
        "SELECT pt.track_ref, pt.item_id FROM playlist_tracks pt \
         JOIN playlists p ON p.rowid_pk = pt.playlist_pk \
         WHERE p.source = ?1 AND p.source_pl_id = ?2 ORDER BY pt.position",
        src,
        pl_id
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| reader::PlaylistEntry {
            key: row.track_ref,
            item_id: row.item_id,
        })
        .collect())
}

/// Remove the entry at `index` in play order, so a track listed twice loses only that copy.
#[tracing::instrument(skip(pool), fields(source = %source.as_str(), pl_id, index))]
pub async fn remove_playlist_entry(
    pool: &SqlitePool,
    source: &Source,
    pl_id: &str,
    index: usize,
) -> Result<(), DbError> {
    let src = source.as_str();
    let index = index as i64;
    sqlx::query!(
        "DELETE FROM playlist_tracks WHERE rowid = ( \
           SELECT pt.rowid FROM playlist_tracks pt \
           JOIN playlists p ON p.rowid_pk = pt.playlist_pk \
           WHERE p.source = ?1 AND p.source_pl_id = ?2 \
           ORDER BY pt.position LIMIT 1 OFFSET ?3)",
        src,
        pl_id,
        index
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Append `refs` to one playlist (creating it if absent), skipping any ref
/// already present so a track is never duplicated. Existing rows are untouched.
#[tracing::instrument(skip_all, fields(count = refs.len(), source = %source.as_str(), pl_id))]
pub async fn add_playlist_tracks(
    pool: &SqlitePool,
    source: &Source,
    pl_id: &str,
    refs: &[String],
) -> Result<(), DbError> {
    let src = source.as_str();
    let mut tx = super::begin_immediate(pool).await?;
    let pk = resolve_or_create_pk(&mut tx, src, pl_id).await?;
    let mut present: std::collections::HashSet<String> = sqlx::query_scalar!(
        "SELECT track_ref FROM playlist_tracks WHERE playlist_pk = ?1",
        pk
    )
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
    let max_pos: Option<i64> = sqlx::query_scalar!(
        "SELECT MAX(position) AS \"m?: i64\" FROM playlist_tracks WHERE playlist_pk = ?1",
        pk
    )
    .fetch_one(&mut *tx)
    .await?;
    let mut next = max_pos.map_or(0, |m| m + 1);
    for r in refs {
        if present.insert(r.clone()) {
            sqlx::query!(
                "INSERT INTO playlist_tracks (playlist_pk, position, track_ref) VALUES (?1, ?2, ?3)",
                pk,
                next,
                r
            )
            .execute(&mut *tx)
            .await?;
            next += 1;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// Remove every occurrence of each ref from one playlist. No-op if the playlist
/// or a ref is absent. Leaves gaps in `position` — reads are `ORDER BY position`,
/// so the surviving order is unaffected.
#[tracing::instrument(skip_all, fields(count = refs.len(), source = %source.as_str(), pl_id))]
pub async fn remove_playlist_tracks(
    pool: &SqlitePool,
    source: &Source,
    pl_id: &str,
    refs: &[String],
) -> Result<(), DbError> {
    if refs.is_empty() {
        return Ok(());
    }
    let src = source.as_str();
    let mut tx = super::begin_immediate(pool).await?;
    let pk: Option<i64> = sqlx::query_scalar!(
        "SELECT rowid_pk FROM playlists WHERE source = ?1 AND source_pl_id = ?2",
        src,
        pl_id
    )
    .fetch_optional(&mut *tx)
    .await?
    .flatten();
    let Some(pk) = pk else {
        return Ok(());
    };
    for r in refs {
        sqlx::query!(
            "DELETE FROM playlist_tracks WHERE playlist_pk = ?1 AND track_ref = ?2",
            pk,
            r
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[tracing::instrument(skip(pool, entries), fields(pl_id = %pl_id, count = entries.len(), start = start_position))]
pub async fn upsert_playlist_tracks_page(
    pool: &SqlitePool,
    source: &Source,
    pl_id: &str,
    entries: &[reader::PlaylistEntry],
    start_position: i64,
    epoch: i64,
) -> Result<(), DbError> {
    let src = source.as_str();

    let mut tx = super::begin_immediate(pool).await?;
    let pk = resolve_or_create_pk(&mut tx, src, pl_id).await?;
    for (i, entry) in entries.iter().enumerate() {
        let pos = start_position + i as i64;

        sqlx::query!(
            "INSERT INTO playlist_tracks (playlist_pk, position, track_ref, epoch, item_id) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT(playlist_pk, position) DO UPDATE SET track_ref = excluded.track_ref, \
               epoch = excluded.epoch, item_id = excluded.item_id",
            pk,
            pos,
            entry.key,
            epoch,
            entry.item_id
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[tracing::instrument(skip(pool), fields(pl_id = %pl_id))]
pub async fn sweep_playlist_tracks(
    pool: &SqlitePool,
    source: &Source,
    pl_id: &str,
    epoch: i64,
) -> Result<(), DbError> {
    let src = source.as_str();
    let pk: Option<i64> = sqlx::query_scalar!(
        "SELECT rowid_pk FROM playlists WHERE source = ?1 AND source_pl_id = ?2",
        src,
        pl_id
    )
    .fetch_optional(pool)
    .await?
    .flatten();
    let Some(pk) = pk else {
        return Ok(());
    };
    sqlx::query!(
        "DELETE FROM playlist_tracks WHERE playlist_pk = ?1 AND epoch != ?2",
        pk,
        epoch
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[tracing::instrument(skip(pool), fields(id = %id))]
pub async fn create_folder(pool: &SqlitePool, id: &str, name: &str) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO folders (id, source, name) VALUES (?1, 'local', ?2) \
         ON CONFLICT(id) DO UPDATE SET name = excluded.name",
        id,
        name
    )
    .execute(pool)
    .await?;
    Ok(())
}

#[tracing::instrument(skip(pool), fields(id = %id))]
pub async fn rename_folder(pool: &SqlitePool, id: &str, name: &str) -> Result<(), DbError> {
    sqlx::query!("UPDATE folders SET name = ?2 WHERE id = ?1", id, name)
        .execute(pool)
        .await?;
    Ok(())
}

#[tracing::instrument(skip(pool), fields(id = %id))]
pub async fn delete_folder(pool: &SqlitePool, id: &str) -> Result<(), DbError> {
    sqlx::query!("DELETE FROM folders WHERE id = ?1", id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Move one playlist into `folder_id`, or out of every folder when `None`.
/// Membership is single-folder, so the playlist's existing rows are cleared
/// first, then one is appended at the end of the target folder.
#[tracing::instrument(skip(pool), fields(playlist_ref = %playlist_ref))]
pub async fn set_playlist_folder(
    pool: &SqlitePool,
    playlist_ref: &str,
    folder_id: Option<&str>,
) -> Result<(), DbError> {
    let mut tx = pool.begin().await?;
    sqlx::query!(
        "DELETE FROM folder_playlists WHERE playlist_ref = ?1",
        playlist_ref
    )
    .execute(&mut *tx)
    .await?;
    if let Some(fid) = folder_id {
        sqlx::query!(
            "INSERT OR IGNORE INTO folder_playlists (folder_id, playlist_ref, position) \
             SELECT ?1, ?2, COALESCE(MAX(position) + 1, 0) \
             FROM folder_playlists WHERE folder_id = ?1",
            fid,
            playlist_ref
        )
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Register (`Some`) or forget (`None`) one track's downloaded copy under the legacy unscoped partition.
#[tracing::instrument(skip_all, fields(item_id = %item_id))]
pub async fn set_offline_track(
    pool: &SqlitePool,
    item_id: &str,
    path: Option<&str>,
) -> Result<(), DbError> {
    set_offline_track_in(pool, "", item_id, path).await
}

/// Register (`Some`) or forget (`None`) one track's downloaded copy scoped to `source`.
#[tracing::instrument(skip_all, fields(source = %source.as_str(), item_id = %item_id))]
pub async fn set_offline_track_for(
    pool: &SqlitePool,
    source: &Source,
    item_id: &str,
    path: Option<&str>,
) -> Result<(), DbError> {
    set_offline_track_in(pool, source.as_str(), item_id, path).await
}

/// Atomically remove offline_track registrations for `item_id` in `source` (and optionally
/// the legacy unscoped `''` bucket) in one SQL statement.
pub async fn delete_offline_track_entries(
    pool: &SqlitePool,
    source: &Source,
    item_id: &str,
    include_legacy: bool,
) -> Result<(), DbError> {
    if include_legacy {
        sqlx::query(
            "DELETE FROM offline_tracks WHERE item_id = ?2 AND (source = ?1 OR source = '')",
        )
        .bind(source.as_str())
        .bind(item_id)
        .execute(pool)
        .await?;
    } else {
        sqlx::query("DELETE FROM offline_tracks WHERE source = ?1 AND item_id = ?2")
            .bind(source.as_str())
            .bind(item_id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

async fn set_offline_track_in(
    pool: &SqlitePool,
    source: &str,
    item_id: &str,
    path: Option<&str>,
) -> Result<(), DbError> {
    match path {
        Some(path) => {
            sqlx::query(
                "INSERT INTO offline_tracks (source, item_id, path) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(source, item_id) DO UPDATE SET path = ?3",
            )
            .bind(source)
            .bind(item_id)
            .bind(path)
            .execute(pool)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM offline_tracks WHERE source = ?1 AND item_id = ?2")
                .bind(source)
                .bind(item_id)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}

pub async fn purge_offline_tracks(pool: &SqlitePool, source: &Source) -> Result<(), DbError> {
    sqlx::query("DELETE FROM offline_tracks WHERE source = ?1")
        .bind(source.as_str())
        .execute(pool)
        .await?;
    Ok(())
}

/// Persist `(mtime, size)` stamps for scanned local tracks so unchanged files can be skipped on rescan.
pub async fn set_local_file_stamps(
    pool: &SqlitePool,
    source: &Source,
    stamps: &[(String, i64, i64)],
) -> Result<(), DbError> {
    if stamps.is_empty() {
        return Ok(());
    }
    let src = source.as_str();
    let mut tx = pool.begin().await?;
    for (track_key, mtime, size) in stamps {
        sqlx::query(
            "UPDATE tracks SET file_mtime = ?3, file_size = ?4 \
              WHERE source = ?1 AND track_key = ?2",
        )
        .bind(src)
        .bind(track_key)
        .bind(mtime)
        .bind(size)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Pin (`Some` manifest) a station after every other pin, or unpin it (`None`).
#[tracing::instrument(skip_all, fields(id = %id))]
pub async fn set_pinned_station(
    pool: &SqlitePool,
    id: &str,
    manifest: Option<&str>,
) -> Result<(), DbError> {
    match manifest {
        Some(manifest) => {
            let mut conn = pool.acquire().await?;
            pin_station(&mut conn, id, manifest).await?;
        }
        None => {
            sqlx::query!("DELETE FROM pinned_stations WHERE id = ?1", id)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}

/// Pin a station after every other pin; a re-pin keeps its place and takes the new manifest.
pub(crate) async fn pin_station(
    conn: &mut sqlx::SqliteConnection,
    id: &str,
    manifest: &str,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO pinned_stations (id, position, manifest) \
         SELECT ?1, COALESCE(MAX(position) + 1, 0), ?2 FROM pinned_stations WHERE true \
         ON CONFLICT(id) DO UPDATE SET manifest = ?2",
        id,
        manifest
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

pub async fn meta_get(
    pool: &SqlitePool,
    cache_key: &str,
    kind: &str,
) -> Result<Option<String>, DbError> {
    Ok(sqlx::query_scalar!(
        "SELECT value FROM kv WHERE name = ?1 AND kind = ?2",
        cache_key,
        kind
    )
    .fetch_optional(pool)
    .await?)
}

/// Metadata-cache keys of `kind` written within the last `max_age_secs` — e.g.
/// the fresh artist-photo negative results the fetch loop must not re-search.
pub async fn meta_keys_since(
    pool: &SqlitePool,
    kind: &str,
    max_age_secs: i64,
) -> Result<Vec<String>, DbError> {
    Ok(sqlx::query_scalar!(
        "SELECT name FROM kv WHERE kind = ?1 AND updated_at >= (unixepoch() - ?2)",
        kind,
        max_age_secs
    )
    .fetch_all(pool)
    .await?)
}

#[tracing::instrument(skip_all, fields(cache_key = %cache_key, kind = %kind))]
pub async fn meta_put(
    pool: &SqlitePool,
    cache_key: &str,
    kind: &str,
    payload: &str,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT INTO kv (name, kind, value) VALUES (?1, ?2, ?3) \
         ON CONFLICT(kind, name) DO UPDATE SET value = ?3, updated_at = unixepoch()",
        cache_key,
        kind,
        payload
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Replace one source's stored queue: its rows, their credits and the shuffled order.
#[tracing::instrument(name = "queue.save", skip_all, fields(source = %source.as_str(), tracks = snap.queue.len()))]
pub async fn save_queue(
    pool: &SqlitePool,
    source: &Source,
    snap: &QueueSnapshot,
) -> Result<(), DbError> {
    let mut tx = pool.begin().await?;
    write_queue(&mut tx, source.as_str(), snap).await?;
    tx.commit().await?;
    Ok(())
}

/// One source's queue rows and where it stands, for a caller already inside a transaction.
pub(crate) async fn write_queue(
    conn: &mut sqlx::SqliteConnection,
    source: &str,
    snap: &QueueSnapshot,
) -> Result<(), DbError> {
    write_queue_rows(
        conn,
        source,
        &snap.queue,
        &snap.shuffle_order,
        &snap.stations,
    )
    .await?;
    write_queue_position(conn, source, snap).await
}

/// Store where a source's queue stands without rewriting its rows, for a save whose list did not change.
pub async fn save_queue_position(
    pool: &SqlitePool,
    source: &Source,
    snap: &QueueSnapshot,
) -> Result<(), DbError> {
    let mut conn = pool.acquire().await?;
    write_queue_position(&mut conn, source.as_str(), snap).await
}

async fn write_queue_position(
    conn: &mut sqlx::SqliteConnection,
    source: &str,
    snap: &QueueSnapshot,
) -> Result<(), DbError> {
    let version = snap.version as i64;
    let current = snap.current_queue_index as i64;
    let progress = snap.progress_secs as i64;
    let shuffle_on = snap.shuffle_enabled as i64;
    let radio_cursor = snap.radio_cursor.as_deref();
    sqlx::query!(
        "INSERT INTO queue_state (source, version, current_queue_index, progress_secs, shuffle_enabled, radio_cursor, origin) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
         ON CONFLICT(source) DO UPDATE SET version = ?2, current_queue_index = ?3, \
           progress_secs = ?4, shuffle_enabled = ?5, radio_cursor = ?6, origin = ?7",
        source,
        version,
        current,
        progress,
        shuffle_on,
        radio_cursor,
        snap.origin
    )
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Forget `source`'s stored queue; its credits and shuffle cascade from the rows.
pub async fn clear_queue(pool: &SqlitePool, source: &Source) -> Result<(), DbError> {
    let src = source.as_str();
    let mut tx = pool.begin().await?;
    sqlx::query!("DELETE FROM queue_tracks WHERE source = ?1", src)
        .execute(&mut *tx)
        .await?;
    sqlx::query!("DELETE FROM queue_state WHERE source = ?1", src)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// A source's queue rows in play order; a radio stream stores no duration, since it has no end.
async fn write_queue_rows(
    conn: &mut sqlx::SqliteConnection,
    source: &str,
    queue: &[Track],
    shuffle_order: &[usize],
    stations: &std::collections::BTreeMap<String, String>,
) -> Result<(), DbError> {
    sqlx::query!("DELETE FROM queue_tracks WHERE source = ?1", source)
        .execute(&mut *conn)
        .await?;
    for (position, t) in queue.iter().enumerate() {
        let position = position as i64;
        let track_key = t.id.key().into_owned();
        let station = stations.get(&track_key).map(String::as_str);
        let service = t.id.service().map(service_str);
        let duration = (t.duration != u64::MAX).then_some(t.duration as i64);
        let khz = t.khz as i64;
        let bitrate = t.bitrate as i64;
        let track_number = t.track_number.map(|n| n as i64);
        let disc_number = t.disc_number.map(|n| n as i64);
        let rg_track_gain = t.replay_gain.track_gain_db.map(f64::from);
        let rg_track_peak = t.replay_gain.track_peak.map(f64::from);
        let rg_album_gain = t.replay_gain.album_gain_db.map(f64::from);
        let rg_album_peak = t.replay_gain.album_peak.map(f64::from);
        let explicit = i64::from(t.explicit);
        let bit_depth = i64::from(t.bit_depth);
        let bpm = t.bpm.map(f64::from);
        sqlx::query(
            "INSERT INTO queue_tracks (source, position, track_key, service, source_album_id, title, \
               artist, album, duration, khz, bitrate, track_number, disc_number, cover_path, \
               mb_release_id, mb_recording_id, mb_track_id, playlist_item_id, \
               rg_track_gain, rg_track_peak, rg_album_gain, rg_album_peak, explicit, plays, station, \
               bit_depth, bpm) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, \
                     ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27)",
        )
        .bind(source)
        .bind(position)
        .bind(track_key)
        .bind(service)
        .bind(&t.album_id)
        .bind(&t.title)
        .bind(&t.artist)
        .bind(&t.album)
        .bind(duration)
        .bind(khz)
        .bind(bitrate)
        .bind(track_number)
        .bind(disc_number)
        .bind(&t.cover)
        .bind(&t.musicbrainz_release_id)
        .bind(&t.musicbrainz_recording_id)
        .bind(&t.musicbrainz_track_id)
        .bind(&t.playlist_item_id)
        .bind(rg_track_gain)
        .bind(rg_track_peak)
        .bind(rg_album_gain)
        .bind(rg_album_peak)
        .bind(explicit)
        .bind(&t.plays)
        .bind(station)
        .bind(bit_depth)
        .bind(bpm)
        .execute(&mut *conn)
        .await?;

        let credits: std::borrow::Cow<[reader::ArtistCredit]> = match t.credits.is_empty() {
            false => t.credits.as_slice().into(),
            true => t
                .artists
                .iter()
                .map(reader::ArtistCredit::unlinked)
                .collect(),
        };
        for (at, credit) in credits.iter().enumerate() {
            let at = at as i64;
            let listed_by = credit.source.as_ref().map(|listed| listed.as_str());
            sqlx::query!(
                "INSERT INTO queue_credits (queue_source, queue_position, position, name, \
                   source_artist_id, source, artist_key) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                source,
                position,
                at,
                credit.name,
                credit.id,
                listed_by,
                credit.key
            )
            .execute(&mut *conn)
            .await?;
        }
    }
    for (step, position) in shuffle_order.iter().enumerate() {
        if *position >= queue.len() {
            continue;
        }
        let step = step as i64;
        let position = *position as i64;
        sqlx::query!(
            "INSERT INTO queue_shuffle (source, step, position) VALUES (?1, ?2, ?3)",
            source,
            step,
            position
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Store what a lyrics lookup concluded: the words, or (`None`) a miss stamped now so it can expire.
#[tracing::instrument(skip_all, fields(cache_key = %cache_key))]
pub async fn cache_lyrics(
    pool: &SqlitePool,
    cache_key: &str,
    lyrics: Option<&utils::lyrics::Lyrics>,
) -> Result<(), DbError> {
    use utils::lyrics::Lyrics;

    let (kind, plain_text) = match lyrics {
        Some(Lyrics::Synced(_)) => ("synced", None),
        Some(Lyrics::Plain(text)) => ("plain", Some(text.as_str())),
        None => ("none", None),
    };
    let mut tx = pool.begin().await?;
    sqlx::query!("DELETE FROM lyrics WHERE cache_key = ?1", cache_key)
        .execute(&mut *tx)
        .await?;
    sqlx::query!(
        "INSERT INTO lyrics (cache_key, kind, plain_text, fetched_at) VALUES (?1, ?2, ?3, unixepoch())",
        cache_key,
        kind,
        plain_text
    )
    .execute(&mut *tx)
    .await?;
    if let Some(Lyrics::Synced(lines)) = lyrics {
        for (position, line) in lines.iter().enumerate() {
            let position = position as i64;
            let parent = line.parent_line_index.map(|index| index as i64);
            sqlx::query!(
                "INSERT INTO lyric_lines (cache_key, position, start_time, end_time, text, parent_line, \
                   background, opposite_turn) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                cache_key,
                position,
                line.start_time,
                line.end_time,
                line.text,
                parent,
                line.background,
                line.opposite_turn
            )
            .execute(&mut *tx)
            .await?;
            for (at, chunk) in line.chunks.iter().enumerate() {
                let at = at as i64;
                sqlx::query!(
                    "INSERT INTO lyric_chunks (cache_key, line, position, start_time, text) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    cache_key,
                    position,
                    at,
                    chunk.start_time,
                    chunk.text
                )
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    tx.commit().await?;
    Ok(())
}
