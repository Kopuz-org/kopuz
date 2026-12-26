//! SQLite persistence for configuration and library models through [`Storage`].

use std::sync::Arc;

mod backend;
pub mod legacy;

pub use backend::{QueuedScrobbleRow, ScrobbleService};

/// What a one-shot legacy-JSON import did. `ran == false` means it was skipped
/// (already migrated, or no legacy JSON present); the counts are then all zero.
#[derive(Debug, Default, Clone)]
pub struct ImportReport {
    pub ran: bool,
    pub tracks: usize,
    pub albums: usize,
    pub playlists: usize,
    pub favorites: usize,
    pub servers: usize,
}

pub use config::Source;

/// The `kv` kind a remembered "this artist has no photo" is filed under, named by [`artist_miss_name`].
pub const ARTIST_PHOTO_MISS_KIND: &str = "artist_photo_miss";

/// The `kv` name of one artist's remembered miss: its identity, source first so a source's can be purged.
pub fn artist_miss_name(source: &Source, artist_key: &str) -> String {
    format!("{}\u{1f}{artist_key}", source.as_str())
}

/// The configured sources as their tables hold them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoredSources {
    pub active: Source,
    /// The active server with its credentials, when a server is active.
    pub server: Option<config::MusicServer>,
    pub servers: Vec<config::SavedServer>,
    /// Library roots per server id; no entry means the backend auto-detects.
    pub folders: std::collections::HashMap<String, Vec<String>>,
    /// `None` until one is stored.
    pub device_id: Option<String>,
}

/// A window into a list query (for virtual-scrolled big lists).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub offset: u32,
    pub limit: u32,
}

/// The stored queue: its rows, their shuffled order, and where playback stood.
#[derive(Clone, Debug, Default)]
pub struct QueueSnapshot {
    pub version: u8,
    pub queue: Vec<reader::Track>,
    pub current_queue_index: usize,
    pub progress_secs: u64,
    pub shuffle_order: Vec<usize>,
    pub shuffle_enabled: bool,
    /// Opaque; only the source that issued it reads it.
    pub radio_cursor: Option<String>,
    /// What the queue was built from, opaque here: the daemon encodes and decodes it.
    pub origin: Option<String>,
    /// Each radio row's station record by the row's track key, opaque here like `origin`.
    pub stations: std::collections::BTreeMap<String, String>,
}

/// What the lyrics cache holds for a key: the words, or a miss and when it was recorded.
#[derive(Clone, Debug, PartialEq)]
pub enum CachedLyrics {
    Found(utils::lyrics::Lyrics),
    Missing { at: i64 },
}

/// Sort order for a track listing — maps to an indexed `ORDER BY`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TrackSort {
    /// Artist → album → disc → track (the natural library order).
    #[default]
    ArtistAlbum,
    Title,
    Artist,
    Album,
    /// Most-recently-added first (insertion order).
    DateAdded,
    /// Most-played first (`play_counts` join), ties by title.
    PlayCount,
    /// Disc → track → title: the order an album plays in.
    TrackNumber,
    /// The favorites' own order, newest like first; tracks that are not favorites come last.
    Liked,
    /// Stacked user criteria (library sort control): the first field decides,
    /// the rest break ties. Empty falls back to [`TrackSort::ArtistAlbum`].
    Fields(Vec<config::SortCriterion<config::TrackSortField>>),
}

/// What a windowed track listing selects, all of it in SQL so only the page is materialized.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackFilter {
    pub source: Source,
    pub sort: TrackSort,
    pub search: String,
    /// Only the tracks of this album (`source_album_id`).
    pub album: Option<String>,
    /// Only the tracks on albums of this genre.
    pub genre: Option<String>,
    /// Restrict to favorites (`Some(true)`) or non-favorites (`Some(false)`).
    /// Matched against the local favorites mirror, which every source keeps
    /// under its own `source.as_str()` key.
    pub favorite: Option<bool>,
    /// Restrict to tracks with a downloaded copy (`Some(true)`) or without one (`Some(false)`).
    pub downloaded: Option<bool>,
    /// Restrict to tracks with a downloaded or a cached copy (`Some(true)`), or with neither (`Some(false)`).
    pub offline: Option<bool>,
    /// Inclusive bounds on the year of the track's album; a track whose album has no year matches neither.
    pub year_from: Option<u16>,
    pub year_to: Option<u16>,
    /// Flip every term of `sort`, so the listing runs in exactly the opposite order.
    pub reverse: bool,
}

impl TrackFilter {
    pub fn new(source: Source) -> Self {
        Self {
            source,
            ..Default::default()
        }
    }
}

/// A window of a listing, with how many rows the whole filtered set holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing<T> {
    pub total: u32,
    pub rows: Vec<T>,
}

/// What an album listing selects; filter and order run in SQL, so `total` counts the filtered set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlbumQuery {
    pub source: Source,
    /// Case-insensitive (ASCII) match on the title or the billed artist's text.
    pub search: String,
    pub genre: Option<String>,
    /// Inclusive bounds; an album with no year matches neither.
    pub year_from: Option<u16>,
    pub year_to: Option<u16>,
    /// Only albums billed to this artist, by key.
    pub artist_key: Option<String>,
    /// Only these albums, by source album id; an empty list matches none.
    pub ids: Option<Vec<String>>,
    /// Only those with a downloaded track (`Some(true)`), or only those with none.
    pub downloaded: Option<bool>,
    /// Only those with a downloaded or cached track (`Some(true)`), or only those with neither.
    pub offline: Option<bool>,
    /// The first criterion decides, the rest break ties; artist then title settle what is left.
    pub sort: Vec<config::SortCriterion<config::AlbumSortField>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArtistQuery {
    pub source: Source,
    /// Case-insensitive (ASCII) match on the artist's name.
    pub search: String,
    /// Only those with a downloaded track (`Some(true)`), or only those with none.
    pub downloaded: Option<bool>,
    /// Only those with a downloaded or cached track (`Some(true)`), or only those with neither.
    pub offline: Option<bool>,
    /// The first criterion decides, the rest break ties; name then key settle what is left.
    pub sort: Vec<config::SortCriterion<config::ArtistSortField>>,
}

