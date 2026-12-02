//! Database migrations, both senses:
//! 1. the sqlx **schema migrator** ([`run_migrations`]) that applies
//!    `migrations/*.sql`, with a line-ending-tolerant checksum reconciler and a
//!    pre-migration [`snapshot_if_pending`] backup; and
//! 2. the one-shot **legacy `*.json` → SQLite importer** ([`run_json_import`],
//!    issue #347).

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;
use sqlx::SqlitePool;

use super::with_ext;
use crate::DbError;
use reader::models::Track;

mod json_import;

pub(super) use json_import::{finalize_migration, run_json_import};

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

fn service_str(s: config::MusicService) -> &'static str {
    match s {
        config::MusicService::Jellyfin => "Jellyfin",
        config::MusicService::Subsonic => "Subsonic",
        config::MusicService::Custom => "Custom",
        config::MusicService::YtMusic => "YtMusic",
        config::MusicService::SoundCloud => "SoundCloud",
        config::MusicService::AppleMusic => "AppleMusic",
        config::MusicService::Spotify => "Spotify",
        config::MusicService::Nextcloud => "Nextcloud",
        config::MusicService::Clippsly => "Clippsly",
        config::MusicService::Smb => "Smb",
        config::MusicService::AudioCd => "AudioCd",
        config::MusicService::Plugin => "Plugin",
    }
}

async fn count(pool: &SqlitePool, sql: &str) -> usize {
    sqlx::query_scalar::<_, i64>(sql)
        .fetch_one(pool)
        .await
        .unwrap_or(0)
        .max(0) as usize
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
    use reader::models::TrackId;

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
            "DROP VIEW artist_cover_albums",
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
            "ALTER TABLE listen_counts DROP COLUMN last_played_at",
            "DROP TABLE offline_cache",
            "DROP TABLE plugin_store",
            "DROP TABLE listen_events",
            "DROP TABLE server_track_stats",
            "DROP TABLE hub_sync_state",
            "DROP TABLE hub_sync_outbox",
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
        snapshot_if_pending(&path, &pending);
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
        snapshot_if_pending(&path, &pending);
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
}
