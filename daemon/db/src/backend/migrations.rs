//! Database migrations, both senses:
//! 1. the sqlx **schema migrator** ([`run_migrations`]) that applies
//!    `migrations/*.sql`, with a line-ending-tolerant checksum reconciler and a
//!    pre-migration [`snapshot_if_pending`] backup; and
//! 2. the one-shot **legacy `*.json` → SQLite importer** ([`run_json_import`],
//!    issue #347).
//!
//! ## JSON importer
//!
//! Runs once per install, recorded by a marker beside the legacy files, so it's safe to call
//! on every launch. The whole import is a single transaction — a crash before
//! commit leaves the DB empty and the JSONs untouched, so it re-runs cleanly.
//! A file that fails to parse is skipped (and left in place for repair); the
//! rest import normally. The names actually consumed are recorded in
//! `kv`, and [`finalize_migration`] renames exactly those files to
//! `*.json.bak` (kept for downgrade; never deleted).
//!
//! Legacy `Track.path` was the overloaded `"service:id[:cover]"` string; we
//! parse it here (the one place, via [`TrackId::from_legacy_path`]) into the
//! typed id, lifting the smuggled cover out of the 3rd segment.

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;
use sqlx::SqlitePool;

use super::rows::service_str;
use super::with_ext;
use crate::{DbError, ImportReport};
use reader::models::{Track, TrackId};

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Run migrations, tolerating a checksum mismatch that's purely a line-ending
/// difference of the same migration SQL: sqlx checksums raw bytes, so a CRLF
/// (Windows) and an LF (Linux/macOS) checkout of an identical migration hash
/// differently. On a `VersionMismatch` we reconcile and retry; a checksum that
/// matches neither line ending is a genuine edit and still fails.
pub(super) async fn run_migrations(
    pool: &SqlitePool,
    settings_path: Option<&Path>,
) -> Result<(), DbError> {
    let pending = Pending::read(pool).await?;
    apply(pool, settings_path, &pending).await
}

/// [`run_migrations`] with what is pending already read, so a boot with nothing to apply runs no fill at all.
pub(super) async fn apply(
    pool: &SqlitePool,
    settings_path: Option<&Path>,
    pending: &Pending,
) -> Result<(), DbError> {
    for fill in Fill::due(pending) {
        let (made_room, _) = fill.between();
        let mut through = sqlx::migrate::Migrator {
            migrations: std::borrow::Cow::Owned(
                MIGRATOR
                    .iter()
                    .filter(|m| m.version <= made_room)
                    .cloned()
                    .collect(),
            ),
            ..sqlx::migrate::Migrator::DEFAULT
        };
        through.set_ignore_missing(true);
        migrate(pool, &through).await?;
        fill.run(pool, settings_path).await?;
    }
    migrate(pool, &MIGRATOR).await
}

/// The migrations a database has yet to apply, as sqlx's own table records them.
#[derive(Debug, Default)]
pub(super) struct Pending {
    /// The newest migration already applied, if any.
    applied: Option<i64>,
    versions: std::collections::BTreeSet<i64>,
}

impl Pending {
    pub(super) async fn read(pool: &SqlitePool) -> Result<Self, DbError> {
        use sqlx::migrate::Migrate as _;
        let tracked: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations')",
        )
        .fetch_one(pool)
        .await?;
        let applied = match tracked {
            true => pool.acquire().await?.list_applied_migrations().await?,
            false => Vec::new(),
        };
        let done: std::collections::BTreeSet<i64> = applied.iter().map(|m| m.version).collect();
        Ok(Self {
            applied: done.last().copied(),
            // By membership, not by the newest applied: ours numbered below master's newest can still be due.
            versions: MIGRATOR
                .iter()
                .map(|m| m.version)
                .filter(|version| !done.contains(version))
                .collect(),
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.versions.is_empty()
    }
}

/// Data SQL can't move, filled in Rust after the migration that makes room for it and before the one dropping its old home.
#[derive(Clone, Copy)]
enum Fill {
    Artists,
    Queue,
    State,
    DerivedAlbums,
    DiscFolders,
}

impl Fill {
    const ALL: [Fill; 5] = [
        Fill::Artists,
        Fill::Queue,
        Fill::State,
        Fill::DerivedAlbums,
        Fill::DiscFolders,
    ];

    /// The fills a database still needs: those whose closing migration has not been applied.
    fn due(pending: &Pending) -> impl Iterator<Item = Fill> + '_ {
        Fill::ALL
            .into_iter()
            .filter(|fill| pending.versions.contains(&fill.between().1))
    }

    /// The migration the fill follows, and the one it must precede.
    fn between(self) -> (i64, i64) {
        match self {
            Fill::Artists => (ARTISTS_CREATED, 20260922000001),
            Fill::Queue => (QUEUE_ROWS_CREATED, 20260930000001),
            Fill::State => (STATE_TABLES_CREATED, 20260930000006),
            Fill::DerivedAlbums => (LYRICS_CACHE_DROPPED, 20260930000008),
            Fill::DiscFolders => (DISC_FOLDER_FILL_BEFORE, DISC_FOLDER_FILL_AFTER),
        }
    }

    async fn run(self, pool: &SqlitePool, settings_path: Option<&Path>) -> Result<(), DbError> {
        match self {
            Fill::Artists => fill_artists(pool).await,
            Fill::Queue => fill_queue(pool).await,
            Fill::State => fill_state(pool, settings_path).await,
            Fill::DerivedAlbums => fill_derived_albums(pool).await,
            Fill::DiscFolders => fill_disc_folders(pool).await,
        }
    }
}

/// Points each derived album at the artist its tracks credit now, as the writes keep it; before, it kept
/// whatever row its first track was credited to when the album was made.
async fn fill_derived_albums(pool: &SqlitePool) -> Result<(), DbError> {
    let mut tx = pool.begin().await?;
    // Each derived album against the first of its tracks, which is the one that made it.
    let derived: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT al.rowid_pk, t.rowid_pk FROM albums al \
           JOIN tracks t ON t.rowid_pk = (SELECT MIN(rowid_pk) FROM tracks \
                WHERE source = al.source AND source_album_id = al.source_album_id) \
          WHERE al.derived = 1",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (album, track) in derived {
        if let Some(artist) = super::writes::first_credit(&mut tx, track).await? {
            sqlx::query("UPDATE albums SET artist_pk = ?1 WHERE rowid_pk = ?2")
                .bind(artist)
                .bind(album)
                .execute(&mut *tx)
                .await?;
        }
    }

    tx.commit().await?;
    Ok(())
}

/// Numbers the disc of each local file with no disc tag from its disc folder ("CD1", "Disc 2"), as a scan now does; a file a scan already keeps is never read again.
async fn fill_disc_folders(pool: &SqlitePool) -> Result<(), DbError> {
    let mut tx = pool.begin().await?;
    let untagged: Vec<(i64, String)> = sqlx::query_as(
        "SELECT rowid_pk, path FROM tracks WHERE disc_number IS NULL AND path IS NOT NULL",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (pk, path) in untagged {
        let Some(disc) = reader::utils::folder_disc(Path::new(&path)) else {
            continue;
        };
        sqlx::query(
            "UPDATE tracks SET disc_number = ?1 WHERE rowid_pk = ?2 AND disc_number IS NULL",
        )
        .bind(i64::from(disc))
        .bind(pk)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

const ARTISTS_CREATED: i64 = 20260922000000;
const QUEUE_ROWS_CREATED: i64 = 20260930000000;
const STATE_TABLES_CREATED: i64 = 20260930000005;
const LYRICS_CACHE_DROPPED: i64 = 20260930000007;
const DISC_FOLDER_FILL_BEFORE: i64 = 20261019000008;
const DISC_FOLDER_FILL_AFTER: i64 = 20261019000009;

async fn migrate(pool: &SqlitePool, migrator: &sqlx::migrate::Migrator) -> Result<(), DbError> {
    let adapted;
    let migrator = if applied(pool, 20260924000001).await? {
        // A database from master can already have split server credentials before
        // seeing this branch's older WebView migration. Apply its equivalent on
        // the current schema, retaining the original checksum for older installs.
        let mut migrations = migrator.migrations.to_vec();
        for migration in &mut migrations {
            if migration.version == 20260919010000 {
                migration.sql =
                    include_str!("../../migrations/20261003000000_restore_webview_credentials.sql")
                        .into();
            }
        }
        adapted = sqlx::migrate::Migrator {
            migrations: migrations.into(),
            ignore_missing: migrator.ignore_missing,
            ..sqlx::migrate::Migrator::DEFAULT
        };
        &adapted
    } else {
        migrator
    };
    match migrator.run(pool).await {
        Ok(()) => Ok(()),
        Err(sqlx::migrate::MigrateError::VersionMismatch(_)) => {
            reconcile_eol_checksums(pool).await?;
            migrator.run(pool).await.map_err(Into::into)
        }
        Err(e) => Err(e.into()),
    }
}

async fn applied(pool: &SqlitePool, version: i64) -> Result<bool, DbError> {
    let tracked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations')",
    )
    .fetch_one(pool)
    .await?;
    if !tracked {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE version = ?1 AND success = 1)",
    )
    .bind(version)
    .fetch_one(pool)
    .await?)
}