/// Errors surfaced by the storage layer.
#[derive(Debug, Clone)]
pub enum DbError {
    Backend(String),
    Serde(String),
    Io(String),
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbError::Backend(e) => write!(f, "db backend: {e}"),
            DbError::Serde(e) => write!(f, "db serde: {e}"),
            DbError::Io(e) => write!(f, "db io: {e}"),
        }
    }
}

impl std::error::Error for DbError {}

impl From<serde_json::Error> for DbError {
    fn from(e: serde_json::Error) -> Self {
        DbError::Serde(e.to_string())
    }
}

impl From<sqlx::Error> for DbError {
    fn from(e: sqlx::Error) -> Self {
        DbError::Backend(e.to_string())
    }
}

impl From<sqlx::migrate::MigrateError> for DbError {
    fn from(e: sqlx::migrate::MigrateError) -> Self {
        DbError::Backend(e.to_string())
    }
}

/// One artist row of a source and the tracks credited to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtistRow {
    /// What the artist is opened by: the id its source issued, else one minted when the row was filed.
    pub key: String,
    /// The id the source issued for this artist; an artist it issued none for is known by its row alone.
    pub source_id: Option<String>,
    pub name: String,
    pub tracks: u32,
    /// The albums billed to this artist.
    pub albums: u32,
}

/// The most one plugin-stored value may hold.
pub const MAX_PLUGIN_VALUE_BYTES: usize = 64 * 1024;

/// The most one plugin's store may hold, keys and values.
pub const MAX_PLUGIN_STORE_BYTES: usize = 16 * 1024 * 1024;

/// One track kept from its own stream for offline listening; a download is an `offline_tracks` row instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedTrackRow {
    /// The item id, as `offline_tracks` keys a download.
    pub track_key: String,
    /// The source it was streamed from.
    pub source: String,
    pub path: String,
    pub size: u64,
    pub content_type: String,
    /// Unix seconds.
    pub cached_at: i64,
    /// Unix seconds; eviction goes oldest first.
    pub last_played_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListeningRows {
    pub plays: u32,
    pub seconds: u64,
    pub tracks: Vec<TrackPlays>,
    pub artists: Vec<NamePlays>,
    pub albums: Vec<NamePlays>,
    pub days: Vec<DayPlays>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrackPlays {
    pub key: String,
    pub title: String,
    pub artist: String,
    pub plays: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamePlays {
    pub name: String,
    pub detail: String,
    pub plays: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DayPlays {
    pub day: i64,
    pub plays: u32,
}

/// One track's play count, and when it was last played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayRecord {
    pub track_key: String,
    pub count: u64,
    /// Unix seconds; `None` for a play counted before times were kept that had already left the recent history, so long ago.
    pub last_played_at: Option<i64>,
}

/// A counted listen, with the track as it was played.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listen {
    pub track_key: String,
    pub title: String,
    pub artist: String,
    pub artist_key: Option<String>,
    pub album: String,
    pub album_artist: String,
    pub album_id: String,
    pub duration_ms: u64,
}

/// One ranked track, artist or album of a recap.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecapEntry {
    /// The track key, artist key or album id; `None` where the listens named none.
    pub key: Option<String>,
    pub title: String,
    /// The artist of a track or album; empty for an artist.
    pub subtitle: String,
    pub plays: u64,
    pub listened_ms: u64,
    /// The source partition (`local`, `server:<id>`, etc.) of the winning listen.
    pub source: String,
    /// Optional stored fallback label (e.g. from E2EE sync when the server isn't configured locally).
    pub source_label: String,
}

/// What the busiest stretch of a recap is measured in, on the listener's local clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecapBucket {
    /// An hour of the day, whatever the date.
    Hour,
    Day,
    Month,
}

/// The listens a recap reads: `since` (unbounded when `None`) up to before `until`, in Unix seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecapWindow {
    pub since: Option<i64>,
    pub until: i64,
    pub bucket: RecapBucket,
}

/// The busiest bucket of a recap, in local time; the fields finer than the bucket are any listen's in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecapPeak {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub plays: u64,
}

/// A source's listens over one window, summed up.
/// One time bucket in the Recap activity timeline.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecapPoint {
    pub label: String,
    pub plays: u64,
    pub listened_ms: u64,
}

/// Per-source share inside a unified Recap.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecapSourceShare {
    pub source: String,
    pub source_label: String,
    pub plays: u64,
    pub listened_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListeningRecap {
    pub listened_ms: u64,
    pub plays: u64,
    pub tracks: u64,
    pub artists: u64,
    pub albums: u64,
    pub top_tracks: Vec<RecapEntry>,
    pub top_artists: Vec<RecapEntry>,
    pub top_albums: Vec<RecapEntry>,
    pub peak: Option<RecapPeak>,
    /// Local days in a row with a listen, inside the window.
    pub longest_streak_days: u32,
    /// Distinct calendar days with at least one listen inside the window.
    pub active_days: u32,
    /// Plays per hour of day (24 entries, 00..=23).
    pub by_hour: Vec<u64>,
    /// Plays per weekday (7 entries, Monday=0..=Sunday=6).
    pub by_weekday: Vec<u64>,
    /// Chronological activity buckets (hour / day / month) inside the window.
    pub timeline: Vec<RecapPoint>,
    /// Plays and duration grouped by music source, descending by plays.
    pub by_source: Vec<RecapSourceShare>,
}

/// One persisted listen row (used for unified listening logs and E2EE Kopuzer sync).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListenRow {
    pub id: i64,
    pub source: String,
    pub track_key: String,
    pub played_at: i64,
    pub utc_offset: i64,
    pub duration_ms: u64,
    pub title: String,
    pub artist: String,
    pub artist_key: Option<String>,
    pub album: String,
    pub album_artist: String,
    pub album_id: String,
    pub origin: String,
    pub source_label: String,
    pub undated: bool,
}

