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

mod import;
#[cfg(test)]
#[allow(unused_imports)]
use import::*;
pub use import::{finalize_migration, run_json_import};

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
    super::cfg_store::write_history(&mut tx, &data.downloader_history).await?;
    for (server, paths) in &data.server_folders {
        super::cfg_store::write_server_folders(&mut tx, server, paths).await?;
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

/// Before applying new migrations to an existing DB, copy it (plus WAL sidecars)
/// to `<db>.pre-<applied_version>.bak` so a downgrade can restore it. Best-effort; nothing pending, nothing copied.
pub(super) fn snapshot_if_pending(path: &Path, pending: &Pending) {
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
    for ext in ["", "-wal", "-shm"] {
        let src = with_ext(path, ext);
        if src.exists() {
            let dst = backup_name(path, stamp, ext);
            if let Err(e) = std::fs::copy(&src, &dst) {
                tracing::warn!(error = %e, src = %src.display(), "db: pre-migration snapshot failed");
            }
        }
    }
    tracing::info!(
        applied = stamp,
        "db: snapshotted before applying pending migrations"
    );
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
mod tests;