/// Files every stored credit and album artist under an artist row, in Rust because SQLite's `LOWER` folds ASCII only.
async fn fill_artists(pool: &SqlitePool) -> Result<(), DbError> {
    let mut tx = pool.begin().await?;
    for sql in [
        "DELETE FROM track_credits",
        "UPDATE albums SET artist_pk = NULL",
        "DELETE FROM artists",
    ] {
        sqlx::query(sql).execute(&mut *tx).await?;
    }
    let tracks: Vec<(i64, String, String, String)> =
        sqlx::query_as("SELECT rowid_pk, source, artist, artists_json FROM tracks")
            .fetch_all(&mut *tx)
            .await?;
    for (pk, source, artist, artists_json) in tracks {
        let listed: Vec<String> = serde_json::from_str(&artists_json).unwrap_or_default();
        let names = match listed.is_empty() {
            true => vec![artist],
            false => listed,
        };
        let names = names
            .iter()
            .map(|name| name.trim())
            .filter(|name| !name.is_empty());
        for (position, name) in names.enumerate() {
            let artist_pk = file_unlinked(&mut tx, &source, name).await?;
            sqlx::query(
                "INSERT INTO track_credits (track_pk, position, artist_pk, name) VALUES (?1, ?2, ?3, ?4)",
            )
            .bind(pk)
            .bind(position as i64)
            .bind(artist_pk)
            .bind(name)
            .execute(&mut *tx)
            .await?;
        }
    }
    let albums: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT rowid_pk, source, artist FROM albums")
            .fetch_all(&mut *tx)
            .await?;
    for (pk, source, artist) in albums {
        let artist = artist.trim();
        if artist.is_empty() {
            continue;
        }
        let artist_pk = file_unlinked(&mut tx, &source, artist).await?;
        sqlx::query("UPDATE albums SET artist_pk = ?1 WHERE rowid_pk = ?2")
            .bind(artist_pk)
            .bind(pk)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Kept apart from the live writer so a later change to `artists` can't rewrite what this step did.
async fn file_unlinked(
    conn: &mut sqlx::SqliteConnection,
    source: &str,
    name: &str,
) -> Result<i64, DbError> {
    Ok(sqlx::query_scalar(
        "INSERT INTO artists (source, name, name_key) VALUES (?1, ?2, ?3) \
         ON CONFLICT(source, name_key) WHERE source_artist_id IS NULL DO UPDATE SET name = artists.name \
         RETURNING id",
    )
    .bind(source)
    .bind(name)
    .bind(utils::artist::normalize_artist_key(name))
    .fetch_one(conn)
    .await?)
}

/// Moves the stored queue out of its JSON columns into rows, read through the same serde that wrote it.
async fn fill_queue(pool: &SqlitePool) -> Result<(), DbError> {
    let stored: Option<(String, String)> =
        sqlx::query_as("SELECT queue_json, shuffle_order_json FROM queue_state WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    let Some((queue_json, shuffle_json)) = stored else {
        return Ok(());
    };
    let queue: Vec<Track> = serde_json::from_str(&queue_json).unwrap_or_default();
    let shuffle: Vec<usize> = serde_json::from_str(&shuffle_json).unwrap_or_default();
    let mut tx = pool.begin().await?;
    for sql in [
        "DELETE FROM queue_shuffle",
        "DELETE FROM queue_credits",
        "DELETE FROM queue_tracks",
    ] {
        sqlx::query(sql).execute(&mut *tx).await?;
    }
    for (position, t) in queue.iter().enumerate() {
        let position = position as i64;
        sqlx::query(
            "INSERT INTO queue_tracks (position, track_key, service, source_album_id, title, artist, \
               album, duration, khz, bitrate, track_number, disc_number, cover_path, mb_release_id, \
               mb_recording_id, mb_track_id, playlist_item_id) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        )
        .bind(position)
        .bind(t.id.key().into_owned())
        .bind(t.id.service().map(service_str))
        .bind(&t.album_id)
        .bind(&t.title)
        .bind(&t.artist)
        .bind(&t.album)
        .bind((t.duration != u64::MAX).then_some(t.duration as i64))
        .bind(t.khz as i64)
        .bind(t.bitrate as i64)
        .bind(t.track_number.map(|n| n as i64))
        .bind(t.disc_number.map(|n| n as i64))
        .bind(&t.cover)
        .bind(&t.musicbrainz_release_id)
        .bind(&t.musicbrainz_recording_id)
        .bind(&t.musicbrainz_track_id)
        .bind(&t.playlist_item_id)
        .execute(&mut *tx)
        .await?;
        // A row stored before credits existed keeps its names as unlinked credits.
        let credits: std::borrow::Cow<[reader::ArtistCredit]> = match t.credits.is_empty() {
            false => t.credits.as_slice().into(),
            true => t
                .artists
                .iter()
                .map(reader::ArtistCredit::unlinked)
                .collect(),
        };
        for (at, credit) in credits.iter().enumerate() {
            sqlx::query(
                "INSERT INTO queue_credits (queue_position, position, name, source_artist_id, source) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .bind(position)
            .bind(at as i64)
            .bind(&credit.name)
            .bind(&credit.id)
            .bind(credit.source.as_ref().map(|source| source.as_str()))
            .execute(&mut *tx)
            .await?;
        }
    }
    let queued = queue.len();
    for (step, position) in shuffle.into_iter().enumerate() {
        if position >= queued {
            continue;
        }
        sqlx::query("INSERT INTO queue_shuffle (step, position) VALUES (?1, ?2)")
            .bind(step as i64)
            .bind(position as i64)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Moves the blob's state, credentials and lists into their tables, and its settings into the settings file.
async fn fill_state(pool: &SqlitePool, settings_path: Option<&Path>) -> Result<(), DbError> {
    let stored: Option<String> = sqlx::query_scalar("SELECT json FROM app_config WHERE id = 1")
        .fetch_optional(pool)
        .await?;
    let Some(stored) = stored else {
        return Ok(());
    };
    let blob: serde_json::Value = serde_json::from_str(&stored)?;
    let data = LegacyData::deserialize(&blob)?;
    // The UI state goes to the old tables, which a later migration carries into each frontend's prefs.
    let ui = config::UiPrefs::deserialize(&blob)?;
    let layers = settings_path
        .map(config::store::FileLayers::read)
        .unwrap_or_default();
    // The file's settings win over the blob's mirror of them, as every load already applied them.
    let base = config::store::table_from_json(&blob)
        .ok_or_else(|| DbError::Serde("the app_config blob is not an object".to_owned()))?;
    let settings = layers
        .merge_and_parse(base)
        .map_err(|error| DbError::Serde(error.to_string()))?;
    let name = |value: serde_json::Value| match value {
        serde_json::Value::String(name) => Ok(name),
        other => Err(DbError::Serde(format!("{other} is not a unit variant"))),
    };

    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT OR REPLACE INTO app_state (id, device_id, active_source, source_explicitly_set, volume, \
           discord_presence_paused, fullscreen_tabs_collapsed, sort_order, album_view_mode, \
           artist_album_view_mode, artists_view_mode, artist_view_order, listen_now_style, hero_height) \
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
    )
    .bind(&data.device_id)
    .bind(data.active_source.as_str())
    .bind(ui.source_explicitly_set)
    .bind(f64::from(data.volume))
    .bind(data.discord_presence_paused)
    .bind(ui.fullscreen_tabs_collapsed)
    .bind(name(serde_json::to_value(&ui.sort_order)?)?)
    .bind(name(serde_json::to_value(ui.album_view_mode)?)?)
    .bind(name(serde_json::to_value(ui.artist_album_view_mode)?)?)
    .bind(name(serde_json::to_value(ui.artists_view_mode)?)?)
    .bind(name(serde_json::to_value(&ui.artist_view_order)?)?)
    .bind(name(serde_json::to_value(ui.listen_now_style)?)?)
    .bind(i64::from(ui.hero_height))
    .execute(&mut *tx)
    .await?;

    let sorts = [
        ("albums", serde_json::to_value(&ui.album_sort)?),
        ("library", serde_json::to_value(&ui.library_sort)?),
        (
            "artist_albums",
            serde_json::to_value(&ui.artist_album_sort)?,
        ),
        ("artists", serde_json::to_value(&ui.artist_sort)?),
    ];
    for (view, criteria) in sorts {
        let criteria = criteria.as_array().cloned().unwrap_or_default();
        for (position, criterion) in criteria.into_iter().enumerate() {
            sqlx::query(
                "INSERT OR REPLACE INTO view_sorts (view, position, field, direction) VALUES (?1, ?2, ?3, ?4)",
            )
            .bind(view)
            .bind(position as i64)
            .bind(name(criterion["field"].clone())?)
            .bind(name(criterion["direction"].clone())?)
            .execute(&mut *tx)
            .await?;
        }
    }
    for (position, item) in ui.sidebar_order.iter().enumerate() {
        sqlx::query("INSERT OR REPLACE INTO sidebar_items (position, item) VALUES (?1, ?2)")
            .bind(position as i64)
            .bind(item)
            .execute(&mut *tx)
            .await?;
    }
    for (position, section) in ui.home_sections.iter().enumerate() {
        sqlx::query(
            "INSERT OR REPLACE INTO home_sections (position, key, enabled) VALUES (?1, ?2, ?3)",
        )
        .bind(position as i64)
        .bind(&section.key)
        .bind(section.enabled)
        .execute(&mut *tx)
        .await?;
    }
    for (key, value) in data.credentials() {
        super::cfg_store::write_integration_credential(&mut tx, key, value).await?;
    }
    for (position, entry) in data.downloader_history.iter().enumerate() {
        sqlx::query(
            "INSERT OR REPLACE INTO ytdlp_history (position, url, title, format, status, error) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )
        .bind(position as i64)
        .bind(&entry.url)
        .bind(&entry.title)
        .bind(&entry.format)
        .bind(&entry.status)
        .bind(&entry.error)
        .execute(&mut *tx)
        .await?;
    }
    for (server, paths) in &data.server_folders {
        for (position, path) in paths.iter().enumerate() {
            sqlx::query(
                "INSERT OR REPLACE INTO server_folders (server_id, position, path) \
                 SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM servers WHERE id = ?1)",
            )
            .bind(server)
            .bind(position as i64)
            .bind(path)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;

    if let Some(path) = settings_path {
        // Only what the file lacks, so a replay leaves a file edited since the first run as it is.
        let absent = layers.absent_keys();
        layers
            .save(&settings, &absent)
            .map_err(|error| DbError::Io(format!("{}: {error}", path.display())))?;
    }
    Ok(())
}

/// Re-stamp `_sqlx_migrations` rows whose checksum differs from this binary's
/// only by line endings. `VersionMismatch` reports just the first offender, so
/// reconcile every applied migration in one pass before retrying.
async fn reconcile_eol_checksums(pool: &SqlitePool) -> Result<(), DbError> {
    use sha2::{Digest, Sha384};

    let stored: HashMap<i64, Vec<u8>> =
        sqlx::query_as::<_, (i64, Vec<u8>)>("SELECT version, checksum FROM _sqlx_migrations")
            .fetch_all(pool)
            .await?
            .into_iter()
            .collect();

    for m in MIGRATOR.iter() {
        let Some(stored_ck) = stored.get(&m.version) else {
            continue;
        };
        if stored_ck.as_slice() == m.checksum.as_ref() {
            continue;
        }
        // If either line-ending variant matches the stored checksum, the SQL
        // (hence schema) is identical — only EOL differs.
        let lf = m.sql.replace("\r\n", "\n");
        let crlf = lf.replace('\n', "\r\n");
        let matches_eol_variant = [lf.as_bytes(), crlf.as_bytes()]
            .into_iter()
            .any(|bytes| Sha384::digest(bytes).as_slice() == stored_ck.as_slice());
        if matches_eol_variant {
            sqlx::query("UPDATE _sqlx_migrations SET checksum = ?1 WHERE version = ?2")
                .bind(m.checksum.as_ref())
                .bind(m.version)
                .execute(pool)
                .await?;
            tracing::warn!(
                version = m.version,
                "reconciled migration checksum (line-ending-only difference)"
            );
        }
    }
    Ok(())
}

/// How many pre-migration `.pre-<version>.bak` snapshots to keep beside the DB.
const MAX_PRE_MIGRATION_SNAPSHOTS: usize = 2;

/// Before applying new migrations to an existing DB, checkpoint the WAL and copy it
/// to `<db>.pre-<applied_version>.bak` so a downgrade can restore it, pruning older
/// snapshots beyond [`MAX_PRE_MIGRATION_SNAPSHOTS`]. Best-effort; nothing pending, nothing copied.
pub(super) async fn snapshot_if_pending(pool: &SqlitePool, path: &Path, pending: &Pending) {
    // A database that never applied a migration has no older schema to go back to.
    let Some(stamp) = pending.applied.filter(|_| !pending.is_empty()) else {
        return;
    };
    // Keep the first snapshot at this version as the authoritative rollback
    // point. A retry of the same pending migration (or the EOL reconciler having
    // since re-stamped `_sqlx_migrations`) must not overwrite it with an
    // already-modified DB — `backup_name` is deterministic, so guard on it.
    if backup_name(path, stamp, "").exists() {
        return;
    }
    let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
        .execute(pool)
        .await;
    let mut complete = true;
    if path.exists() {
        let dst = backup_name(path, stamp, "");
        if let Err(e) = std::fs::copy(path, &dst) {
            complete = false;
            let _ = std::fs::remove_file(&dst);
            tracing::warn!(error = %e, src = %path.display(), "db: pre-migration snapshot failed");
        }
    }
    // Copy -wal only if non-empty (checkpoint could have been blocked by another reader); never copy transient -shm.
    let wal = with_ext(path, "-wal");
    if complete && std::fs::metadata(&wal).is_ok_and(|meta| meta.len() > 0) {
        let dst = backup_name(path, stamp, "-wal");
        if let Err(e) = std::fs::copy(&wal, &dst) {
            complete = false;
            let _ = std::fs::remove_file(&dst);
            let _ = std::fs::remove_file(backup_name(path, stamp, ""));
            tracing::warn!(error = %e, src = %wal.display(), "db: pre-migration WAL snapshot failed");
        }
    }
    if complete {
        prune_old_snapshots(path, MAX_PRE_MIGRATION_SNAPSHOTS);
        tracing::info!(
            applied = stamp,
            "db: snapshotted before applying pending migrations"
        );
    }
}

fn prune_old_snapshots(path: &Path, keep: usize) {
    let (Some(dir), Some(base)) = (
        path.parent(),
        path.file_name().and_then(|name| name.to_str()),
    ) else {
        return;
    };
    let prefix = format!("{base}.pre-");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut stamps: Vec<i64> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(rest) = name.strip_prefix(&prefix) else {
            continue;
        };
        let Some(stamp_str) = rest.strip_suffix(".bak") else {
            continue;
        };
        if let Ok(stamp) = stamp_str.parse::<i64>() {
            stamps.push(stamp);
        }
    }
    stamps.sort_unstable();
    stamps.dedup();
    if stamps.len() <= keep {
        return;
    }
    let drop_count = stamps.len() - keep;
    for old_stamp in &stamps[..drop_count] {
        for suffix in ["", "-wal", "-shm"] {
            let candidate = backup_name(path, *old_stamp, suffix);
            if candidate.exists() {
                let _ = std::fs::remove_file(candidate);
            }
        }
    }
}

fn backup_name(path: &Path, stamp: i64, suffix: &str) -> std::path::PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(format!(".pre-{stamp}.bak{suffix}"));
    std::path::PathBuf::from(s)
}

const LEGACY_FILES: [&str; 5] = [
    "config.json",
    "library.json",
    "playlists.json",
    "favorites.json",
    "queue_state.json",
];

/// The on-disk source for one legacy store; a `.bak` copy is one an import already consumed, so it is never read.
fn legacy_source(config_dir: &Path, name: &str) -> Option<std::path::PathBuf> {
    let plain = config_dir.join(name);
    plain.exists().then_some(plain)
}

/// Beside the legacy files rather than in the database, because the database is what a reset or a corruption recreates.
fn import_marker(config_dir: &Path) -> std::path::PathBuf {
    config_dir.join(".legacy-json-imported")
}

fn mark_imported(config_dir: &Path) {
    let marker = import_marker(config_dir);
    if let Err(error) = std::fs::write(&marker, "") {
        tracing::warn!(%error, path = %marker.display(), "the legacy import marker could not be written");
    }
}

#[tracing::instrument(skip_all)]
pub async fn run_json_import(
    pool: &SqlitePool,
    config_dir: &Path,
    settings_path: &Path,
) -> Result<ImportReport, DbError> {
    if import_marker(config_dir).exists() {
        return Ok(ImportReport::default());
    }
    if !LEGACY_FILES
        .iter()
        .any(|f| legacy_source(config_dir, f).is_some())
    {
        return Ok(ImportReport::default());
    }
    // An install that is using its database is past its import, even one from before the marker.
    if db_has_data(pool).await? {
        mark_imported(config_dir);
        return Ok(ImportReport::default());
    }

    // Per-file tolerance: a corrupt file (truncated by a power loss, say)
    // imports as its default and is NOT recorded as consumed, so finalize
    // leaves it on disk for repair while everything else migrates.
    let mut consumed: Vec<&str> = Vec::new();
    let read_src = |name: &str| legacy_source(config_dir, name);
    let cfg_val: serde_json::Value = match read_src("config.json") {
        Some(p) => match read_json_tolerant(&p) {
            Some(v) => {
                consumed.push("config.json");
                v
            }
            None => serde_json::Value::Null,
        },
        None => serde_json::Value::Null,
    };
    let lib: LegacyLibrary = match read_src("library.json") {
        Some(p) => match read_json_tolerant(&p) {
            Some(v) => {
                consumed.push("library.json");
                v
            }
            None => LegacyLibrary::default(),
        },
        None => LegacyLibrary::default(),
    };
    let plists: LegacyPlaylists = match read_src("playlists.json") {
        Some(p) => match read_json_tolerant(&p) {
            Some(v) => {
                consumed.push("playlists.json");
                v
            }
            None => LegacyPlaylists::default(),
        },
        None => LegacyPlaylists::default(),
    };
    let favs: LegacyFavorites = match read_src("favorites.json") {
        Some(p) => match read_json_tolerant(&p) {
            Some(v) => {
                consumed.push("favorites.json");
                v
            }
            None => LegacyFavorites::default(),
        },
        None => LegacyFavorites::default(),
    };
    let queue: LegacyQueue = match read_src("queue_state.json") {
        Some(p) => match read_json_tolerant(&p) {
            Some(v) => {
                consumed.push("queue_state.json");
                v
            }
            None => LegacyQueue::default(),
        },
        None => LegacyQueue::default(),
    };

    let now = utils::unix_now();
    let mut tx = pool.begin().await?;

    let active_server_id = import_servers(&mut tx, &cfg_val, now).await?;
    let server_src = active_server_id.clone();

    let (imported_settings, imported_source) =
        import_config(&mut tx, &cfg_val, &active_server_id).await?;
    import_listen_counts(&mut tx, &cfg_val, active_server_id.as_deref()).await?;
    import_recently_played(&mut tx, &cfg_val, &active_server_id).await?;

    // The YT sync times become each YT server's stamps, or its first open would re-stream the whole liked library.
    let yt_stamps = [
        ("synced:favorites", lib.last_yt_sync_at),
        ("synced:playlists", lib.last_yt_playlists_sync_at),
    ];
    for (stamp, at) in yt_stamps {
        let Some(at) = at.map(|at| at.to_string()) else {
            continue;
        };
        sqlx::query!(
            "INSERT INTO kv (name, kind, value) SELECT ?1, id, ?2 FROM servers WHERE service = 'YtMusic' \
             ON CONFLICT(kind, name) DO UPDATE SET value = ?2",
            stamp,
            at
        )
        .execute(&mut *tx)
        .await?;
    }

    // Server-scoped rows need a real server id: every reader keys on 'local'
    // or a servers.id, and a server added later gets a fresh id — rows filed
    // under a made-up source would be unreachable forever. Signed out at
    // migration time ⇒ skip them; the server re-syncs everything after
    // sign-in, and the originals stay in *.json.bak regardless.
    if server_src.is_none()
        && (!lib.jellyfin_tracks.is_empty()
            || !plists.jellyfin_playlists.is_empty()
            || !favs.jellyfin_favorites.is_empty())
    {
        tracing::warn!(
            "db: legacy server data present but no signed-in server — skipping it (re-syncs after sign-in)"
        );
    }

    for a in &lib.albums {
        insert_album(&mut tx, "local", a).await?;
    }
    if let Some(sid) = &server_src {
        for a in &lib.jellyfin_albums {
            insert_album(&mut tx, sid, a).await?;
        }
    }

    for lt in &lib.tracks {
        if let Some(t) = legacy_to_track(lt) {
            insert_track(&mut tx, "local", &t).await?;
        }
    }
    if let Some(sid) = &server_src {
        for lt in &lib.jellyfin_tracks {
            if let Some(t) = legacy_to_track(lt) {
                insert_track(&mut tx, sid, &t).await?;
            }
        }
    }

    let server_sources: Vec<&str> = server_src.as_deref().into_iter().collect();
    let both_sources: Vec<&str> = ["local"]
        .into_iter()
        .chain(server_sources.clone())
        .collect();
    import_artist_images(
        &mut tx,
        &server_sources,
        "server",
        &lib.server_artist_images,
    )
    .await?;
    import_artist_images(&mut tx, &["local"], "local", &lib.local_artist_images).await?;
    import_artist_images(&mut tx, &both_sources, "custom", &lib.custom_artist_images).await?;

    for (i, p) in plists.playlists.iter().enumerate() {
        let pk = insert_playlist(
            &mut tx,
            "local",
            &p.id,
            &p.name,
            &p.cover_path,
            None,
            i as i64,
        )
        .await?;
        insert_playlist_tracks(&mut tx, pk, &p.tracks).await?;
    }
    if let Some(sid) = &server_src {
        for (i, p) in plists.jellyfin_playlists.iter().enumerate() {
            let pk = insert_playlist(
                &mut tx,
                sid,
                &p.id,
                &p.name,
                &p.cover_path,
                p.image_tag.as_deref(),
                i as i64,
            )
            .await?;
            insert_playlist_tracks(&mut tx, pk, &p.tracks).await?;
        }
    }
    for f in &plists.folders {
        sqlx::query!(
            "INSERT OR IGNORE INTO folders (id, source, name) VALUES (?1, 'local', ?2)",
            f.id,
            f.name
        )
        .execute(&mut *tx)
        .await?;
        for (pos, pl) in f.playlist_ids.iter().enumerate() {
            let pos = pos as i64;
            sqlx::query!(
                "INSERT OR IGNORE INTO folder_playlists (folder_id, playlist_ref, position) \
                 VALUES (?1, ?2, ?3)",
                f.id,
                pl,
                pos
            )
            .execute(&mut *tx)
            .await?;
        }
    }

    for r in &favs.local_favorites {
        insert_favorite(&mut tx, "local", r, now).await?;
    }
    if let Some(sid) = server_src.as_deref() {
        for r in &favs.jellyfin_favorites {
            insert_favorite(&mut tx, sid, r, now).await?;
        }
        // The imported set IS the pull baseline — stamp it so the first
        // reconcile after migration doesn't immediately re-fetch the whole
        // remote favorites list (a full browse stream on YT).
        if !favs.jellyfin_favorites.is_empty() {
            let now_s = now.to_string();
            sqlx::query!(
                "INSERT INTO kv (name, kind, value) VALUES ('fav_pull', ?1, ?2) \
                 ON CONFLICT(kind, name) DO UPDATE SET value = ?2",
                sid,
                now_s
            )
            .execute(&mut *tx)
            .await?;
        }
    }

    let snapshot = crate::QueueSnapshot {
        version: queue.version.min(u8::MAX as u32) as u8,
        queue: queue.queue.iter().filter_map(legacy_to_track).collect(),
        current_queue_index: queue.current_queue_index.max(0) as usize,
        progress_secs: queue.progress_secs.max(0) as u64,
        shuffle_order: queue.shuffle_order.iter().map(|&at| at as usize).collect(),
        shuffle_enabled: queue.shuffle_enabled,
        radio_cursor: None,
        origin: None,
        stations: Default::default(),
    };
    super::writes::write_queue(&mut tx, imported_source.as_str(), &snapshot).await?;

    // Record what this import actually consumed, so finalize never moves aside a skipped corrupt file.
    for file in &consumed {
        sqlx::query!(
            "INSERT INTO kv (name, kind, value) VALUES (?1, 'legacy_import', '') \
             ON CONFLICT(kind, name) DO NOTHING",
            file
        )
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    mark_imported(config_dir);
    super::cfg_store::write_settings(&imported_settings, settings_path)?;

    let report = ImportReport {
        ran: true,
        tracks: count(pool, "SELECT COUNT(*) FROM tracks").await,
        albums: count(pool, "SELECT COUNT(*) FROM albums").await,
        playlists: count(pool, "SELECT COUNT(*) FROM playlists").await,
        favorites: count(pool, "SELECT COUNT(*) FROM favorites").await,
        servers: count(pool, "SELECT COUNT(*) FROM servers").await,
    };
    tracing::info!(
        tracks = report.tracks,
        albums = report.albums,
        playlists = report.playlists,
        favorites = report.favorites,
        servers = report.servers,
        "db: legacy JSON import complete"
    );
    Ok(report)
}

/// Rename each plain `X.json` a real import consumed → `X.json.bak` (kept for
/// downgrade; never deleted). Gated on the consumed-files record the importer
/// writes — gating on "DB non-empty" would also fire when the import failed
/// and later runtime writes populated the DB, renaming files that were never
/// imported. A file the importer skipped as corrupt stays in place. Idempotent.
/// Also drops the obsolete `.db_migrated` sentinel from earlier builds.
/// Returns how many files were renamed.
pub async fn finalize_migration(pool: &SqlitePool, config_dir: &Path) -> Result<usize, DbError> {
    let consumed: Vec<String> =
        sqlx::query_scalar!("SELECT name FROM kv WHERE kind = 'legacy_import'")
            .fetch_all(pool)
            .await?;
    if consumed.is_empty() {
        return Ok(0);
    }
    let mut renamed = 0;
    for f in LEGACY_FILES {
        let src = config_dir.join(f);
        if consumed.iter().any(|c| c == f) && src.exists() && backup_aside(&src) {
            renamed += 1;
        }
    }
    let _ = std::fs::remove_file(config_dir.join(".db_migrated"));
    Ok(renamed)
}

/// Insert the saved-servers list, then upsert the active server WITH its creds.
/// Returns the resolved active server id (for `active_server_id` + server-track
/// source stamping). Creds (tokens/cookies) are handled locally and never logged.
async fn import_servers(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    cfg: &serde_json::Value,
    now: i64,
) -> Result<Option<String>, DbError> {
    if let Some(arr) = cfg.get("servers").and_then(|v| v.as_array()) {
        for s in arr {
            let id = str_at(s, "id");
            if id.is_empty() {
                continue;
            }
            let name = str_at(s, "name");
            let url = str_at(s, "url");
            let service = service_at(s);
            let yt_browser = opt_str_at(s, "yt_browser");
            let yt_anon = s
                .get("yt_anonymous")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let inserted = sqlx::query!(
                "INSERT OR IGNORE INTO servers (id, name, url, service) VALUES (?1, ?2, ?3, ?4)",
                id,
                name,
                url,
                service
            )
            .execute(&mut **tx)
            .await?
            .rows_affected();
            if inserted > 0 {
                let options = legacy_options(yt_browser.as_deref(), yt_anon);
                super::cfg_store::write_server_options(tx, &id, &options).await?;
            }
        }
    }

    let Some(srv) = cfg.get("server").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let name = str_at(srv, "name");
    let url = str_at(srv, "url");
    let service = service_at(srv);
    let token = opt_str_at(srv, "access_token");
    let user_id = opt_str_at(srv, "user_id");
    let yt_browser = opt_str_at(srv, "yt_browser");
    let yt_anon = srv
        .get("yt_anonymous")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    // Resolve id: explicit, else match a saved server by (url, service), else synth.
    let resolved = opt_str_at(srv, "id")
        .or_else(|| {
            cfg.get("servers")
                .and_then(|v| v.as_array())
                .and_then(|arr| {
                    arr.iter()
                        .find(|s| str_at(s, "url") == url && service_at(s) == service)
                        .map(|s| str_at(s, "id"))
                })
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| format!("legacy-{service}"));

    super::cfg_store::upsert_server_row(tx, &resolved, &name, &url, &service, now).await?;
    let options = legacy_options(yt_browser.as_deref(), yt_anon);
    super::cfg_store::write_server_options(tx, &resolved, &options).await?;
    super::cfg_store::write_server_credentials(
        tx,
        &resolved,
        token.as_deref(),
        user_id.as_deref(),
        now,
    )
    .await?;

    Ok(Some(resolved))
}

/// The legacy file predates Apple Music, so only the YT options can be set.
fn legacy_options(yt_browser: Option<&str>, yt_anonymous: bool) -> Vec<(&'static str, String)> {
    let defaults = config::MusicServer::default();
    super::cfg_store::server_options(
        yt_browser,
        yt_anonymous,
        None,
        None,
        &defaults.apple_music_storefront,
        &defaults.apple_music_language,
        None,
    )
}

/// The frontends whose UI state the importer seeds, as `ui_state_prefs.sql` seeds them from the tables.
const UI_FRONTENDS: [&str; 2] = ["kopuz", "gpui"];

/// The legacy config's settings and its active source, its state and credentials written to their tables; the caller writes its settings file after commit.
async fn import_config(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    cfg: &serde_json::Value,
    active_server_id: &Option<String>,
) -> Result<(config::Settings, config::Source), DbError> {
    let mut legacy = if cfg.is_null() {
        serde_json::json!({})
    } else {
        cfg.clone()
    };
    if let Some(obj) = legacy.as_object_mut() {
        // Servers, creds and counts were imported into their own tables already.
        for key in ["server", "servers", "listen_counts", "active_server_id"] {
            obj.remove(key);
        }
        obj.insert(
            "active_source".into(),
            match active_server_id {
                Some(id) => serde_json::json!({ "Server": id }),
                None => serde_json::json!("Local"),
            },
        );
    }
    let data = LegacyData::deserialize(&legacy).unwrap_or_default();
    let ui = match config::UiPrefs::deserialize(&legacy) {
        Ok(ui) => ui,
        Err(error) => {
            tracing::warn!(%error, "legacy config.json UI state is unreadable; importing defaults");
            config::UiPrefs::default()
        }
    };
    let settings: config::Settings = match serde_json::from_value(legacy) {
        Ok(settings) => settings,
        Err(error) => {
            tracing::warn!(%error, "legacy config.json is unreadable; importing defaults");
            config::Settings::default()
        }
    };
    for frontend in UI_FRONTENDS {
        super::frontend_prefs::seed(tx, frontend, &ui.entries()).await?;
    }
    for (key, value) in data.credentials() {
        super::cfg_store::write_integration_credential(tx, key, value).await?;
    }
    super::cfg_store::write_source_state(tx, Some(&data.active_source), Some(&data.device_id))
        .await?;
    super::cfg_store::write_playback_state(tx, data.volume, false).await?;
    super::cfg_store::write_discord_presence_paused(tx, data.discord_presence_paused).await?;
    for (server, folders) in &data.server_folders {
        super::cfg_store::write_server_folders(tx, server, folders).await?;
    }
    super::cfg_store::write_history(tx, &data.downloader_history).await?;
    for (item_id, path) in &data.offline_tracks {
        sqlx::query!(
            "INSERT OR REPLACE INTO offline_tracks (item_id, path) VALUES (?1, ?2)",
            item_id,
            path
        )
        .execute(&mut **tx)
        .await?;
    }
    for manifest in &data.pinned_stations {
        let id = serde_json::from_str::<serde_json::Value>(manifest)
            .ok()
            .and_then(|station| station.get("id")?.as_str().map(str::to_owned));
        let Some(id) = id else {
            continue;
        };
        super::writes::pin_station(tx, &id, manifest).await?;
    }
    Ok((settings, data.active_source))
}

/// `listen_counts` map → its own table, keyed by the source-qualified id
/// ([`TrackId::uid`]) the runtime looks up by (legacy keys carried the cover).
async fn import_listen_counts(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    cfg: &serde_json::Value,
    active_server: Option<&str>,
) -> Result<(), DbError> {
    let Some(map) = cfg.get("listen_counts").and_then(|v| v.as_object()) else {
        return Ok(());
    };
    for (k, v) in map {
        // Legacy server counts all belong to the one server the file knew.
        let (source, key) = match TrackId::from_legacy_path(k) {
            TrackId::Local(path) => ("local", path.to_string_lossy().into_owned()),
            TrackId::Server { item_id, .. } => match active_server {
                Some(server) => (server, item_id),
                None => continue,
            },
        };
        let count = v.as_i64().unwrap_or(0);
        // Accumulate: distinct legacy keys can collapse to one track (the old
        // "service:id:cover" form re-keyed when a cover changed).
        sqlx::query!(
            "INSERT INTO listen_counts (source, track_key, count) VALUES (?1, ?2, ?3) \
             ON CONFLICT(source, track_key) DO UPDATE SET count = count + ?3",
            source,
            key,
            count
        )
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Lift the legacy recently-played lists into the per-source `recently_played`
/// table (the importer predated it). The local list keys the local partition;
/// the single legacy server list keys the active server. Lists are newest-first,
/// so the head gets the highest rank (matching `push_recent`'s MAX+1 ordering).
async fn import_recently_played(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    cfg: &serde_json::Value,
    active_server_id: &Option<String>,
) -> Result<(), DbError> {
    let mut lists: Vec<(String, &str)> = vec![("local".to_string(), "recently_played")];
    if let Some(id) = active_server_id {
        lists.push((id.clone(), "recently_played_server"));
    }
    for (source, field) in lists {
        let Some(arr) = cfg.get(field).and_then(|v| v.as_array()) else {
            continue;
        };
        let n = arr.len() as i64;
        for (i, item) in arr.iter().enumerate() {
            if let Some(key) = item.as_str() {
                let rank = n - i as i64; // newest (i=0) → highest rank
                sqlx::query(
                    "INSERT OR IGNORE INTO recently_played (source, track_key, played_at) VALUES (?1, ?2, ?3)",
                )
                .bind(&source)
                .bind(key)
                .bind(rank)
                .execute(&mut **tx)
                .await?;
            }
        }
    }
    Ok(())
}

async fn import_artist_images(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    sources: &[&str],
    kind: &str,
    map: &HashMap<String, String>,
) -> Result<(), DbError> {
    // The legacy maps are keyed by folded name: the unlinked rows of that name, and a linked one only for a custom photo.
    for source in sources {
        for (artist, image) in map {
            sqlx::query!(
                "INSERT OR IGNORE INTO artist_images (source, artist_key, kind, image_ref) \
                 SELECT source, key, ?3, ?4 FROM artists \
                  WHERE source = ?1 AND name_key = ?2 AND (source_artist_id IS NULL OR ?3 = 'custom')",
                source,
                artist,
                kind,
                image
            )
            .execute(&mut **tx)
            .await?;
        }
    }
    Ok(())
}

async fn insert_album(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    source: &str,
    a: &LegacyAlbum,
) -> Result<(), DbError> {
    let manual = a.manual_cover as i64;
    let billed = a.artist.trim();
    let artist_pk = match billed.is_empty() {
        true => None,
        false => Some(super::writes::file_artist(tx, source, billed, None).await?),
    };
    sqlx::query!(
        "INSERT OR IGNORE INTO albums \
           (source, source_album_id, title, artist, genre, year, cover_path, manual_cover, artist_pk) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        source,
        a.id,
        a.title,
        a.artist,
        a.genre,
        a.year,
        a.cover_path,
        manual,
        artist_pk
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn insert_track(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    source: &str,
    t: &Track,
) -> Result<(), DbError> {
    let track_key = t.id.key().into_owned();
    let path = t.id.local_path().map(|p| p.to_string_lossy().into_owned());
    let service = t.id.service().map(|s| service_str(s).to_string());
    let duration = t.duration as i64;
    let khz = t.khz as i64;
    let bitrate = t.bitrate as i64;
    let track_number = t.track_number.map(|n| n as i64);
    let disc_number = t.disc_number.map(|n| n as i64);
    let inserted = sqlx::query_scalar!(
        "INSERT OR IGNORE INTO tracks \
           (source, track_key, path, service, source_album_id, title, artist, album, duration, \
            khz, bitrate, track_number, disc_number, cover_path) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) \
         RETURNING rowid_pk AS \"pk!: i64\"",
        source,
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
        t.cover
    )
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(pk) = inserted {
        super::writes::write_track_children(tx, source, pk, t).await?;
    }
    Ok(())
}

async fn insert_playlist(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    source: &str,
    source_pl_id: &str,
    name: &str,
    cover_path: &Option<String>,
    image_tag: Option<&str>,
    position: i64,
) -> Result<i64, DbError> {
    let rec = sqlx::query!(
        "INSERT INTO playlists (source, source_pl_id, name, cover_path, image_tag, position) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
         ON CONFLICT(source, source_pl_id) DO UPDATE SET name=?3, cover_path=?4, image_tag=?5, position=?6 \
         RETURNING rowid_pk",
        source,
        source_pl_id,
        name,
        cover_path,
        image_tag,
        position
    )
    .fetch_one(&mut **tx)
    .await?;
    Ok(rec.rowid_pk)
}

async fn insert_playlist_tracks(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    playlist_pk: i64,
    refs: &[String],
) -> Result<(), DbError> {
    for (pos, r) in refs.iter().enumerate() {
        let pos = pos as i64;
        sqlx::query!(
            "INSERT OR IGNORE INTO playlist_tracks (playlist_pk, position, track_ref) \
             VALUES (?1, ?2, ?3)",
            playlist_pk,
            pos,
            r
        )
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

async fn insert_favorite(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    server_id: &str,
    ref_: &str,
    now: i64,
) -> Result<(), DbError> {
    sqlx::query!(
        "INSERT OR IGNORE INTO favorites (server_id, ref, created_at) VALUES (?1, ?2, ?3)",
        server_id,
        ref_,
        now
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Convert a mirrored track to the typed shape. Tolerates BOTH on-disk forms:
/// the legacy `"path"` string AND the new `"id"`+`"cover"` (a file rewritten by
/// an intermediate build carries the new shape). Returns `None` for an entry
/// with neither — skipped rather than failing the whole import.
fn legacy_to_track(l: &LegacyTrack) -> Option<Track> {
    let (id, cover) = if let Some(id) = &l.id {
        (id.clone(), l.cover.clone())
    } else if let Some(path) = &l.path {
        (TrackId::from_legacy_path(path), split_legacy_cover(path))
    } else {
        return None;
    };
    Some(Track {
        id,
        cover,
        album_id: l.album_id.clone(),
        title: l.title.clone(),
        artist: l.artist.clone(),
        album: l.album.clone(),
        duration: l.duration,
        khz: l.khz,
        bitrate: l.bitrate,
        bit_depth: 0,
        bpm: None,
        track_number: l.track_number,
        disc_number: l.disc_number,
        musicbrainz_release_id: l.musicbrainz_release_id.clone(),
        musicbrainz_recording_id: l.musicbrainz_recording_id.clone(),
        musicbrainz_track_id: l.musicbrainz_track_id.clone(),
        playlist_item_id: l.playlist_item_id.clone(),
        artists: l.artists.clone(),
        replay_gain: config::ReplayGainInfo::default(),
        counterpart: None,
        credits: Vec::new(),
        explicit: false,
        plays: None,
    })
}

/// The cover smuggled as the legacy path's 3rd `:` segment (`service:id:cover`),
/// if any. Local paths and bare server ids have none.
fn split_legacy_cover(path: &str) -> Option<String> {
    for prefix in ["ytmusic", "jellyfin", "subsonic", "custom"] {
        if let Some(rest) = path.strip_prefix(prefix).and_then(|r| r.strip_prefix(':')) {
            return rest
                .split_once(':')
                .map(|(_, cover)| cover.to_string())
                .filter(|c| !c.is_empty());
        }
    }
    None
}

fn str_at(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

fn opt_str_at(v: &serde_json::Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn service_at(v: &serde_json::Value) -> String {
    let s = str_at(v, "service");
    if s.is_empty() {
        "Jellyfin".to_string()
    } else {
        s
    }
}

async fn db_has_data(pool: &SqlitePool) -> Result<bool, DbError> {
    let has_cfg: Option<i64> =
        sqlx::query_scalar!("SELECT 1 AS \"configured!: i64\" FROM app_state WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    if has_cfg.is_some() {
        return Ok(true);
    }
    let any_track: i64 = sqlx::query_scalar!("SELECT EXISTS (SELECT 1 FROM tracks)")
        .fetch_one(pool)
        .await?;
    Ok(any_track != 0)
}

async fn count(pool: &SqlitePool, sql: &str) -> usize {
    sqlx::query_scalar::<_, i64>(sql)
        .fetch_one(pool)
        .await
        .unwrap_or(0)
        .max(0) as usize
}

/// Read + parse one legacy file, tolerating damage: an unreadable or
/// unparseable file logs a warning and yields `None` (the caller imports its
/// default and leaves the file un-renamed for repair) instead of aborting the
/// whole import.
fn read_json_tolerant<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let s = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(error = %e, file = %path.display(), "db: unreadable legacy json — skipping it");
            return None;
        }
    };
    match serde_json::from_str(&s) {
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!(error = %e, file = %path.display(), "db: corrupt legacy json — skipping it (file left in place)");
            None
        }
    }
}

/// Rename `X.json` → `X.json.bak`. If a `.bak` already exists, the OLD one is
/// aged to `.bak.<unix>` so the plain `.bak` is always the freshest copy —
/// a later import never reads a `.bak`. Never deletes. Best-effort.
fn backup_aside(src: &Path) -> bool {
    let mut dst = src.as_os_str().to_os_string();
    dst.push(".bak");
    let dst = std::path::PathBuf::from(dst);
    if dst.exists() {
        let mut aged = dst.as_os_str().to_os_string();
        aged.push(format!(".{}", utils::unix_now()));
        if let Err(e) = std::fs::rename(&dst, std::path::PathBuf::from(aged)) {
            tracing::warn!(error = %e, "db: could not age old .bak aside");
            return false;
        }
    }
    if let Err(e) = std::fs::rename(src, &dst) {
        tracing::warn!(error = %e, src = %src.display(), "db: could not back up legacy json");
        return false;
    }
    true
}

// Legacy on-disk shapes (pre-#347). Only `Track` changed, but the containers
// embed it, so the lot is mirrored to deserialize the old files faithfully.

#[derive(Deserialize)]
struct LegacyTrack {
    /// Legacy form: the overloaded `"service:id[:cover]"` / filesystem path.
    #[serde(default)]
    path: Option<String>,
    /// New form (a file rewritten by an intermediate build): the typed id.
    #[serde(default)]
    id: Option<TrackId>,
    #[serde(default)]
    cover: Option<String>,
    #[serde(default)]
    album_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
    #[serde(default)]
    duration: u64,
    #[serde(default)]
    khz: u32,
    #[serde(default)]
    bitrate: u16,
    #[serde(default)]
    track_number: Option<u32>,
    #[serde(default)]
    disc_number: Option<u32>,
    #[serde(default)]
    musicbrainz_release_id: Option<String>,
    #[serde(default)]
    musicbrainz_recording_id: Option<String>,
    #[serde(default)]
    musicbrainz_track_id: Option<String>,
    #[serde(default)]
    playlist_item_id: Option<String>,
    #[serde(default)]
    artists: Vec<String>,
}

#[derive(Deserialize)]
struct LegacyAlbum {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    genre: String,
    #[serde(default)]
    year: i64,
    #[serde(default)]
    cover_path: Option<String>,
    #[serde(default)]
    manual_cover: bool,
}

#[derive(Deserialize, Default)]
struct LegacyLibrary {
    #[serde(default)]
    tracks: Vec<LegacyTrack>,
    #[serde(default)]
    albums: Vec<LegacyAlbum>,
    #[serde(default)]
    jellyfin_tracks: Vec<LegacyTrack>,
    #[serde(default)]
    jellyfin_albums: Vec<LegacyAlbum>,
    #[serde(default)]
    last_yt_sync_at: Option<i64>,
    #[serde(default)]
    last_yt_playlists_sync_at: Option<i64>,
    #[serde(default)]
    server_artist_images: HashMap<String, String>,
    #[serde(default)]
    local_artist_images: HashMap<String, String>,
    #[serde(default)]
    custom_artist_images: HashMap<String, String>,
}

#[derive(Deserialize)]
struct LegacyPlaylist {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    tracks: Vec<String>,
    #[serde(default)]
    cover_path: Option<String>,
}

#[derive(Deserialize)]
struct LegacyJellyfinPlaylist {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    tracks: Vec<String>,
    #[serde(default)]
    image_tag: Option<String>,
    #[serde(default)]
    cover_path: Option<String>,
}

#[derive(Deserialize)]
struct LegacyFolder {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    playlist_ids: Vec<String>,
}

#[derive(Deserialize, Default)]
struct LegacyPlaylists {
    #[serde(default)]
    playlists: Vec<LegacyPlaylist>,
    #[serde(default)]
    jellyfin_playlists: Vec<LegacyJellyfinPlaylist>,
    #[serde(default)]
    folders: Vec<LegacyFolder>,
}

#[derive(Deserialize, Default)]
struct LegacyFavorites {
    #[serde(default)]
    local_favorites: Vec<String>,
    #[serde(default)]
    jellyfin_favorites: Vec<String>,
}

fn default_version() -> u32 {
    1
}

#[derive(Deserialize, Default)]
struct LegacyQueue {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    queue: Vec<LegacyTrack>,
    #[serde(default)]
    current_queue_index: i64,
    #[serde(default)]
    progress_secs: i64,
    #[serde(default)]
    shuffle_order: Vec<u32>,
    #[serde(default)]
    shuffle_enabled: bool,
}

/// The library data, source state, runtime state and credentials an old config blob or `config.json` held beside its settings.
#[derive(Deserialize)]
#[serde(default)]
struct LegacyData {
    offline_tracks: HashMap<String, String>,
    pinned_stations: Vec<String>,
    #[serde(rename = "ytdlp_history")]
    downloader_history: Vec<config::DownloaderHistoryEntry>,
    server_folders: HashMap<String, Vec<String>>,
    active_source: config::Source,
    device_id: String,
    volume: f32,
    discord_presence_paused: Option<bool>,
    musicbrainz_token: String,
    librefm_session_key: String,
}

impl LegacyData {
    /// Each credential under the `integration_credentials` key it is stored by.
    fn credentials(&self) -> [(&'static str, &str); 2] {
        [
            ("musicbrainz_token", &self.musicbrainz_token),
            ("librefm_session_key", &self.librefm_session_key),
        ]
    }
}

impl Default for LegacyData {
    fn default() -> Self {
        Self {
            offline_tracks: HashMap::new(),
            pinned_stations: Vec::new(),
            downloader_history: Vec::new(),
            server_folders: HashMap::new(),
            active_source: config::Source::default(),
            device_id: uuid::Uuid::new_v4().to_string(),
            volume: 1.0,
            discord_presence_paused: Some(true),
            musicbrainz_token: String::new(),
            librefm_session_key: String::new(),
        }
    }
}

#[cfg(test)]
mod eol_reconcile_tests {
    use super::*;
    use crate::backend::open_pool;
    use sha2::{Digest, Sha384};

    /// A DB created by a CRLF build (Windows) must open under this (LF) build,
    /// and the stored checksums get re-stamped to canonical — while a genuine
    /// migration edit is still rejected.
    #[tokio::test]
    async fn crlf_db_reconciles_but_real_edit_still_fails() {
        let dir = std::env::temp_dir().join(format!("kopuz-eol-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let db = dir.join("t.db");
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(with_ext(&db, ext));
        }

        let pool = open_pool(&db).await.unwrap();
        run_migrations(&pool, None).await.unwrap();

        // Simulate a DB written by a CRLF build: every stored checksum becomes
        // the CRLF-variant hash of the same migration SQL.
        for m in MIGRATOR.iter() {
            let crlf = m.sql.replace("\r\n", "\n").replace('\n', "\r\n");
            sqlx::query("UPDATE _sqlx_migrations SET checksum = ?1 WHERE version = ?2")
                .bind(Sha384::digest(crlf.as_bytes()).to_vec())
                .bind(m.version)
                .execute(&pool)
                .await
                .unwrap();
        }

        // Reopen: the EOL-only mismatch must reconcile, not error.
        run_migrations(&pool, None)
            .await
            .expect("CRLF-only checksum mismatch should reconcile");

        // Checksums are now canonical (this binary's).
        let stored: Vec<(i64, Vec<u8>)> =
            sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations")
                .fetch_all(&pool)
                .await
                .unwrap();
        for m in MIGRATOR.iter() {
            let ck = stored.iter().find(|(v, _)| *v == m.version).map(|(_, c)| c);
            assert_eq!(ck.unwrap().as_slice(), m.checksum.as_ref());
        }

        // A genuine modification (checksum matching neither line ending) must
        // still be refused.
        sqlx::query(
            "UPDATE _sqlx_migrations SET checksum = ?1 \
             WHERE version = (SELECT MIN(version) FROM _sqlx_migrations)",
        )
        .bind(vec![0u8; 48])
        .execute(&pool)
        .await
        .unwrap();
        assert!(
            run_migrations(&pool, None).await.is_err(),
            "a real migration edit must still be rejected"
        );

        drop(pool);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod artist_fill_tests {
    use super::*;

    /// A library stored before artist rows existed comes out with each name filed once per source, Unicode-folded.
    #[tokio::test]
    async fn stored_names_are_filed_as_artists_on_the_way_up() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        let before = sqlx::migrate::Migrator {
            migrations: std::borrow::Cow::Owned(
                MIGRATOR
                    .iter()
                    .filter(|m| m.version < ARTISTS_CREATED)
                    .cloned()
                    .collect(),
            ),
            ..sqlx::migrate::Migrator::DEFAULT
        };
        before.run(&pool).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO tracks (rowid_pk, source, track_key, source_album_id, title, artist, album, artists_json) VALUES \
               (1, 'local', '/a', 'al-1', 'a', 'Émilie feat. Ada', 'One', '[\"Émilie\", \" Ada \"]'), \
               (2, 'local', '/b', 'al-1', 'b', 'ÉMILIE', 'One', '[]'), \
               (3, 'local:x', 'b', 'al-2', 'c', 'Émilie', 'Two', '[\"Émilie\"]'); \
             INSERT INTO albums (source, source_album_id, title, artist) VALUES \
               ('local', 'al-1', 'One', 'émilie'), ('local', 'al-3', 'Three', '  ');",
        )
        .execute(&pool)
        .await
        .unwrap();

        run_migrations(&pool, None).await.unwrap();

        let artists: Vec<(String, String)> =
            sqlx::query_as("SELECT source, name FROM artists ORDER BY source, name")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            artists,
            [
                ("local".into(), "Ada".into()),
                ("local".into(), "Émilie".into()),
                ("local:x".into(), "Émilie".into()),
            ]
        );
        let credits: Vec<(i64, i64, String, String)> = sqlx::query_as(
            "SELECT c.track_pk, c.position, c.name, a.name FROM track_credits c \
               JOIN artists a ON a.id = c.artist_pk ORDER BY c.track_pk, c.position",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            credits,
            [
                (1, 0, "Émilie".into(), "Émilie".into()),
                (1, 1, "Ada".into(), "Ada".into()),
                (2, 0, "ÉMILIE".into(), "Émilie".into()),
                (3, 0, "Émilie".into(), "Émilie".into()),
            ]
        );
        let billed: Vec<(String, Option<String>)> = sqlx::query_as(
            "SELECT al.source_album_id, a.name FROM albums al \
               LEFT JOIN artists a ON a.id = al.artist_pk ORDER BY al.source_album_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            billed,
            [
                ("al-1".into(), Some("Émilie".into())),
                ("al-2".into(), Some("Émilie".into())),
                ("al-3".into(), None),
            ]
        );
    }

    /// A derived album follows the artist its track credits now, a synced one keeps its billing, and a row nothing points at goes.
    #[tokio::test]
    async fn a_derived_album_follows_its_tracks_credits_on_the_way_up() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        let before = sqlx::migrate::Migrator {
            migrations: std::borrow::Cow::Owned(
                MIGRATOR
                    .iter()
                    .filter(|m| m.version <= LYRICS_CACHE_DROPPED)
                    .cloned()
                    .collect(),
            ),
            ..sqlx::migrate::Migrator::DEFAULT
        };
        before.run(&pool).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO artists (id, source, source_artist_id, name, name_key) VALUES \
               (1, 'srv', 'UC-ada', 'Ada', 'ada'), \
               (2, 'srv', NULL, 'Ada', 'ada'), \
               (3, 'srv', NULL, 'Boris', 'boris'); \
             INSERT INTO albums (source, source_album_id, title, artist, artist_pk, derived) VALUES \
               ('srv', 'al-1', 'One', 'Ada', 2, 1), \
               ('srv', 'al-2', 'Two', 'Boris', 3, 0), \
               ('srv', 'al-3', 'Three', 'Boris', 3, 1); \
             INSERT INTO tracks (rowid_pk, source, track_key, source_album_id, title, artist, album) VALUES \
               (10, 'srv', 't1', 'al-1', 'a', 'Ada', 'One'), \
               (11, 'srv', 't2', 'al-2', 'b', 'Boris', 'Two'), \
               (12, 'srv', 't3', 'al-3', 'c', 'Boris', 'Three'); \
             INSERT INTO track_credits (track_pk, position, artist_pk, name) VALUES \
               (10, 0, 1, 'Ada'), (11, 0, 1, 'Ada'), (12, 0, 1, 'Ada'), (12, 1, 3, 'Boris');",
        )
        .execute(&pool)
        .await
        .unwrap();

        run_migrations(&pool, None).await.unwrap();

        let billed: Vec<(String, i64)> = sqlx::query_as(
            "SELECT source_album_id, artist_pk FROM albums ORDER BY source_album_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            billed,
            [("al-1".into(), 1), ("al-2".into(), 3), ("al-3".into(), 1)],
            "a derived byline spelling a later credit still takes the first"
        );
        let rows: Vec<i64> = sqlx::query_scalar("SELECT id FROM artists ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(
            rows,
            [1, 3],
            "the unlinked Ada nothing points at any more is gone"
        );
    }
}

#[cfg(test)]
mod row_fill_tests {
    use super::*;

    fn queued(key: &str) -> Track {
        Track {
            id: TrackId::Server {
                service: config::MusicService::YtMusic,
                item_id: key.into(),
            },
            cover: None,
            album_id: String::new(),
            title: key.into(),
            artist: "Ada".into(),
            album: String::new(),
            duration: u64::MAX,
            khz: 0,
            bitrate: 0,
            bit_depth: 0,
            bpm: None,
            track_number: None,
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            artists: vec!["Ada".into()],
            credits: vec![reader::ArtistCredit::linked("Ada", "UC-ada")],
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        }
    }

    /// Every document the blob and kv held comes out as rows, and the documents are gone.
    #[tokio::test]
    async fn the_stored_documents_become_rows_on_the_way_up() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool, None).await.unwrap();
        // Back to just before the new tables, with every document an older build left.
        for sql in [
            "DROP TABLE queue_shuffle",
            "DROP TABLE queue_credits",
            "DROP TABLE queue_tracks",
            "DROP TABLE offline_tracks",
            "DROP TABLE pinned_stations",
            "DROP TABLE lyric_chunks",
            "DROP TABLE lyric_lines",
            "DROP TABLE lyrics",
            "DROP TABLE app_state",
            "DROP TABLE integration_credentials",
            "DROP TABLE ytdlp_history",
            "DROP TABLE server_folders",
            "CREATE TABLE app_config (id INTEGER PRIMARY KEY CHECK (id = 1), json TEXT NOT NULL)",
            "DROP TABLE queue_state",
            "CREATE TABLE queue_state (id INTEGER PRIMARY KEY CHECK (id = 1), version INTEGER NOT NULL DEFAULT 1, current_queue_index INTEGER NOT NULL DEFAULT 0, progress_secs INTEGER NOT NULL DEFAULT 0, shuffle_enabled INTEGER NOT NULL DEFAULT 0)",
            "ALTER TABLE queue_state ADD COLUMN queue_json TEXT NOT NULL DEFAULT '[]'",
            "ALTER TABLE queue_state ADD COLUMN shuffle_order_json TEXT NOT NULL DEFAULT '[]'",
            "DROP TABLE artist_images",
            "CREATE TABLE artist_images (artist_norm TEXT NOT NULL, kind TEXT NOT NULL, image_ref TEXT NOT NULL, PRIMARY KEY (artist_norm, kind))",
            "DROP VIEW IF EXISTS artist_cover_albums",
            "DROP VIEW artist_credit_rows",
            "DROP TRIGGER artists_key_required",
            "DROP INDEX idx_artists_key",
            "ALTER TABLE artists DROP COLUMN key",
            "ALTER TABLE artists DROP COLUMN named_by_source",
            "ALTER TABLE tracks DROP COLUMN rg_track_gain",
            "ALTER TABLE tracks DROP COLUMN rg_track_peak",
            "ALTER TABLE tracks DROP COLUMN rg_album_gain",
            "ALTER TABLE tracks DROP COLUMN rg_album_peak",
            "ALTER TABLE tracks DROP COLUMN explicit",
            "ALTER TABLE tracks DROP COLUMN plays",
            "ALTER TABLE tracks DROP COLUMN bit_depth",
            "ALTER TABLE tracks DROP COLUMN bpm",
            "ALTER TABLE tracks DROP COLUMN file_mtime",
            "ALTER TABLE tracks DROP COLUMN file_size",
            "ALTER TABLE listen_counts DROP COLUMN last_played_at",
            "DROP TABLE offline_cache",
            "DROP TABLE plugin_store",
            "DROP TABLE listen_events",
            "DROP TABLE server_track_stats",
            "DROP TABLE hub_sync_state",
            "DROP TABLE hub_sync_outbox",
            "DROP TABLE hub_sync_unattributed_ops",
            "DROP TABLE hub_sync_lww",
            "DELETE FROM _sqlx_migrations WHERE version >= 20260930000000",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        let queue = serde_json::to_string(&[queued("a"), queued("b")]).unwrap();
        sqlx::query(
            "INSERT INTO queue_state (id, queue_json, current_queue_index, shuffle_order_json) \
             VALUES (1, ?1, 1, '[1, 0]')",
        )
        .bind(queue)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO app_config (id, json) VALUES (1, '{"theme":"dark","volume":0.3,"discord_presence_paused":false,"active_source":{"Server":"yt-1"},"album_sort":[{"field":"Year","direction":"Desc"}],"librefm_session_key":"sk","offline_tracks":{"t1":"/c/t1.flac"},"pinned_stations":["{\"id\":\"moe\"}", "not json"]}');
               INSERT INTO servers (id, name, url, service, updated_at) VALUES ('yt-1', 'yt', '', 'YtMusic', 0);
               INSERT INTO kv (name, kind, value) VALUES
                 ('yt_sync', 'timestamps', '{"last_yt_sync_at":1700000000,"last_yt_playlists_sync_at":null}'),
                 ('legacy_import', 'files', '["config.json","library.json"]'),
                 ('k1', 'lyrics', '{"kind":"synced2","lines":[{"start_time":1.5,"text":"hi","chunks":[{"start_time":1.5,"text":"h"}],"background":true}]}'),
                 ('k2', 'lyrics', '{"kind":"plain","text":"words"}'),
                 ('k3', 'lyrics', '{"kind":"none","ts":42}'),
                 ('k4', 'lyrics', '{"kind":"synced","lines":[]}');"#,
        )
        .execute(&pool)
        .await
        .unwrap();

        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.toml");
        run_migrations(&pool, Some(&settings)).await.unwrap();

        let queue: Vec<(i64, String, Option<i64>)> = sqlx::query_as(
            "SELECT position, track_key, duration FROM queue_tracks ORDER BY position",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(queue, [(0, "a".into(), None), (1, "b".into(), None)]);
        let credit: (String, Option<String>) = sqlx::query_as(
            "SELECT name, source_artist_id FROM queue_credits WHERE queue_position = 0",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(credit, ("Ada".into(), Some("UC-ada".into())));
        let shuffle: Vec<i64> =
            sqlx::query_scalar("SELECT position FROM queue_shuffle ORDER BY step")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(shuffle, [1, 0]);

        let offline: Vec<(String, String)> =
            sqlx::query_as("SELECT item_id, path FROM offline_tracks")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(offline, [("t1".into(), "/c/t1.flac".into())]);
        let pins: Vec<String> = sqlx::query_scalar("SELECT id FROM pinned_stations")
            .fetch_all(&pool)
            .await
            .unwrap();
        assert_eq!(pins, ["moe"], "an unreadable pin is dropped");
        let state: (String, f64, Option<bool>, bool) = sqlx::query_as(
            "SELECT active_source, volume, discord_presence_paused, muted FROM app_state WHERE id = 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            state,
            ("yt-1".into(), f64::from(0.3f32), Some(false), false),
            "the blob's state is rows now"
        );
        let sorts: Vec<(String, String)> = sqlx::query_as(
            "SELECT frontend, value FROM frontend_prefs WHERE key = 'album_sort' ORDER BY frontend",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let year_desc = r#"[{"field":"Year","direction":"Desc"}]"#.to_string();
        assert_eq!(
            sorts,
            [
                ("gpui".into(), year_desc.clone()),
                ("kopuz".into(), year_desc)
            ],
            "the blob's sort reaches each frontend's prefs"
        );
        let secret: String = sqlx::query_scalar(
            "SELECT value FROM integration_credentials WHERE key = 'librefm_session_key'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(secret, "sk");
        let written: toml::Table = std::fs::read_to_string(&settings)
            .expect("the blob's settings went to the file")
            .parse()
            .unwrap();
        assert_eq!(written["theme"].as_str(), Some("dark"));
        assert!(!written.contains_key("volume") && !written.contains_key("librefm_session_key"));
        assert!(!written.contains_key("discord_presence_paused"));

        let kv: Vec<(String, String, String)> =
            sqlx::query_as("SELECT name, kind, value FROM kv ORDER BY kind, name")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            kv,
            [
                ("config.json".into(), "legacy_import".into(), String::new()),
                ("library.json".into(), "legacy_import".into(), String::new()),
                (
                    "synced:favorites".into(),
                    "yt-1".into(),
                    "1700000000".into()
                ),
            ]
        );

        let lyrics: Vec<(String, String, Option<String>)> =
            sqlx::query_as("SELECT cache_key, kind, plain_text FROM lyrics ORDER BY cache_key")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            lyrics,
            [
                ("k1".into(), "synced".into(), None),
                ("k2".into(), "plain".into(), Some("words".into())),
                ("k3".into(), "none".into(), None),
            ],
            "an entry in a format no build reads any more is dropped"
        );
        let line: (f64, String, i64) = sqlx::query_as(
            "SELECT start_time, text, background FROM lyric_lines WHERE cache_key = 'k1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(line, (1.5, "hi".into(), 1));
        let chunk: String =
            sqlx::query_scalar("SELECT text FROM lyric_chunks WHERE cache_key = 'k1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(chunk, "h");
        let missed_at: i64 =
            sqlx::query_scalar("SELECT fetched_at FROM lyrics WHERE cache_key = 'k3'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(missed_at, 42);
    }
}

#[cfg(test)]
mod master_order_tests {
    use super::*;

    /// The newest migration master ships; ours numbered below it reach a database master made only after it.
    const MASTER_NEWEST: i64 = 20261009000000;

    fn ours_before_master(version: i64) -> bool {
        (20261006000000..20261007000000).contains(&version)
    }

    #[tokio::test]
    async fn a_database_master_migrated_applies_ours_numbered_before_its_newest() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::migrate::Migrator {
            migrations: std::borrow::Cow::Owned(
                MIGRATOR
                    .iter()
                    .filter(|m| m.version <= MASTER_NEWEST && !ours_before_master(m.version))
                    .cloned()
                    .collect(),
            ),
            ..sqlx::migrate::Migrator::DEFAULT
        }
        .run(&pool)
        .await
        .unwrap();
        let pending = Pending::read(&pool).await.unwrap();
        assert!(
            pending
                .versions
                .iter()
                .any(|version| ours_before_master(*version))
        );

        run_migrations(&pool, None).await.unwrap();

        let versions: Vec<i64> =
            sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success = 1")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(versions.len(), MIGRATOR.iter().count());
        assert!(versions.iter().any(|version| ours_before_master(*version)));
    }
}

#[cfg(test)]
mod ui_state_prefs_tests {
    use super::*;
    use config::{
        AlbumSortField, AlbumViewMode, ArtistSortField, ArtistViewOrder, HomeSection,
        ListenNowStyle, SortCriterion, SortDirection, SortOrder, TrackSortField,
    };

    const UI_STATE_PREFS: i64 = 20261019000006;

    async fn prefs(pool: &SqlitePool, frontend: &str) -> HashMap<String, String> {
        sqlx::query_as::<_, (String, String)>(
            "SELECT key, value FROM frontend_prefs WHERE frontend = ?1",
        )
        .bind(frontend)
        .fetch_all(pool)
        .await
        .unwrap()
        .into_iter()
        .collect()
    }

    fn read<T: serde::de::DeserializeOwned>(prefs: &HashMap<String, String>, key: &str) -> T {
        let text = prefs.get(key).unwrap_or_else(|| panic!("{key} missing"));
        serde_json::from_str(text).unwrap_or_else(|error| panic!("{key} = {text}: {error}"))
    }

    /// The UI state the app kept becomes the same prefs for both frontends, in the shape serde reads, and its old home is gone.
    #[tokio::test]
    async fn the_ui_state_becomes_each_frontends_prefs() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        let before = sqlx::migrate::Migrator {
            migrations: std::borrow::Cow::Owned(
                MIGRATOR
                    .iter()
                    .filter(|m| m.version < UI_STATE_PREFS)
                    .cloned()
                    .collect(),
            ),
            ..sqlx::migrate::Migrator::DEFAULT
        };
        before.run(&pool).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO app_state (id, device_id, active_source, source_explicitly_set, volume, \
               discord_presence_paused, fullscreen_tabs_collapsed, sort_order, album_view_mode, \
               artist_album_view_mode, artists_view_mode, artist_view_order, listen_now_style, hero_height) \
             VALUES (1, 'dev', 'local', 1, 0.5, NULL, 1, 'Album', 'List', 'Grid', 'List', 'Albums', 'Cards', 420); \
             INSERT INTO view_sorts (view, position, field, direction) VALUES \
               ('albums', 1, 'Title', 'Asc'), ('albums', 0, 'Year', 'Desc'), \
               ('library', 0, 'DateAdded', 'Desc'), ('artists', 0, 'Tracks', 'Asc'); \
             INSERT INTO sidebar_items (position, item) VALUES (1, 'home'), (0, 'albums'); \
             INSERT INTO home_sections (position, key, enabled) VALUES (1, 'hero', 1), (0, 'playlists', 0); \
             INSERT INTO frontend_prefs (frontend, key, value) VALUES ('gpui', 'hero_height', '999');",
        )
        .execute(&pool)
        .await
        .unwrap();

        run_migrations(&pool, None).await.unwrap();

        let kopuz = prefs(&pool, "kopuz").await;
        let gpui = prefs(&pool, "gpui").await;
        for prefs in [&kopuz, &gpui] {
            assert!(read::<bool>(prefs, "source_explicitly_set"));
            assert!(read::<bool>(prefs, "fullscreen_tabs_collapsed"));
            assert_eq!(read::<SortOrder>(prefs, "sort_order"), SortOrder::Album);
            assert_eq!(
                read::<Vec<SortCriterion<AlbumSortField>>>(prefs, "album_sort"),
                [
                    SortCriterion::new(AlbumSortField::Year, SortDirection::Desc),
                    SortCriterion::new(AlbumSortField::Title, SortDirection::Asc),
                ]
            );
            assert_eq!(
                read::<Vec<SortCriterion<TrackSortField>>>(prefs, "library_sort"),
                [SortCriterion::new(
                    TrackSortField::DateAdded,
                    SortDirection::Desc
                )]
            );
            assert_eq!(
                read::<Vec<SortCriterion<ArtistSortField>>>(prefs, "artist_sort"),
                [SortCriterion::new(
                    ArtistSortField::Tracks,
                    SortDirection::Asc
                )]
            );
            assert!(
                read::<Vec<SortCriterion<AlbumSortField>>>(prefs, "artist_album_sort").is_empty(),
                "a view whose sort was emptied stays empty, as it loaded before"
            );
            assert_eq!(
                read::<AlbumViewMode>(prefs, "album_view_mode"),
                AlbumViewMode::List
            );
            assert_eq!(
                read::<AlbumViewMode>(prefs, "artist_album_view_mode"),
                AlbumViewMode::Grid
            );
            assert_eq!(
                read::<AlbumViewMode>(prefs, "artists_view_mode"),
                AlbumViewMode::List
            );
            assert_eq!(
                read::<ArtistViewOrder>(prefs, "artist_view_order"),
                ArtistViewOrder::Albums
            );
            assert_eq!(
                read::<ListenNowStyle>(prefs, "listen_now_style"),
                ListenNowStyle::Cards
            );
            assert_eq!(
                read::<Vec<String>>(prefs, "sidebar_order"),
                ["albums", "home"]
            );
            assert_eq!(
                read::<Vec<HomeSection>>(prefs, "home_sections"),
                [
                    HomeSection {
                        key: "playlists".into(),
                        enabled: false,
                    },
                    HomeSection {
                        key: "hero".into(),
                        enabled: true,
                    },
                ]
            );
            assert_eq!(prefs.len(), 15);
        }
        assert_eq!(read::<u32>(&kopuz, "hero_height"), 420);
        assert_eq!(
            read::<u32>(&gpui, "hero_height"),
            999,
            "a pref the frontend stored itself wins"
        );
        let mut seeded = kopuz.clone();
        seeded.remove("hero_height");
        let mut theirs = gpui.clone();
        theirs.remove("hero_height");
        assert_eq!(seeded, theirs, "both frontends are seeded alike");
        assert_eq!(
            kopuz["album_sort"],
            serde_json::to_string(&[
                SortCriterion::new(AlbumSortField::Year, SortDirection::Desc),
                SortCriterion::new(AlbumSortField::Title, SortDirection::Asc),
            ])
            .unwrap(),
            "encoded as serde writes the field"
        );

        let moved: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('view_sorts', 'sidebar_items', 'home_sections')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(moved, 0, "the old tables are dropped");
        let columns: Vec<String> =
            sqlx::query_scalar("SELECT name FROM pragma_table_info('app_state') ORDER BY cid")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            columns,
            [
                "id",
                "device_id",
                "active_source",
                "volume",
                "discord_presence_paused",
                "muted"
            ]
        );
    }

    /// A fresh install has nothing to carry, so no frontend gets a pref it never set.
    #[tokio::test]
    async fn an_empty_database_seeds_nothing() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool, None).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM frontend_prefs")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }
}

#[cfg(test)]
mod album_identity_tests {
    use super::*;

    const SUBSONIC_ALBUM_IDS: i64 = 20261006000002;
    const YTMUSIC_NAMED_ALBUMS: i64 = 20261006000003;

    #[tokio::test]
    async fn legacy_hub_ops_are_preserved_without_guessing_an_owner() {
        let pool = migrated_before(20261218000000).await;
        sqlx::raw_sql(
            "INSERT INTO hub_sync_state (user_id, hub_url) VALUES ('a','one'), ('b','two');
            INSERT INTO hub_sync_outbox VALUES (1, 2, 'favorites', '{}', 3);",
        )
        .execute(&pool)
        .await
        .unwrap();
        run_migrations(&pool, None).await.unwrap();
        let live: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM hub_sync_outbox")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(live, 0);
        let archived: String = sqlx::query_scalar(
            "SELECT payload_json FROM hub_sync_unattributed_ops WHERE client_seq = 1",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(archived, "{}");
    }

    /// A pool migrated to just before `version`, to seed with what an older build wrote.
    async fn migrated_before(version: i64) -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        let before = sqlx::migrate::Migrator {
            migrations: std::borrow::Cow::Owned(
                MIGRATOR
                    .iter()
                    .filter(|m| m.version < version)
                    .cloned()
                    .collect(),
            ),
            ..sqlx::migrate::Migrator::DEFAULT
        };
        before.run(&pool).await.unwrap();
        pool
    }

    async fn rows(pool: &SqlitePool, sql: &str) -> Vec<(String, String)> {
        sqlx::query_as(sql).fetch_all(pool).await.unwrap()
    }

    /// Each signed id becomes the server's album id, and two rows that meet on one merge into the synced row.
    #[tokio::test]
    async fn subsonic_album_ids_lose_their_signed_cover() {
        let pool = migrated_before(SUBSONIC_ALBUM_IDS).await;
        sqlx::raw_sql(
            "INSERT INTO servers (id, name, url, service, updated_at) VALUES \
               ('nav', 'n', '', 'Custom', 0), ('sub', 's', '', 'Subsonic', 0), ('jf', 'j', '', 'Jellyfin', 0); \
             INSERT INTO albums (source, source_album_id, title, artist, derived) VALUES \
               ('nav', 'custom:al-1:urlhex_bb', 'From a playlist', 'Ada', 1), \
               ('nav', 'custom:al-1:urlhex_aa', 'One', 'Ada', 0), \
               ('nav', 'custom:al-2:urlhex_cc', 'Two', 'Ada', 0), \
               ('sub', 'subsonic:al-1:none', 'Other server', 'Bo', 0), \
               ('jf', 'custom:al-9:urlhex_ee', 'Not Subsonic', 'Cy', 0); \
             INSERT INTO tracks (source, track_key, source_album_id) VALUES \
               ('nav', 't1', 'custom:al-1:urlhex_aa'), \
               ('nav', 't2', 'custom:al-1:urlhex_bb'), \
               ('nav', 't3', 'custom:al-2:urlhex_cc'), \
               ('nav', 't4', 'custom:al-3:urlhex_dd'), \
               ('sub', 't5', 'subsonic:al-1:none'), \
               ('jf', 't6', 'custom:al-9:urlhex_ee'); \
             INSERT INTO queue_tracks (source, position, track_key, service, source_album_id, title, artist, album, khz, bitrate) VALUES \
               ('nav', 0, 't3', 'Custom', 'custom:al-2:urlhex_ff', 'a', 'Ada', 'Two', 0, 0);",
        )
        .execute(&pool)
        .await
        .unwrap();

        run_migrations(&pool, None).await.unwrap();

        assert_eq!(
            rows(
                &pool,
                "SELECT source_album_id, title FROM albums ORDER BY source, source_album_id"
            )
            .await,
            [
                ("custom:al-9:urlhex_ee".into(), "Not Subsonic".into()),
                ("custom:al-1".into(), "One".into()),
                ("custom:al-2".into(), "Two".into()),
                ("subsonic:al-1".into(), "Other server".into()),
            ]
        );
        assert_eq!(
            rows(
                &pool,
                "SELECT track_key, source_album_id FROM tracks ORDER BY track_key"
            )
            .await,
            [
                ("t1".into(), "custom:al-1".into()),
                ("t2".into(), "custom:al-1".into()),
                ("t3".into(), "custom:al-2".into()),
                ("t4".into(), "custom:al-3".into()),
                ("t5".into(), "subsonic:al-1".into()),
                ("t6".into(), "custom:al-9:urlhex_ee".into()),
            ]
        );
        assert_eq!(
            rows(&pool, "SELECT track_key, source_album_id FROM queue_tracks").await,
            [("t3".into(), "custom:al-2".into())]
        );
    }

    /// What 20261019000004 cleans after the signed ids are gone: song-id albums, signed covers, origins and photos.
    #[tokio::test]
    async fn subsonic_migration_cleans_what_the_signed_ids_left_behind() {
        let pool = migrated_before(SUBSONIC_ALBUM_IDS).await;
        let signed = "urlhex_68747470733a2f2f6e2f726573742f676574436f7665724172742e766965773f753d7826743d7926733d7a26763d312e31362e3126633d6b6f70757a26663d6a736f6e2669643d616c2d372673697a653d353132";
        sqlx::raw_sql(&format!(
            "INSERT INTO servers (id, name, url, service, updated_at) VALUES \
               ('nav', 'n', '', 'Custom', 0), ('air', 'a', '', 'Subsonic', 0); \
             INSERT INTO albums (source, source_album_id, title, artist, derived, cover_path, manual_cover) VALUES \
               ('nav', 'custom:s9:urlhex_11', 'From a radio', 'Ada', 1, NULL, 0), \
               ('air', 'subsonic:12:none', 'Real', 'Bo', 0, NULL, 0), \
               ('nav', 'custom:al-5:urlhex_a1', 'Five', 'Ada', 1, NULL, 0), \
               ('nav', 'custom:al-5:urlhex_a2', 'Five', 'Ada', 0, NULL, 0), \
               ('nav', 'custom:al-7:urlhex_b1', 'Seven', 'Ada', 0, '{signed}', 0), \
               ('nav', 'custom:al-8:urlhex_c1', 'Eight', 'Ada', 0, 'custom:al-8:{signed}', 0); \
             INSERT INTO tracks (source, track_key, source_album_id) VALUES \
               ('nav', 's9', 'custom:s9:urlhex_11'), \
               ('air', '12', 'subsonic:12:none'), \
               ('nav', 't5', 'custom:al-5:urlhex_a1'), \
               ('nav', 't7', 'custom:al-7:urlhex_b1'); \
             INSERT INTO queue_state (source, origin) VALUES ('nav', '{{\"kind\":\"album\",\"id\":\"custom:al-5:urlhex_a1\"}}'); \
             INSERT INTO artist_images (source, artist_key, kind, image_ref) VALUES \
               ('nav', 'k', 'server', 'https://n/rest/getCoverArt.view?u=x&id=ar-3&size=512');"
        ))
        .execute(&pool)
        .await
        .unwrap();

        run_migrations(&pool, None).await.unwrap();

        assert_eq!(
            rows(
                &pool,
                "SELECT source_album_id, COALESCE(cover_path, '') FROM albums ORDER BY source, source_album_id"
            )
            .await,
            [
                ("subsonic:12".into(), String::new()),
                ("custom:al-5".into(), String::new()),
                ("custom:al-7".into(), "custom:al-7".into()),
                ("custom:al-8".into(), "custom:al-7".into()),
            ],
            "the song-id album goes, a synced album sharing a song's id stays"
        );
        assert_eq!(
            rows(
                &pool,
                "SELECT track_key, source_album_id FROM tracks ORDER BY track_key"
            )
            .await,
            [
                ("12".into(), "subsonic:12".into()),
                ("s9".into(), String::new()),
                ("t5".into(), "custom:al-5".into()),
                ("t7".into(), "custom:al-7".into()),
            ]
        );
        assert_eq!(
            rows(
                &pool,
                "SELECT source, json_extract(origin, '$.id') FROM queue_state"
            )
            .await,
            [("nav".into(), "custom:al-5".into())]
        );
        assert_eq!(
            rows(&pool, "SELECT artist_key, image_ref FROM artist_images").await,
            [("k".into(), "custom:ar-3".into())]
        );
    }

    /// An album minted from a row's names goes and its tracks keep none; a linked release stays.
    #[tokio::test]
    async fn youtube_albums_minted_from_names_are_dropped() {
        let pool = migrated_before(YTMUSIC_NAMED_ALBUMS).await;
        sqlx::raw_sql(
            "INSERT INTO servers (id, name, url, service, updated_at) VALUES \
               ('yt', 'y', '', 'YtMusic', 0), ('jf', 'j', '', 'Jellyfin', 0); \
             INSERT INTO albums (source, source_album_id, title, artist, derived) VALUES \
               ('yt', 'ytmusic:album:MPREb_one', 'Hits', 'Ada', 1), \
               ('yt', 'ytmusic:album:68697473', 'Hits', 'Ada', 1), \
               ('yt', 'ytmusic:album:singles', 'Singles', 'Bo', 1), \
               ('jf', 'ytmusic:album:6a66', 'Kept', 'Cy', 0); \
             INSERT INTO tracks (source, track_key, source_album_id) VALUES \
               ('yt', 'v1', 'ytmusic:album:MPREb_one'), \
               ('yt', 'v2', 'ytmusic:album:68697473'), \
               ('yt', 'v3', 'ytmusic:album:singles'), \
               ('jf', 'j1', 'ytmusic:album:6a66'); \
             INSERT INTO queue_tracks (source, position, track_key, service, source_album_id, title, artist, album, khz, bitrate) VALUES \
               ('yt', 0, 'v1', 'YtMusic', 'ytmusic:album:MPREb_one', 'a', 'Ada', 'Hits', 0, 0), \
               ('yt', 1, 'v3', 'YtMusic', 'ytmusic:album:singles', 'b', 'Bo', '', 0, 0);",
        )
        .execute(&pool)
        .await
        .unwrap();

        run_migrations(&pool, None).await.unwrap();

        assert_eq!(
            rows(
                &pool,
                "SELECT source, source_album_id FROM albums ORDER BY source, source_album_id"
            )
            .await,
            [
                ("jf".into(), "ytmusic:album:6a66".into()),
                ("yt".into(), "ytmusic:album:MPREb_one".into()),
            ]
        );
        assert_eq!(
            rows(
                &pool,
                "SELECT track_key, source_album_id FROM tracks ORDER BY track_key"
            )
            .await,
            [
                ("j1".into(), "ytmusic:album:6a66".into()),
                ("v1".into(), "ytmusic:album:MPREb_one".into()),
                ("v2".into(), String::new()),
                ("v3".into(), String::new()),
            ]
        );
        assert_eq!(
            rows(
                &pool,
                "SELECT track_key, source_album_id FROM queue_tracks ORDER BY position"
            )
            .await,
            [
                ("v1".into(), "ytmusic:album:MPREb_one".into()),
                ("v3".into(), String::new()),
            ]
        );
    }

    /// A file a scan already keeps is never read again, so its disc folder has to number it here.
    #[tokio::test]
    async fn an_untagged_file_in_a_disc_folder_takes_its_disc() {
        let pool = migrated_before(DISC_FOLDER_FILL_AFTER).await;
        sqlx::raw_sql(
            "INSERT INTO tracks (rowid_pk, source, track_key, path, service, disc_number) VALUES \
               (1, 'local', '/m/Live/CD1 - Live/01.flac', '/m/Live/CD1 - Live/01.flac', NULL, NULL), \
               (2, 'local', '/m/Live/Disc 2 of 2/01.flac', '/m/Live/Disc 2 of 2/01.flac', NULL, 3), \
               (3, 'local', '/m/Live/01.flac', '/m/Live/01.flac', NULL, NULL), \
               (4, 'jf', 'item-1', NULL, 'Jellyfin', NULL);",
        )
        .execute(&pool)
        .await
        .unwrap();
        let discs = |pool: SqlitePool| async move {
            sqlx::query_as::<_, (i64, Option<i64>)>(
                "SELECT rowid_pk, disc_number FROM tracks ORDER BY rowid_pk",
            )
            .fetch_all(&pool)
            .await
            .unwrap()
        };
        let expected = vec![(1, Some(1)), (2, Some(3)), (3, None), (4, None)];

        run_migrations(&pool, None).await.unwrap();
        assert_eq!(discs(pool.clone()).await, expected);
        fill_disc_folders(&pool).await.unwrap();
        assert_eq!(discs(pool).await, expected);
    }

    /// The state fill replays when the drop after it never landed; a file edited since the first run must come through it untouched.
    #[tokio::test]
    async fn a_replayed_state_fill_leaves_an_edited_settings_file_as_it_is() {
        let pool = migrated_before(20260930000006).await;
        sqlx::raw_sql(
            r#"INSERT INTO app_config (id, json) VALUES (1, '{"theme":"dark","volume":0.3,"crossfade_seconds":4}');"#,
        )
        .execute(&pool)
        .await
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        fill_state(&pool, Some(&path)).await.unwrap();
        let first = std::fs::read_to_string(&path).unwrap();
        assert!(first.contains("theme = \"dark\""), "{first}");

        // A hand edit, and a value this build cannot use, which the merged settings replace with the blob's.
        let edited = format!(
            "# kept by hand\n{}",
            first
                .replace("\"dark\"", "\"nord\"")
                .replace("crossfade_seconds = 4", "crossfade_seconds = \"soon\"")
        );
        assert!(edited.contains("\"soon\""), "{edited}");
        std::fs::write(&path, &edited).unwrap();
        fill_state(&pool, Some(&path)).await.unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    }

    fn snapshots(dir: &Path) -> usize {
        std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.contains(".pre-") && name.ends_with(".bak")
            })
            .count()
    }

    /// Every boot reads what is pending; one with nothing to apply must stop there.
    #[tokio::test]
    async fn a_boot_with_nothing_pending_runs_no_fill_and_copies_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kopuz.db");
        let pool = super::super::open_pool(&path).await.unwrap();
        run_migrations(&pool, None).await.unwrap();

        let pending = Pending::read(&pool).await.unwrap();
        assert!(pending.is_empty());
        assert_eq!(Fill::due(&pending).count(), 0);
        snapshot_if_pending(&pool, &path, &pending).await;
        assert_eq!(snapshots(dir.path()), 0);
    }

    #[tokio::test]
    async fn a_pending_migration_is_snapshotted_and_only_its_fill_is_due() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kopuz.db");
        let pool = super::super::open_pool(&path).await.unwrap();
        sqlx::migrate::Migrator {
            migrations: std::borrow::Cow::Owned(
                MIGRATOR
                    .iter()
                    .filter(|m| m.version < DISC_FOLDER_FILL_AFTER)
                    .cloned()
                    .collect(),
            ),
            ..sqlx::migrate::Migrator::DEFAULT
        }
        .run(&pool)
        .await
        .unwrap();

        let pending = Pending::read(&pool).await.unwrap();
        assert!(!pending.is_empty());
        let due: Vec<Fill> = Fill::due(&pending).collect();
        assert!(matches!(due.as_slice(), [Fill::DiscFolders]));
        snapshot_if_pending(&pool, &path, &pending).await;
        assert_eq!(snapshots(dir.path()), 1);
    }
}

#[cfg(test)]
mod last_played_tests {
    use sqlx::SqlitePool;

    /// Only a play still in its source's recent history is dated, from the upgrade; every other count stays undated.
    #[tokio::test]
    async fn a_recent_play_is_stamped_at_the_upgrade_and_an_older_one_stays_undated() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        super::run_migrations(&pool, None).await.unwrap();
        for sql in [
            "ALTER TABLE listen_counts DROP COLUMN last_played_at",
            "DELETE FROM _sqlx_migrations WHERE version = 20261021000000",
            "INSERT INTO listen_counts (source, track_key, count) VALUES \
               ('local', '/recent.flac', 3), ('local', '/old.flac', 7), ('srv', '/recent.flac', 2)",
            "INSERT INTO recently_played (source, track_key, played_at) VALUES ('local', '/recent.flac', 1)",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        let before: i64 = sqlx::query_scalar("SELECT unixepoch()")
            .fetch_one(&pool)
            .await
            .unwrap();

        super::run_migrations(&pool, None).await.unwrap();

        let rows: Vec<(String, String, i64, Option<i64>)> = sqlx::query_as(
            "SELECT source, track_key, count, last_played_at FROM listen_counts \
              ORDER BY source, track_key",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        let [old, recent, elsewhere] = rows.as_slice() else {
            panic!("three counts: {rows:?}");
        };
        assert_eq!((old.1.as_str(), old.2, old.3), ("/old.flac", 7, None));
        assert_eq!((recent.1.as_str(), recent.2), ("/recent.flac", 3));
        assert!(recent.3.is_some_and(|at| at >= before), "{recent:?}");
        assert_eq!(
            (elsewhere.0.as_str(), elsewhere.3),
            ("srv", None),
            "the recent history is per source"
        );
    }

    #[tokio::test]
    async fn audit_fixes_migration_backfills_offline_sources_and_drops_unused_view() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("upgrade.db");
        let pool = super::super::open_pool(&path).await.unwrap();
        // Run all migrations prior to 20261225000000.
        sqlx::migrate::Migrator {
            migrations: std::borrow::Cow::Owned(
                super::MIGRATOR
                    .iter()
                    .filter(|m| m.version < 20261225000000)
                    .cloned()
                    .collect(),
            ),
            ..sqlx::migrate::Migrator::DEFAULT
        }
        .run(&pool)
        .await
        .unwrap();

        sqlx::raw_sql(
            "INSERT INTO tracks (source, track_key, title, artist, album) VALUES \
               ('srv-a', 'unique-id', 'Unique', 'A', 'Alb'), \
               ('srv-a', 'shared-id', 'Shared A', 'A', 'Alb'), \
               ('srv-b', 'shared-id', 'Shared B', 'B', 'Alb'); \
             INSERT INTO offline_tracks (item_id, path) VALUES \
               ('unique-id', '/dl/u.flac'), \
               ('shared-id', '/dl/s.flac'); \
             INSERT INTO offline_cache (track_key, source, path, size, content_type, cached_at, last_played_at) VALUES \
               ('k1', 'srv-a', '/c/k1.flac', 512, 'audio/flac', 1, 2);",
        )
        .execute(&pool)
        .await
        .unwrap();

        super::run_migrations(&pool, None).await.unwrap();

        // Legacy unscoped offline_tracks rows remain under source = '' so migration avoids
        // scanning tracks and never assigns deletion authority over a legacy file to a
        // different source that happens to share the item_id.
        let rows: Vec<(String, String, String)> =
            sqlx::query_as("SELECT source, item_id, path FROM offline_tracks ORDER BY item_id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(
            rows,
            vec![
                (
                    "".to_string(),
                    "shared-id".to_string(),
                    "/dl/s.flac".to_string()
                ),
                (
                    "".to_string(),
                    "unique-id".to_string(),
                    "/dl/u.flac".to_string()
                ),
            ]
        );

        // Composite PK allows same track_key on two sources in offline_cache.
        sqlx::query(
            "INSERT INTO offline_cache (source, track_key, path, size, content_type, cached_at, last_played_at) \
             VALUES ('srv-b', 'k1', '/c/b-k1.flac', 1024, 'audio/flac', 3, 4)",
        )
        .execute(&pool)
        .await
        .unwrap();
        let cache_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM offline_cache")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(cache_count, 2);

        // Unused view dropped.
        let view_exists: i64 = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'view' AND name = 'artist_cover_albums')",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(view_exists, 0);
    }

    #[tokio::test]
    async fn snapshot_prunes_older_backups_and_skips_shm() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prune.db");
        let pool = super::super::open_pool(&path).await.unwrap();
        super::run_migrations(&pool, None).await.unwrap();

        // Seed 3 older snapshots (including a legacy -shm sidecar).
        for stamp in [100_i64, 200, 300] {
            std::fs::write(super::backup_name(&path, stamp, ""), b"old").unwrap();
            std::fs::write(super::backup_name(&path, stamp, "-shm"), b"shm").unwrap();
        }
        super::prune_old_snapshots(&path, 2);
        assert!(!super::backup_name(&path, 100, "").exists());
        assert!(!super::backup_name(&path, 100, "-shm").exists());
        assert!(super::backup_name(&path, 200, "").exists());
        assert!(super::backup_name(&path, 300, "").exists());
    }
}