/// One pending E2EE sync operation queued locally before pushing to Kopuzer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubOutboxOp {
    pub client_seq: u64,
    pub hlc_ms: i64,
    pub namespace: String,
    pub payload_json: String,
    pub key_fingerprint: String,
}

/// Sync cursor persisted per `(user_id, hub_url)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HubSyncCursor {
    pub last_server_seq: u64,
    pub next_client_seq: u64,
    pub last_synced_at: i64,
}

/// What a source's server reports for one track and the signed-in account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerTrackStats {
    pub track_key: String,
    /// The server's plays, kopuz's own scrobbles included.
    pub play_count: Option<u32>,
    /// Unix seconds.
    pub last_played_at: Option<i64>,
    /// 1 to 5 stars.
    pub rating: Option<u8>,
}

/// Per-artist images: `(overrides, photos)`. `overrides` are user-set custom
/// photos (always a local path, highest priority); `photos` are the synced photo
/// per artist as a uniform [`reader::ArtistImageRef`] (a server URL or a local
/// path — server wins when both exist). Both keyed by the artist's identity,
/// `(source, artist key)`.
pub type ArtistImages = (
    std::collections::HashMap<(String, String), std::path::PathBuf>,
    std::collections::HashMap<(String, String), reader::ArtistImageRef>,
);

/// The read side of the persistence API — every query, no mutation. Carried as
/// a supertrait of [`Storage`], so any `dyn Storage` is also a `dyn ReadStore`.
#[async_trait::async_trait]
pub trait ReadStore: Send + Sync {
    /// Whether the app_state row exists, which with no settings file either means the app was never configured.
    async fn has_app_state(&self) -> Result<bool, DbError>;

    /// One window of a track listing (sorted + filtered in SQL — only this slice
    /// is materialized).
    async fn tracks_page(
        &self,
        filter: &TrackFilter,
        page: Page,
    ) -> Result<Vec<reader::Track>, DbError>;

    /// Total rows a `tracks_page` filter matches (for the scroll spacer).
    async fn tracks_count(&self, filter: &TrackFilter) -> Result<u32, DbError>;

    /// One album's tracks, disc/track-ordered.
    async fn album_tracks(
        &self,
        source: &Source,
        album_id: &str,
    ) -> Result<Vec<reader::Track>, DbError>;

    /// One artist's tracks, album/disc/track-ordered.
    async fn artist_tracks(
        &self,
        source: &Source,
        artist: &str,
        limit: Option<u32>,
    ) -> Result<Vec<reader::Track>, DbError>;

    /// One artist of `source`, or `None` when it has no such row.
    async fn artist(&self, source: &Source, artist: &str) -> Result<Option<ArtistRow>, DbError>;

    /// The keys of `source`'s linked artists still wearing a credit's text, whose name the source has not given yet.
    async fn artist_keys_unnamed_by_source(
        &self,
        source: &Source,
    ) -> Result<std::collections::HashSet<String>, DbError>;

    /// The key of each of `source`'s linked artists, by the id the source issued.
    async fn linked_artist_keys(
        &self,
        source: &Source,
    ) -> Result<std::collections::HashMap<String, String>, DbError>;

    /// The key of each of `source`'s unlinked artists, by folded name.
    async fn unlinked_artist_keys(
        &self,
        source: &Source,
    ) -> Result<std::collections::HashMap<String, String>, DbError>;

    /// Tracks whose album has this genre, artist/album-ordered.
    async fn genre_tracks(
        &self,
        source: &Source,
        genre: &str,
    ) -> Result<Vec<reader::Track>, DbError>;

    /// Local tracks under a directory (path-prefix match), path-ordered.
    async fn folder_tracks(
        &self,
        source: &Source,
        prefix: &str,
    ) -> Result<Vec<reader::Track>, DbError>;

    /// This source's recently-played track keys, newest first (capped).
    async fn recently_played(&self, source: &Source, limit: u32) -> Result<Vec<String>, DbError>;

    async fn listening(
        &self,
        source: &Source,
        since: Option<i64>,
    ) -> Result<ListeningRows, DbError>;

    async fn artist_keys_by_name(
        &self,
        source: &Source,
    ) -> Result<std::collections::HashMap<String, String>, DbError>;

    /// One representative (first-inserted) track per artist, artist A→Z — for
    /// artist tiles that need a cover without pulling the whole source.
    async fn artist_sample_tracks(
        &self,
        source: &Source,
        limit: u32,
    ) -> Result<Vec<reader::Track>, DbError>;

    /// The genre with the highest summed play count for a source, if any.
    async fn top_genre(&self, source: &Source) -> Result<Option<String>, DbError>;

    /// Every track of a source — ONLY for full-text search, which needs the
    /// corpus because its Unicode-aware matching can't be expressed as SQLite
    /// `LIKE` (ASCII-only case folding). Runs on demand when a query is typed,
    /// never on page mount. Nothing else may pull a whole source.
    async fn search_corpus(&self, source: &Source) -> Result<Vec<reader::Track>, DbError>;

    /// Resolve tracks by `track_key`, preserving the input order (recents,
    /// playlist membership). Missing keys are skipped.
    async fn tracks_by_keys(
        &self,
        source: &Source,
        keys: &[String],
    ) -> Result<Vec<reader::Track>, DbError>;

    /// Every artist a track of the source credits, A→Z.
    async fn artists(&self, source: &Source) -> Result<Vec<ArtistRow>, DbError>;

    /// One window of the artists a track of the source credits, filtered and sorted in SQL.
    async fn artists_page(
        &self,
        query: &ArtistQuery,
        page: Page,
    ) -> Result<Listing<ArtistRow>, DbError>;

    /// Every name `query` selects, in its order, for the jump rail's letter offsets.
    async fn artist_sort_names(&self, query: &ArtistQuery) -> Result<Vec<String>, DbError>;

    /// What each artist renders without a photo: its first covered album, else its first credited track's cover.
    async fn artist_fallback_covers(
        &self,
        source: &Source,
    ) -> Result<std::collections::HashMap<String, reader::CoverRef>, DbError>;

    /// One artist's entry of [`ReadStore::artist_fallback_covers`].
    async fn artist_fallback_cover(
        &self,
        source: &Source,
        artist: &str,
    ) -> Result<Option<reader::CoverRef>, DbError>;

    /// Distinct non-empty album genres for a source, A→Z.
    async fn genres(&self, source: &Source) -> Result<Vec<String>, DbError>;

    /// One album by id.
    async fn album(
        &self,
        source: &Source,
        album_id: &str,
    ) -> Result<Option<reader::Album>, DbError>;

    /// Per-artist images: `(overrides, photos)` — see [`ArtistImages`].
    async fn artist_images(&self) -> Result<ArtistImages, DbError>;

    /// All albums for a source, ordered by artist then title.
    async fn albums(&self, source: &Source) -> Result<Vec<reader::Album>, DbError>;

    /// One window of an album listing, filtered and sorted in SQL.
    async fn albums_page(
        &self,
        query: &AlbumQuery,
        page: Page,
    ) -> Result<Listing<reader::Album>, DbError>;

    /// Every title `query` selects, in its order, for the jump rail's letter offsets.
    async fn album_sort_titles(&self, query: &AlbumQuery) -> Result<Vec<String>, DbError>;

    /// At most `limit` albums for a source, most recently added first, on the
    /// same order as [`TrackSort::DateAdded`]. It is its own query because
    /// [`ReadStore::albums`] sorts alphabetically, an order no amount of
    /// reshuffling in the caller can turn into recency.
    async fn albums_recently_added(
        &self,
        source: &Source,
        limit: u32,
    ) -> Result<Vec<reader::Album>, DbError>;

    /// Recently added albums and the total match count, independent of the requested page.
    async fn albums_recently_added_page(
        &self,
        source: &Source,
        page: Page,
    ) -> Result<(u32, Vec<reader::Album>), DbError>;

    /// The queue `source` was left with, its library rows refreshed from what a sync since wrote.
    async fn load_queue(&self, source: &Source) -> Result<QueueSnapshot, DbError>;

    /// The `PlaylistStore` (the active source's playlists + folders) — the read
    /// side of the playlists UI (`use_playlists`). Writes go through the
    /// playlist-scoped ops, never a whole-store save. Scoped to `source`, the
    /// caller's in-memory active source.
    async fn load_playlists(&self, source: &Source) -> Result<reader::PlaylistStore, DbError>;

    /// One playlist's entries in play order, each with the id its source gave it.
    async fn playlist_entries(
        &self,
        source: &Source,
        pl_id: &str,
    ) -> Result<Vec<reader::PlaylistEntry>, DbError>;

    /// Hydrate one server row (creds included) into the in-memory shape — used
    /// by server switching so stored creds are reused instead of re-prompting.
    async fn load_server(&self, id: &str) -> Result<Option<config::MusicServer>, DbError>;

    /// The active source, every saved server, their library roots and the device id.
    async fn load_sources(&self) -> Result<StoredSources, DbError>;

    /// Every stored integration credential, key to value.
    async fn integration_credentials(
        &self,
    ) -> Result<std::collections::HashMap<String, String>, DbError>;

    /// The volume and mute the engine was left at, or full and unmuted before anything saved them.
    async fn playback_state(&self) -> Result<(f32, bool), DbError>;

    /// Whether Discord presence stays up while playback is paused; `None` until it was toggled.
    async fn discord_presence_paused(&self) -> Result<Option<bool>, DbError>;

    /// What the lyrics cache holds for `cache_key`.
    async fn cached_lyrics(&self, cache_key: &str) -> Result<Option<CachedLyrics>, DbError>;

    /// The value stored under `(cache_key, kind)` in the `kv` table, if any.
    async fn meta_get(&self, cache_key: &str, kind: &str) -> Result<Option<String>, DbError>;

    /// Metadata-cache keys of `kind` written within the last `max_age_secs` —
    /// e.g. the fresh artist-photo misses the fetch loop must not re-search.
    async fn meta_keys_since(&self, kind: &str, max_age_secs: i64) -> Result<Vec<String>, DbError>;

    /// The favorite refs (`track_key`s) for a server (`"local"` for filesystem).
    async fn favorites(&self, server_id: &str) -> Result<Vec<String>, DbError>;

    /// Whether `ref_` is favorited under `server_id`.
    async fn is_favorite(&self, server_id: &str, ref_: &str) -> Result<bool, DbError>;

    /// Pending-like refs (`dirty=1`) not yet pushed to the server.
    async fn dirty_favorites(&self, server_id: &str) -> Result<Vec<String>, DbError>;

    /// Pending-unlike tombstones (`dirty=2`) not yet pushed to the server.
    async fn dirty_unlikes(&self, server_id: &str) -> Result<Vec<String>, DbError>;

    /// The whole offline scrobble backlog, oldest listen first (drain order).
    async fn scrobble_queue_all(&self) -> Result<Vec<QueuedScrobbleRow>, DbError>;

    /// One frontend's stored preferences as `(key, value)`, key-ordered. The values are opaque to the daemon.
    async fn frontend_prefs(&self, frontend: &str) -> Result<Vec<(String, String)>, DbError>;

    /// Every play count, keyed by [`Source::listen_count_key`] over the track's uid.
    async fn listen_counts(&self) -> Result<std::collections::HashMap<String, u64>, DbError>;

    /// Every played track of `source`, most played first.
    async fn play_history(&self, source: &Source) -> Result<Vec<PlayRecord>, DbError>;

    /// `source`'s listens inside `window` (`None` = all sources unified), with `top` entries per ranking.
    async fn listening_recap(
        &self,
        source: Option<&Source>,
        window: RecapWindow,
        top: u32,
    ) -> Result<ListeningRecap, DbError>;

    /// Chronological listening log (`None` = all sources unified), newest first.
    async fn recent_listens(
        &self,
        source: Option<&Source>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<ListenRow>, DbError>;

    /// Local listens with `id > after_id` for E2EE Kopuzer sync.
    async fn listens_since_id(&self, after_id: i64, limit: u32) -> Result<Vec<ListenRow>, DbError>;

    /// `source`'s rated tracks: track key to 1-5 stars.
    async fn server_ratings(
        &self,
        source: &Source,
    ) -> Result<std::collections::HashMap<String, u8>, DbError>;

    /// `server_id`'s favorite refs with the Unix second each was liked.
    async fn favorites_liked_at(&self, server_id: &str) -> Result<Vec<(String, i64)>, DbError>;

    /// The albums of `source` that hold tracks and none with a play count or a recently-played entry.
    async fn unplayed_albums(&self, source: &Source) -> Result<Vec<reader::Album>, DbError>;

    /// Every downloaded copy, item id to file path.
    async fn offline_tracks(&self) -> Result<std::collections::HashMap<String, String>, DbError>;

    /// Every cached copy, least recently played first.
    async fn offline_cache(&self) -> Result<Vec<CachedTrackRow>, DbError>;

    /// The pinned stations' manifests, in pin order.
    async fn pinned_stations(&self) -> Result<Vec<String>, DbError>;

    /// The URL downloader's finished downloads, newest first.
    async fn downloader_history(&self) -> Result<Vec<config::DownloaderHistoryEntry>, DbError>;
}

/// The persistence API: every mutation plus admin/dev ops, layered on top of the
/// read-only [`ReadStore`].
#[async_trait::async_trait]
pub trait Storage: ReadStore {
    /// Create the app_state row if nothing has yet, so an install whose settings were saved never reads as unconfigured.
    async fn ensure_app_state(&self) -> Result<(), DbError>;

    /// Drop every row a source left behind: its library, playlists, favorites, plays and photos.
    async fn purge_source(&self, source: &Source) -> Result<(), DbError>;

    /// Add or rename a saved server and store its options; its credentials are left alone.
    async fn save_server(&self, server: &config::SavedServer) -> Result<(), DbError>;

    /// Store the active server whole: its row, its options and its credentials.
    async fn save_active_server(&self, server: &config::MusicServer) -> Result<(), DbError>;

    /// Forget a server and everything it left behind.
    async fn delete_server(&self, id: &str) -> Result<(), DbError>;

    async fn set_active_source(&self, source: &Source) -> Result<(), DbError>;

    /// Replace a server's library roots; an empty list means auto-detect.
    async fn set_server_folders(&self, id: &str, folders: &[String]) -> Result<(), DbError>;

    async fn set_device_id(&self, device_id: &str) -> Result<(), DbError>;

    /// Store one integration credential; an empty value clears it.
    async fn set_integration_credential(&self, key: &str, value: &str) -> Result<(), DbError>;

    async fn set_integration_credentials(
        &self,
        changes: &[(String, String)],
    ) -> Result<(), DbError>;

    async fn set_playback_state(&self, volume: f32, muted: bool) -> Result<(), DbError>;

    async fn set_discord_presence_paused(&self, paused: bool) -> Result<(), DbError>;

    /// Store one server's credentials on their own, whether or not it is active.
    async fn set_server_credentials(
        &self,
        id: &str,
        access_token: Option<&str>,
        user_id: Option<&str>,
    ) -> Result<(), DbError>;

    /// One-shot import of the legacy `*.json` store at `config_dir` into the DB,
    /// then rename each imported file to `*.json.bak` and drop a sentinel. No-op
    /// if the DB already holds data or the sentinel exists. Idempotent; safe to
    /// call on every launch.
    async fn import_legacy_json(
        &self,
        config_dir: &std::path::Path,
    ) -> Result<ImportReport, DbError>;

    /// Point of no return: rename each imported `X.json` → `X.json.bak` (kept for
    /// downgrade). Call only once every domain reads from the DB. Idempotent;
    /// no-op until a real import has happened. Returns how many files moved.
    async fn finalize_migration(&self, config_dir: &std::path::Path) -> Result<usize, DbError>;

    /// Delete tracks by key for a source. Returns rows removed.
    async fn delete_tracks(&self, source: &Source, keys: &[String]) -> Result<u64, DbError>;

    /// Delete an album and its tracks.
    async fn delete_album(&self, source: &Source, album_id: &str) -> Result<(), DbError>;

    /// After a full sync: drop this source's tracks/albums that were NOT in the
    /// sync (`keep_*` = the synced identities).
    async fn prune_source(
        &self,
        source: &Source,
        keep_track_keys: &[String],
        keep_album_ids: &[String],
    ) -> Result<(), DbError>;

    /// Name the artist `source` issued `id` for as the source's own record does; answers whether the name changed.
    async fn name_artist(&self, source: &Source, id: &str, name: &str) -> Result<bool, DbError>;

    /// Name each `(id, name)` artist of a source's own listing as [`Storage::name_artist`] does; answers how many changed.
    async fn name_artists(
        &self,
        source: &Source,
        named: &[(String, String)],
    ) -> Result<usize, DbError>;

    /// Set (`Some`) or remove (`None`) one artist's image. `kind` is
    /// `"server" | "local" | "custom"`.
    async fn set_artist_image(
        &self,
        source: &Source,
        artist_key: &str,
        kind: &str,
        image_ref: Option<&str>,
    ) -> Result<(), DbError>;

    /// Explicitly set/clear an album's cover and its manual state.
    async fn update_album_cover(
        &self,
        source: &Source,
        album_id: &str,
        cover_path: Option<&str>,
        manual: bool,
    ) -> Result<(), DbError>;

    /// Set an automatically resolved cover unless a manual cover now exists.
    /// Returns whether the album row was updated.
    async fn update_album_cover_if_not_manual(
        &self,
        source: &Source,
        album_id: &str,
        cover_path: &str,
    ) -> Result<bool, DbError>;

    /// Upsert one playlist's metadata (name/cover/image_tag), keeping membership.
    async fn upsert_playlist_meta(
        &self,
        source: &Source,
        pl_id: &str,
        name: &str,
        cover_path: Option<&str>,
        image_tag: Option<&str>,
    ) -> Result<(), DbError>;

    /// Delete one playlist (membership cascades).
    async fn delete_playlist(&self, source: &Source, pl_id: &str) -> Result<(), DbError>;

    /// Replace ONE playlist's membership (creates the playlist row if absent).
    /// For reorders and full rebuilds; prefer the incremental variants below for
    /// single add/remove so a big playlist isn't rewritten wholesale.
    async fn set_playlist_tracks(
        &self,
        source: &Source,
        pl_id: &str,
        entries: &[reader::PlaylistEntry],
    ) -> Result<(), DbError>;

    /// Append refs to one playlist (creating it if absent), skipping any already
    /// present so a track is never duplicated.
    async fn add_playlist_tracks(
        &self,
        source: &Source,
        pl_id: &str,
        refs: &[String],
    ) -> Result<(), DbError>;

    /// Remove every occurrence of each ref from one playlist. No-op for absent
    /// playlists/refs.
    async fn remove_playlist_tracks(
        &self,
        source: &Source,
        pl_id: &str,
        refs: &[String],
    ) -> Result<(), DbError>;

    /// Remove only the entry at `index` in play order; a track listed twice keeps its other copy.
    async fn remove_playlist_entry(
        &self,
        source: &Source,
        pl_id: &str,
        index: usize,
    ) -> Result<(), DbError>;

    /// Streaming upsert of one page of a playlist's entries (creating the playlist
    /// row if absent): each ref is written at `start_position + i` and stamped with
    /// the current walk's `epoch`. On position conflict the ref and epoch are
    /// overwritten — so re-walking in order applies adds, reorders, and (with the
    /// trailing sweep) removals, all without rewriting the whole list up front.
    async fn upsert_playlist_tracks_page(
        &self,
        source: &Source,
        pl_id: &str,
        entries: &[reader::PlaylistEntry],
        start_position: i64,
        epoch: i64,
    ) -> Result<(), DbError>;

    /// End-of-walk sweep: drop one playlist's rows NOT re-stamped with `epoch` —
    /// entries removed remotely, plus the stale tail when the playlist shrank.
    async fn sweep_playlist_tracks(
        &self,
        source: &Source,
        pl_id: &str,
        epoch: i64,
    ) -> Result<(), DbError>;

    /// Create one (local) playlist folder.
    async fn create_folder(&self, id: &str, name: &str) -> Result<(), DbError>;

    /// Rename one folder.
    async fn rename_folder(&self, id: &str, name: &str) -> Result<(), DbError>;

    /// Delete one folder; its playlist memberships cascade away.
    async fn delete_folder(&self, id: &str) -> Result<(), DbError>;

    /// Move one playlist into `folder_id`, or out of every folder when `None`.
    /// Folder membership is single-folder per playlist.
    async fn set_playlist_folder(
        &self,
        playlist_ref: &str,
        folder_id: Option<&str>,
    ) -> Result<(), DbError>;

    /// Increment one track's play count in its source partition.
    async fn bump_listen_count(&self, source: &Source, track_key: &str) -> Result<(), DbError>;

    /// Count one listen and log it for the recap, in one transaction.
    async fn record_listen(&self, source: &Source, listen: &Listen) -> Result<(), DbError>;

    /// Import listens fetched from a cloud provider account or synced from Kopuzer,
    /// deduplicated by `(source, track_key, played_at)`. Returns the number inserted.
    async fn import_listens(&self, listens: &[ListenRow]) -> Result<usize, DbError>;

    /// kopuz's own plays per track key, before any server count is merged in.
    async fn local_play_counts(
        &self,
        source: &Source,
    ) -> Result<std::collections::HashMap<String, i64>, DbError>;

    /// Replace everything `source`'s server reported, as a sync does. `fetched_at` is when
    /// the report was read, in unix seconds; a rating set since stays. `local_plays` is
    /// [`Self::local_play_counts`] as of that read: the report holds plays up to it, so
    /// only plays after it add to the server's count.
    async fn replace_server_track_stats(
        &self,
        source: &Source,
        stats: &[ServerTrackStats],
        fetched_at: i64,
        local_plays: &std::collections::HashMap<String, i64>,
    ) -> Result<(), DbError>;

    /// One track's stars, `None` to clear, after the server took them.
    async fn set_server_rating(
        &self,
        source: &Source,
        track_key: &str,
        rating: Option<u8>,
    ) -> Result<(), DbError>;
    /// Blend remote play counts and timestamps into local listening history
    /// without losing local plays or duplicating events on re-sync.
    async fn merge_remote_play_history(
        &self,
        source: &Source,
        records: &[PlayRecord],
    ) -> Result<usize, DbError>;

    /// Record a play for this source's recently-played history (caps + trims).
    async fn push_recent(&self, source: &Source, track_key: &str) -> Result<(), DbError>;

    /// Register (`Some`) or forget (`None`) one track's downloaded copy.
    async fn set_offline_track(&self, id: &str, path: Option<&str>) -> Result<(), DbError>;

    /// Register a cached copy, replacing one already kept under its key.
    async fn put_offline_cache(&self, row: &CachedTrackRow) -> Result<(), DbError>;

    /// Stamp a cached copy as played at `at`, Unix seconds.
    async fn touch_offline_cache(&self, track_key: &str, at: i64) -> Result<(), DbError>;

    /// Forget these cached copies; their files are the caller's.
    async fn remove_offline_cache(&self, track_keys: &[String]) -> Result<(), DbError>;

    /// What `plugin_id` kept under `key`; reading it counts as a use.
    async fn plugin_store_get(
        &self,
        plugin_id: &str,
        key: &str,
    ) -> Result<Option<Vec<u8>>, DbError>;

    /// Keep `value` for `plugin_id`, refused past [`MAX_PLUGIN_VALUE_BYTES`], and drop its
    /// least recently used entries past [`MAX_PLUGIN_STORE_BYTES`].
    async fn plugin_store_put(
        &self,
        plugin_id: &str,
        key: &str,
        value: &[u8],
    ) -> Result<(), DbError>;

    async fn plugin_store_remove(&self, plugin_id: &str, key: &str) -> Result<(), DbError>;

    /// Drop `plugin_id`'s least recently used entries until `keep` are left.
    async fn plugin_store_trim(&self, plugin_id: &str, keep: u32) -> Result<(), DbError>;

    async fn hub_sync_cursor(&self, user_id: &str, hub_url: &str)
    -> Result<HubSyncCursor, DbError>;

    async fn hub_sync_advance_cursor(
        &self,
        user_id: &str,
        hub_url: &str,
        last_server_seq: u64,
        last_synced_at: i64,
    ) -> Result<(), DbError>;

    async fn hub_sync_enqueue_op(
        &self,
        user_id: &str,
        hub_url: &str,
        namespace: &str,
        hlc_ms: i64,
        payload_json: &str,
        created_at: i64,
        key_fingerprint: &str,
    ) -> Result<u64, DbError>;

    /// Atomically enqueue a batch of outbox ops and persist a `kv` cursor in one transaction.
    #[allow(clippy::too_many_arguments)]
    async fn hub_sync_enqueue_ops_with_meta(
        &self,
        user_id: &str,
        hub_url: &str,
        namespace: &str,
        hlc_ms: i64,
        payloads: &[String],
        created_at: i64,
        key_fingerprint: &str,
        meta_name: &str,
        meta_kind: &str,
        meta_value: &str,
    ) -> Result<usize, DbError>;

    async fn hub_sync_pending_ops(
        &self,
        user_id: &str,
        hub_url: &str,
        limit: u32,
    ) -> Result<Vec<HubOutboxOp>, DbError>;

    async fn hub_sync_pending_count(&self, user_id: &str, hub_url: &str) -> Result<u64, DbError>;

    async fn hub_sync_ack_outbox(
        &self,
        user_id: &str,
        hub_url: &str,
        max_client_seq: u64,
    ) -> Result<(), DbError>;

    async fn hub_sync_lww_wins(
        &self,
        namespace: &str,
        entity_key: &str,
        hlc_ms: i64,
        device_id: &str,
    ) -> Result<bool, DbError>;

    async fn hub_sync_try_apply_lww(
        &self,
        namespace: &str,
        entity_key: &str,
        hlc_ms: i64,
        device_id: &str,
        tombstone: bool,
    ) -> Result<bool, DbError>;

    /// Replace `source`'s stored queue, rows and all.
    async fn save_queue(&self, source: &Source, snap: &QueueSnapshot) -> Result<(), DbError>;

    /// Store where `source`'s queue stands, for a save whose rows did not change.
    async fn save_queue_position(
        &self,
        source: &Source,
        snap: &QueueSnapshot,
    ) -> Result<(), DbError>;

    /// Forget `source`'s stored queue.
    async fn clear_queue(&self, source: &Source) -> Result<(), DbError>;

    /// Pin (`Some` manifest) a station after the others, or unpin it (`None`).
    async fn set_pinned_station(&self, id: &str, manifest: Option<&str>) -> Result<(), DbError>;

    /// Record a finished download at the head of the history, keeping the newest `limit`.
    async fn push_downloader_history(
        &self,
        entry: &config::DownloaderHistoryEntry,
        limit: usize,
    ) -> Result<(), DbError>;

    /// Forget the whole downloader history.
    async fn clear_downloader_history(&self) -> Result<(), DbError>;

    /// Set (`Some`) or delete (`None`) a frontend's preferences in one transaction; answers the changed keys, or `None` (nothing written) when the frontend would hold more than `budget` bytes.
    async fn set_frontend_prefs(
        &self,
        frontend: &str,
        entries: &[(String, Option<String>)],
        budget: usize,
    ) -> Result<Option<Vec<String>>, DbError>;

    /// Store a lyrics lookup's conclusion; `None` records a miss stamped now.
    async fn cache_lyrics(
        &self,
        cache_key: &str,
        lyrics: Option<&utils::lyrics::Lyrics>,
    ) -> Result<(), DbError>;

    /// Enqueue a failed scrobble (issue #335). A repeat of the same
    /// `(listen, service)` folds into the existing row; the backlog is capped to
    /// the newest listens, dropping the oldest first.
    async fn scrobble_queue_push(&self, row: &QueuedScrobbleRow) -> Result<(), DbError>;

    /// Drop one delivered (or permanently-failed) `(listen, service)` row.
    async fn scrobble_queue_delete(
        &self,
        listened_at: i64,
        artist: &str,
        title: &str,
        service: ScrobbleService,
    ) -> Result<(), DbError>;

    /// Generic metadata-cache write (upsert of `payload` for `(cache_key, kind)`).
    async fn meta_put(&self, cache_key: &str, kind: &str, payload: &str) -> Result<(), DbError>;

    /// Delete the database files at `db_path`, re-init an empty schema there,
    /// and hot-swap the live pool onto it.
    async fn debug_reset(&self, db_path: &std::path::Path) -> Result<(), DbError>;

    /// Copy the release database over `db_path` (running any pending
    /// migrations on the copy) and hot-swap the live pool onto it.
    async fn debug_load_release(
        &self,
        release_path: &std::path::Path,
        db_path: &std::path::Path,
    ) -> Result<(), DbError>;

    /// Insert `n` synthetic local tracks (perf testing the windowed queries).
    async fn debug_seed_synthetic(&self, n: u32) -> Result<(), DbError>;

    /// Human-readable DB info: applied migrations + row counts.
    async fn debug_info(&self) -> Result<String, DbError>;

    /// VACUUM.
    async fn debug_vacuum(&self) -> Result<(), DbError>;

    /// Toggle a favorite locally, optimistically. `on` upserts the row as a
    /// pending-like (`dirty=1`). `!on` deletes a never-pushed like outright and
    /// turns a synced row into a pending-unlike tombstone (`dirty=2`) so the
    /// removal can be pushed later. Works while unauthenticated — the reconciler
    /// flushes pending rows once a server is active.
    async fn set_favorite(&self, server_id: &str, ref_: &str, on: bool) -> Result<(), DbError>;

    /// Resolve a ref after a successful remote push: a pending-like becomes
    /// clean, a pending-unlike tombstone is deleted.
    async fn clear_favorite_dirty(&self, server_id: &str, ref_: &str) -> Result<(), DbError>;

    /// Drop a server's unpushed favorite changes, likes and unlike tombstones
    /// alike. Synced rows stay for the next pull to reconcile.
    async fn discard_pending_favorites(&self, server_id: &str) -> Result<(), DbError>;

    /// Replace a server's favorites with the remote set (a sync pull): rows not in
    /// `refs` and not `dirty` are dropped, rows in `refs` are added clean. Dirty
    /// local rows are preserved (push-before-pull hasn't flushed them yet).
    async fn replace_favorites_clean(
        &self,
        server_id: &str,
        refs: &[String],
    ) -> Result<(), DbError>;

    /// Upsert one page of a streaming favorites sync: refs become clean rows at
    /// `start_rank + offset` (remote order), stamped with `epoch`. Existing rows
    /// update in place; dirty rows keep their flag. Pair with
    /// [`sweep_favorites`](Self::sweep_favorites) at stream end. Lets the list
    /// grow live during the walk.
    async fn upsert_favorites_page(
        &self,
        server_id: &str,
        refs: &[String],
        start_rank: i64,
        epoch: i64,
    ) -> Result<(), DbError>;

    /// End-of-stream sweep for [`upsert_favorites_page`](Self::upsert_favorites_page):
    /// drop clean rows not stamped with the current `epoch` (unliked remotely).
    /// Dirty rows survive.
    async fn sweep_favorites(&self, server_id: &str, epoch: i64) -> Result<(), DbError>;

    /// Batch upsert tracks for a source (one transaction). Identity is
    /// `(source, track_key)`; an existing row is updated in place. Used by the
    /// streaming scan/sync so a batch lands atomically.
    async fn upsert_tracks(&self, source: &Source, tracks: &[reader::Track])
    -> Result<(), DbError>;

    /// Batch upsert albums for a source (one transaction).
    async fn upsert_albums(&self, source: &Source, albums: &[reader::Album])
    -> Result<(), DbError>;

    /// Re-file one track as a scan read it back, with its album; the album it left goes when empty.
    async fn refile_track(
        &self,
        source: &Source,
        track: &reader::Track,
        album: &reader::Album,
        left_album: &str,
    ) -> Result<(), DbError>;

    /// Record when each `(track_key, unix_secs)` track was added, for the
    /// listings that sort by date added. Rows already stamped keep their value,
    /// so this is safe to call on every scan.
    async fn stamp_added_at(
        &self,
        source: &Source,
        stamps: &[(String, i64)],
    ) -> Result<(), DbError>;
}

/// Cheap-`Clone` handle to the active storage backend, shared via Dioxus context.
#[derive(Clone)]
pub struct Db(Arc<dyn Storage>);

impl std::ops::Deref for Db {
    type Target = dyn Storage;
    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

/// Read-only view of the storage backend — the surface the UI gets, so it
/// cannot reach a write method (those live on `Storage`, not `ReadStore`).
#[derive(Clone)]
pub struct ReadDb(std::sync::Arc<dyn ReadStore>);

impl std::ops::Deref for ReadDb {
    type Target = dyn ReadStore;
    fn deref(&self) -> &Self::Target {
        &*self.0
    }
}

impl Db {
    /// A read-only view of the same backend (cheap Arc upcast).
    pub fn reads(&self) -> ReadDb {
        ReadDb(self.0.clone())
    }
}

/// Open the database and apply migrations. Native callers should `block_on`
/// this in `main()` before mounting.
pub async fn init(db_path: &std::path::Path) -> Result<Db, DbError> {
    let native = backend::Native::open(db_path).await?;
    Ok(Db(Arc::new(native)))
}

/// A consistent copy of the database at `from` written to `to`, safe while another process has `from` open.
pub async fn snapshot(from: &std::path::Path, to: &std::path::Path) -> Result<(), DbError> {
    use sqlx::ConnectOptions as _;
    let mut connection = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(from)
        .read_only(true)
        .connect()
        .await?;
    sqlx::query("VACUUM INTO ?")
        .bind(to.to_string_lossy().into_owned())
        .execute(&mut connection)
        .await?;
    Ok(())
}

/// The on-disk database path: `KOPUZ_DB_PATH` override, else `<config_dir>/kopuz.db`
/// (release) or `kopuz-debug.db` (debug builds, so `dx run` never touches real data).
pub fn default_db_path() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("KOPUZ_DB_PATH") {
        return std::path::PathBuf::from(p);
    }
    let name = if cfg!(debug_assertions) {
        "kopuz-debug.db"
    } else {
        "kopuz.db"
    };
    config_dir().join(name)
}

/// `<config_dir>` for kopuz (matches the legacy JSON store location).
pub fn config_dir() -> std::path::PathBuf {
    #[cfg(target_os = "android")]
    if let Some(dir) = android_files_dir() {
        return dir;
    }
    config::flavor::project_dirs()
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("./config"))
}

/// `Context.getFilesDir()` — the app's private storage. `directories` falls back
/// to the XDG layout on Android, which resolves under a `$HOME` no app process
/// can write to, so SQLite fails to open the database at startup.
#[cfg(target_os = "android")]
fn android_files_dir() -> Option<std::path::PathBuf> {
    use jni::objects::{JObject, JString};

    let ctx = ndk_context::android_context();

    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }.ok()?;
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };
    let mut env = vm.attach_current_thread().ok()?;

    let files_dir = env
        .call_method(&context, "getFilesDir", "()Ljava/io/File;", &[])
        .ok()?
        .l()
        .ok()?;
    let path = env
        .call_method(&files_dir, "getAbsolutePath", "()Ljava/lang/String;", &[])
        .ok()?
        .l()
        .ok()?;
    let path: String = env.get_string(&JString::from(path)).ok()?.into();
    Some(std::path::PathBuf::from(path))
}

/// The process-wide database handle, for the read-through caches that live in
/// crates below the daemon (Discord cover art). Registered once at boot; a
/// cache with no handle degrades to fetch-only, which is what tests and early
/// boot get.
pub mod cache {
    use std::sync::OnceLock;

    static DB: OnceLock<super::Db> = OnceLock::new();

    pub fn init(handle: super::Db) {
        let _ = DB.set(handle);
    }

    pub fn get() -> Option<&'static super::Db> {
        DB.get()
    }
}
