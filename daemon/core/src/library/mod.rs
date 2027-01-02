//! LibraryService: database-backed track reads and queue materialization.
//!
//! First slice of the daemon's library ownership: read-only queries plus the
//! [`QueueMaterializer`] impl, so "play this album" resolves inside the daemon
//! and the track list never round-trips through a client. Scan, sync, and
//! write paths move in with the job runner.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use api::{ApiError, JobKind, JobRef, Page, QueueContext, Table, TrackFilter, TrackPage};
use reader::Track;
use server::source::RadioPage;
use tokio::sync::watch;

use crate::jobs::{JobCtx, JobRunner, Trigger};
use crate::session::{QueueMaterializer, SessionHandle};

pub struct LibraryService {
    db: db::Db,
    source: config::Source,
    /// Swapped whole when the radio service rebuilds it from config, so a
    /// registry toggle takes effect without a restart.
    station_registry: std::sync::RwLock<Arc<radio::registry::StationRegistry>>,
    cover_cache: PathBuf,
    config_rx: OnceLock<watch::Receiver<config::Settings>>,
    sources_rx: OnceLock<watch::Receiver<Arc<server::sources::Sources>>>,
    session: OnceLock<SessionHandle>,
    catalog: OnceLock<Arc<dyn crate::catalog::CatalogQueue>>,
    transient: std::sync::Mutex<BoundedCache<Track>>,
    /// Artists a photo lookup is out for, so a grid re-asking mid-batch does not send the same lookups again.
    artwork_in_flight: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    /// When each source's photos were last swept for, by source.
    photo_sweeps: std::sync::Mutex<HashMap<String, std::time::Instant>>,
    /// Asked for lyrics and radio the sources have none of. Weak, since the
    /// plugins reach back into the library through the API.
    plugins: OnceLock<std::sync::Weak<crate::plugin_integrations::PluginIntegrations>>,
    /// Held across a rating's source and store writes; see `rate_track`.
    rating: tokio::sync::Mutex<()>,
    /// The last album asked for whole, so its page and its queue share one answer and agree on the order.
    listed_album: std::sync::Mutex<Option<ListedAlbum>>,
    /// Serializes bulk server artist-photo reconciliation so older listings cannot overwrite newer writes.
    artist_photo_sync: tokio::sync::Mutex<()>,
    artist_photo_epochs: std::sync::Mutex<HashMap<String, u64>>,
}

struct ListedAlbum {
    source: config::Source,
    id: String,
    tracks: Vec<Track>,
    /// Set when the source did not answer and `tracks` is empty for it.
    retry_at: Option<Instant>,
}

/// How long an album waits for its source before it settles for the saved songs.
const ALBUM_LISTING_TIMEOUT: Duration = Duration::from_secs(8);
const ALBUM_LISTING_RETRY: Duration = Duration::from_secs(60);

/// The source's listing with the library's own rows in place, and any the listing lacks at the end.
fn whole_album(listed: Vec<Track>, held: Vec<Track>) -> Vec<Track> {
    let (mut same, mut other): (Vec<Track>, Vec<Track>) = held
        .into_iter()
        .partition(|row| listed.iter().any(|track| track.id == row.id));
    let mut tracks: Vec<Track> = listed
        .into_iter()
        .map(|track| {
            if let Some(index) = same.iter().position(|row| row.id == track.id) {
                return same.remove(index);
            }
            // The same song saved from another pressing has an id of its own.
            match other
                .iter()
                .position(|row| row.title.eq_ignore_ascii_case(&track.title))
            {
                Some(index) => other.remove(index),
                None => track,
            }
        })
        .collect();
    tracks.append(&mut other);
    tracks
}

/// Bounded O(1)-amortized recency cache shared by transient tracks and catalog thumbnails.
pub(crate) struct BoundedCache<V> {
    by_key: HashMap<String, (u64, V)>,
    order: std::collections::VecDeque<(u64, String)>,
    seq: u64,
    cap: usize,
}

impl<V> BoundedCache<V> {
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            by_key: HashMap::new(),
            order: std::collections::VecDeque::new(),
            seq: 0,
            cap,
        }
    }

    pub(crate) fn insert(&mut self, key: String, value: V) {
        self.seq = self.seq.wrapping_add(1);
        let stamp = self.seq;
        self.by_key.insert(key.clone(), (stamp, value));
        self.order.push_back((stamp, key));
        while self.by_key.len() > self.cap {
            let Some((old_stamp, old_key)) = self.order.pop_front() else {
                break;
            };
            if self
                .by_key
                .get(&old_key)
                .is_some_and(|(cur, _)| *cur == old_stamp)
            {
                self.by_key.remove(&old_key);
            }
        }
        // Prevent stale duplicate queue entries from growing unbounded on hot keys.
        if self.order.len() > self.cap.saturating_mul(2) {
            let by_key = &self.by_key;
            self.order
                .retain(|(stamp, key)| by_key.get(key).is_some_and(|(cur, _)| cur == stamp));
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<&V> {
        self.by_key.get(key).map(|(_, value)| value)
    }
}

const MAX_TRANSIENT_TRACKS: usize = 4096;

fn normalize_album_id(id: &str) -> String {
    let parts: Vec<&str> = id.split(':').collect();
    if parts.len() >= 2
        && (parts[0] == "subsonic" || parts[0] == "custom" || parts[0] == "jellyfin")
    {
        format!("{}:{}", parts[0], parts[1])
    } else {
        id.to_string()
    }
}

fn no_such(what: &str) -> ApiError {
    ApiError::not_found(format!("{what} not found"))
}

/// A source that cannot look an id up has nothing by that id.
fn missing_as(what: &'static str) -> impl Fn(ApiError) -> ApiError {
    move |error| match error.code {
        api::ErrorCode::Unsupported => no_such(what),
        _ => error,
    }
}

fn db_error(error: db::DbError) -> ApiError {
    ApiError::internal(format!("database error: {error}"))
}

fn map_sort(sort: api::TrackSort) -> db::TrackSort {
    match sort {
        api::TrackSort::Default => db::TrackSort::ArtistAlbum,
        api::TrackSort::Title => db::TrackSort::Title,
        api::TrackSort::Artist => db::TrackSort::Artist,
        api::TrackSort::Album => db::TrackSort::Album,
        api::TrackSort::DateAdded => db::TrackSort::DateAdded,
        api::TrackSort::PlayCount => db::TrackSort::PlayCount,
        api::TrackSort::Fields(fields) => db::TrackSort::Fields(fields),
    }
}

fn db_page(page: Page) -> db::Page {
    db::Page {
        offset: page.offset,
        limit: page.limit,
    }
}

/// The `offline` a listing runs with: what was asked, narrowed to what plays offline while offline mode keeps to it; `None` when both cannot hold.
fn offline_filter(asked: Option<bool>, offline_reads: bool) -> Option<Option<bool>> {
    match (offline_reads, asked) {
        (true, Some(false)) => None,
        (true, _) => Some(Some(true)),
        (false, asked) => Some(asked),
    }
}

fn album_query(
    source: config::Source,
    query: api::AlbumQuery,
    offline: Option<bool>,
) -> db::AlbumQuery {
    db::AlbumQuery {
        source,
        search: query.search.unwrap_or_default(),
        genre: query.genre,
        year_from: query.year_from,
        year_to: query.year_to,
        artist_key: query.artist_key,
        downloaded: query.downloaded,
        offline,
        ids: query.ids,
        sort: query.sort,
    }
}

fn artist_query(
    source: config::Source,
    query: api::ArtistQuery,
    offline: Option<bool>,
) -> db::ArtistQuery {
    db::ArtistQuery {
        source,
        search: query.search.unwrap_or_default(),
        downloaded: query.downloaded,
        offline,
        sort: query.sort,
    }
}

/// The wire's lyrics, with a Latin reading per line when `romanize` asks for one.
fn lyrics_view(
    lyrics: server::lyrics::Lyrics,
    romanize: bool,
    scripts: config::RomanizeScripts,
) -> api::LyricsView {
    let to_ms = |seconds: f64| (seconds.max(0.0) * 1000.0) as u64;
    let readings = |lines: &[String]| {
        let readings = server::lyrics::romanize::romanize_lines(lines, scripts);
        if readings.iter().any(Option::is_some) {
            readings
        } else {
            Vec::new()
        }
    };
    match lyrics {
        server::lyrics::Lyrics::Plain(text) => api::LyricsView {
            plain_romanized: if romanize {
                readings(&text.lines().map(str::to_owned).collect::<Vec<_>>())
            } else {
                Vec::new()
            },
            plain: Some(text),
            synced: Vec::new(),
        },
        server::lyrics::Lyrics::Synced(lines) => {
            let mut romanized = if romanize {
                // A word-synced line can leave its text empty and carry the words in its chunks.
                let texts: Vec<String> = lines
                    .iter()
                    .map(|line| {
                        if line.text.is_empty() {
                            line.chunks
                                .iter()
                                .map(|chunk| chunk.text.as_str())
                                .collect()
                        } else {
                            line.text.clone()
                        }
                    })
                    .collect();
                readings(&texts)
            } else {
                Vec::new()
            }
            .into_iter();
            api::LyricsView {
                plain: None,
                plain_romanized: Vec::new(),
                synced: lines
                    .into_iter()
                    .map(|line| api::LyricLineView {
                        romanized: romanized.next().flatten(),
                        start_ms: to_ms(line.start_time),
                        end_ms: line.end_time.map(to_ms),
                        text: line.text,
                        chunks: line
                            .chunks
                            .into_iter()
                            .map(|chunk| api::LyricChunkView {
                                start_ms: to_ms(chunk.start_time),
                                text: chunk.text,
                            })
                            .collect(),
                        parent_line_index: line.parent_line_index.map(|index| index as u32),
                        background: line.background,
                        opposite_turn: line.opposite_turn,
                    })
                    .collect(),
            }
        }
    }
}

impl LibraryService {
    pub fn new(
        db: db::Db,
        source: config::Source,
        station_registry: Arc<radio::registry::StationRegistry>,
        cover_cache: PathBuf,
    ) -> Self {
        Self {
            db,
            source,
            station_registry: std::sync::RwLock::new(station_registry),
            cover_cache,
            config_rx: OnceLock::new(),
            sources_rx: OnceLock::new(),
            session: OnceLock::new(),
            catalog: OnceLock::new(),
            transient: std::sync::Mutex::new(BoundedCache::new(MAX_TRANSIENT_TRACKS)),
            artwork_in_flight: Arc::default(),
            photo_sweeps: std::sync::Mutex::default(),
            plugins: OnceLock::new(),
            rating: tokio::sync::Mutex::default(),
            listed_album: std::sync::Mutex::default(),
            artist_photo_sync: tokio::sync::Mutex::default(),
            artist_photo_epochs: std::sync::Mutex::default(),
        }
    }

    pub(super) fn artist_photo_epoch(&self, source: &config::Source) -> u64 {
        self.artist_photo_epochs
            .lock()
            .ok()
            .and_then(|epochs| epochs.get(source.as_str()).copied())
            .unwrap_or(0)
    }

    pub(super) fn bump_artist_photo_epoch(&self, source: &config::Source) {
        if let Ok(mut epochs) = self.artist_photo_epochs.lock() {
            let entry = epochs.entry(source.as_str().to_string()).or_insert(0);
            *entry = entry.wrapping_add(1);
        }
    }

    /// Remember rows that came from the network, so a later request naming
    /// one by key can still resolve it.
    pub fn register_transient(&self, tracks: &[Track]) {
        let Ok(mut cache) = self.transient.lock() else {
            return;
        };
        for track in tracks {
            cache.insert(track.id.key().into_owned(), track.clone());
        }
    }

    pub fn transient_track(&self, key: &str) -> Option<Track> {
        self.transient.lock().ok()?.get(key).cloned()
    }

    /// Resolve a single key from the active library or transient cache without hitting the network.
    pub(crate) async fn track_by_key(&self, key: &str) -> Option<Track> {
        if key.is_empty() {
            return None;
        }
        if let Ok(mut rows) = self
            .db
            .tracks_by_keys(&self.query_source(), &[key.to_string()])
            .await
            && let Some(track) = rows.pop()
        {
            return Some(track);
        }
        self.transient_track(key)
    }

    fn catalog_service(&self) -> Result<&dyn crate::catalog::CatalogQueue, ApiError> {
        self.catalog
            .get()
            .map(Arc::as_ref)
            .ok_or_else(|| ApiError::unsupported("this daemon runs without a catalog service"))
    }

    /// An album's songs. One the library knows only from saved songs is listed whole by its
    /// source, or keeps to those songs when the source cannot answer.
    async fn album_rows(&self, id: &str) -> Result<Vec<Track>, ApiError> {
        let sources = self.current_sources();
        let source = sources.active.clone();
        let offline = self.offline().offline_mode() && crate::network::needs_internet(&sources);
        let held = self.db.album_tracks(&source, id).await.map_err(db_error)?;
        if held.is_empty()
            || offline
            || !self
                .db
                .album_is_derived(&source, id)
                .await
                .map_err(db_error)?
        {
            return Ok(held);
        }
        let Ok(catalog) = self.catalog_service() else {
            return Ok(held);
        };
        let known = self
            .listed_album
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|album| album.source == source && album.id == id)
            .filter(|album| album.retry_at.is_none_or(|at| Instant::now() < at))
            .map(|album| album.tracks.clone());
        if let Some(listed) = known {
            return Ok(whole_album(listed, held));
        }
        let answer = tokio::time::timeout(
            ALBUM_LISTING_TIMEOUT,
            catalog.album_tracks_for(&sources, id),
        )
        .await;
        // The session is being renewed, so the next ask may well be answered.
        if matches!(&answer, Ok(Err(error)) if error.code == api::ErrorCode::SourceAuthExpired) {
            return Ok(held);
        }
        let listed = match answer {
            Ok(Ok(tracks)) => Some(tracks),
            Ok(Err(error)) => {
                tracing::debug!(%error, "the source did not list the album; only its saved songs are");
                None
            }
            Err(_) => {
                tracing::debug!("listing the album timed out; only its saved songs are");
                None
            }
        };
        let retry_at = listed
            .is_none()
            .then(|| Instant::now() + ALBUM_LISTING_RETRY);
        let tracks = listed.unwrap_or_default();
        *self
            .listed_album
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(ListedAlbum {
            source,
            id: id.to_string(),
            tracks: tracks.clone(),
            retry_at,
        });
        Ok(whole_album(tracks, held))
    }

    /// The library's own rows for `keys`, in their order, each once, leaving out any it does
    /// not hold. Only the database is read: a plugin's key is never taken for a path on disk
    /// or looked up at the source.
    async fn library_tracks(&self, keys: &[String]) -> Vec<Track> {
        if keys.is_empty() {
            return Vec::new();
        }
        let rows = match self.db.tracks_by_keys(&self.query_source(), keys).await {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "a plugin's tracks could not be read");
                return Vec::new();
            }
        };
        let mut by_key: HashMap<String, Track> = rows
            .into_iter()
            .map(|track| (track.id.key().to_string(), track))
            .collect();
        keys.iter().filter_map(|key| by_key.remove(key)).collect()
    }

    /// Ask `plugins` for lyrics and radio the sources have none of.
    pub fn attach_plugins(&self, plugins: &Arc<crate::plugin_integrations::PluginIntegrations>) {
        let _ = self.plugins.set(Arc::downgrade(plugins));
    }

    /// Late-bound, because the catalog service needs this one to register
    /// what it fetches. Without it, a mix seeded by a track cannot be built,
    /// nor a queue from a catalog id the library does not hold.
    pub fn attach_catalog(&self, catalog: Arc<dyn crate::catalog::CatalogQueue>) {
        let _ = self.catalog.set(catalog);
    }

    /// Adopt a rebuilt station registry, and hand it to the session so a
    /// stream URL resolves against the same one at load time.
    pub fn set_station_registry(&self, registry: Arc<radio::registry::StationRegistry>) {
        if let Ok(mut current) = self.station_registry.write() {
            *current = registry.clone();
        }
        if let Some(session) = self.session.get() {
            session.set_station_registry(registry);
        }
    }

    /// Late-bound session wiring (the session needs the materializer first):
    /// gives the service live config and the event stream for invalidations.
    pub fn attach_session(&self, session: SessionHandle) {
        let _ = self.config_rx.set(session.settings_watch());
        let _ = self.sources_rx.set(session.sources_watch());
        let _ = self.session.set(session);
    }

    fn current_config(&self) -> config::Settings {
        self.config_rx
            .get()
            .map(|rx| rx.borrow().clone())
            .unwrap_or_default()
    }

    /// The live sources once the session is attached, the construction-time source before that.
    fn current_sources(&self) -> Arc<server::sources::Sources> {
        if let Some(pinned) = crate::recovery::pinned() {
            return pinned;
        }
        match self.sources_rx.get() {
            Some(rx) => rx.borrow().clone(),
            None => Arc::new(server::sources::Sources {
                active: self.source.clone(),
                ..Default::default()
            }),
        }
    }

    fn offline(&self) -> crate::offline::OfflineIndex {
        self.session
            .get()
            .map(|session| session.offline().clone())
            .unwrap_or_default()
    }

    /// Offline mode on a source across the internet: listings keep to the songs with a copy here.
    pub(crate) fn offline_reads(&self) -> bool {
        self.offline().offline_mode() && crate::network::needs_internet(&self.current_sources())
    }

    /// Drop the rows offline mode keeps out of a listing read whole.
    fn keep_offline(&self, rows: &mut Vec<Track>) {
        if self.offline_reads() {
            let offline = self.offline();
            rows.retain(|track| offline.plays_offline(track, true));
        }
    }

    fn invalidate(&self, table: Table) {
        if let Some(session) = self.session.get() {
            session.invalidate(table);
        }
    }

    /// The source library reads run against: the live active source once the
    /// session is attached, the construction-time source before that.
    fn query_source(&self) -> config::Source {
        self.sources_rx
            .get()
            .map(|rx| rx.borrow().active.clone())
            .unwrap_or_else(|| self.source.clone())
    }

    fn scan_roots(config: &config::Settings) -> Vec<(config::Source, Vec<PathBuf>)> {
        config
            .library
            .local_sources
            .iter()
            .map(|source| {
                (
                    config::Source::LocalLibrary(source.id.clone()),
                    source.directories.clone(),
                )
            })
            .collect()
    }

    pub async fn tracks(&self, filter: TrackFilter, page: Page) -> Result<TrackPage, ApiError> {
        let offline = self.offline();
        let (total, rows) = self.tracks_raw(filter, page).await?;
        Ok(TrackPage {
            total,
            offset: page.offset,
            items: rows
                .iter()
                .map(|track| crate::wire::track_info(track, &offline))
                .collect(),
        })
    }

    pub(crate) async fn tracks_raw(
        &self,
        filter: TrackFilter,
        page: Page,
    ) -> Result<(u32, Vec<Track>), ApiError> {
        let Some(offline) = offline_filter(filter.offline, self.offline_reads()) else {
            return Ok((0, Vec::new()));
        };
        let sort = match filter.sort {
            api::TrackSort::Default if filter.album.is_some() => db::TrackSort::TrackNumber,
            api::TrackSort::Default if filter.favorite == Some(true) => db::TrackSort::Liked,
            sort => map_sort(sort),
        };
        let db_filter = db::TrackFilter {
            source: self.query_source(),
            sort,
            search: filter.search.unwrap_or_default(),
            album: filter.album,
            genre: filter.genre,
            favorite: filter.favorite,
            downloaded: filter.downloaded,
            offline,
            year_from: filter.year_from,
            year_to: filter.year_to,
            reverse: filter.reverse,
        };
        let items = self
            .db
            .tracks_page(&db_filter, db_page(page))
            .await
            .map_err(db_error)?;
        let total = self.db.tracks_count(&db_filter).await.map_err(db_error)?;
        Ok((total, items))
    }

    pub async fn folder_tracks(
        &self,
        prefix: &str,
        page: Page,
    ) -> Result<api::TrackPage, ApiError> {
        let offline = self.offline();
        let mut rows = self
            .db
            .folder_tracks(&self.query_source(), prefix)
            .await
            .map_err(db_error)?;
        self.keep_offline(&mut rows);
        let total = rows.len() as u32;
        let items = rows
            .iter()
            .skip(page.offset as usize)
            .take(page.limit as usize)
            .map(|track| crate::wire::track_info(track, &offline))
            .collect();
        Ok(api::TrackPage {
            total,
            offset: page.offset,
            items,
        })
    }

    pub async fn listening_stats(
        &self,
        days: Option<u32>,
    ) -> Result<api::ListeningStats, ApiError> {
        let since = days.map(|days| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_secs() as i64)
                .unwrap_or_default();
            now - i64::from(days) * 86_400
        });
        let rows = self
            .db
            .listening(&self.query_source(), since)
            .await
            .map_err(db_error)?;
        Ok(api::ListeningStats {
            plays: rows.plays,
            seconds: rows.seconds,
            tracks: rows
                .tracks
                .into_iter()
                .map(|track| api::RankedTrack {
                    key: track.key,
                    title: track.title,
                    artist: track.artist,
                    plays: track.plays,
                })
                .collect(),
            artists: rows.artists.into_iter().map(ranked).collect(),
            albums: rows.albums.into_iter().map(ranked).collect(),
            days: rows
                .days
                .into_iter()
                .map(|day| api::DayPlays {
                    day: day.day,
                    plays: day.plays,
                })
                .collect(),
        })
    }

    pub async fn stats(&self) -> Result<api::StatsView, ApiError> {
        let source = self.query_source();
        let listen_counts = self.db.listen_counts_for(&source).await.map_err(db_error)?;
        let ratings = self.db.server_ratings(&source).await.map_err(db_error)?;
        Ok(api::StatsView {
            listen_counts,
            ratings,
        })
    }

    /// Stars go to the source first; only what it accepted is kept locally, so the two never disagree.
    pub async fn set_star_rating(&self, key: &str, stars: u8) -> Result<(), ApiError> {
        let source = server::source::active(self.db.clone(), &self.current_sources());
        rate_track(&self.rating, source.as_ref(), key, stars).await?;
        self.invalidate(Table::Recents);
        Ok(())
    }

    /// Lyrics for one library track, through the app's full provider chain
    /// (local .lrc, server lyrics API, synced fallbacks, lrclib) with its
    /// process cache. Radio has no lyrics by construction.
    pub async fn lyrics(
        &self,
        key: &str,
        plugins: Option<&crate::plugin_integrations::PluginIntegrations>,
    ) -> Result<api::LyricsView, ApiError> {
        let config = self.current_config();
        let sources = self.current_sources();
        let track = match self
            .db
            .tracks_by_keys(&sources.active, &[key.to_string()])
            .await
            .map_err(db_error)?
            .into_iter()
            .next()
        {
            Some(track) => track,

            None => self
                .transient_track(key)
                .ok_or_else(|| ApiError::not_found("unknown track key"))?,
        };
        if track.duration == u64::MAX {
            return Err(ApiError::invalid_input("radio streams have no lyrics"));
        }

        let mut request = server::lyrics::LyricsRequest::new(
            &track.artist,
            &track.title,
            &track.album,
            track.duration,
            track.id.uid(),
        )
        .prefer_local(config.lyrics.prefer_local_lyrics)
        .prefer_word_sync(config.lyrics.prefer_word_synced_lyrics)
        .providers(config.lyrics.lyrics_providers.clone())
        .find_sidecar();
        if let Some(server) = &sources.server {
            request = request.with_server(
                Some(&server.url),
                server.access_token.as_deref(),
                server.user_id.as_deref(),
            );

            if server.service == config::MusicService::AppleMusic
                && !self.offline().offline_mode()
                && let Some(token) = server.access_token.clone()
                && let Some(catalog_id) = match &track.id {
                    reader::TrackId::Server {
                        service: config::MusicService::AppleMusic,
                        item_id,
                    } if !item_id.is_empty() => Some(item_id.as_str()),
                    _ => key.strip_prefix("applemusic:").filter(|id| !id.is_empty()),
                }
            {
                let bearer_token = server::applemusic::auth::get_bearer_token()
                    .await
                    .unwrap_or_default();
                request = request.apple_music_auth(server::lyrics::AppleMusicLyricsAuth {
                    token,
                    bearer_token,
                    storefront: server.apple_music_storefront.clone(),
                    language: server.apple_music_language.clone(),
                    catalog_id: catalog_id.to_string(),
                });
            }
        }

        let cache_key = request.cache_key();
        let is_local = track.id.local_path().is_some();
        let (mut lyrics, stored) = match server::lyrics::cached_lyrics_for_request(&request) {
            Some(cached) => (cached, true),
            None => match self.persisted_lyrics(&cache_key).await {
                Some(persisted) => {
                    server::lyrics::prime(&cache_key, persisted.clone());
                    (persisted, true)
                }
                None if self.offline().offline_mode() => (
                    server::lyrics::local_lyrics_for_request(&request).await,
                    false,
                ),
                None => {
                    let fetched = server::lyrics::fetch_lyrics_for_request(&request).await;
                    if fetched.conclusive {
                        self.persist_lyrics(&cache_key, &fetched.lyrics).await;
                    }
                    (fetched.lyrics, false)
                }
            },
        };
        if lyrics.is_none()
            && stored
            && is_local
            && let Some(local) = server::lyrics::local_lyrics_for_request(&request).await
        {
            server::lyrics::prime(&cache_key, Some(local.clone()));
            self.persist_lyrics(&cache_key, &Some(local.clone())).await;
            lyrics = Some(local);
        }
        if stored && config.lyrics.prefer_word_synced_lyrics && !self.offline().offline_mode() {
            self.upgrade_to_word_sync(&cache_key, request.clone(), lyrics.as_ref());
        }
        // Plugins only fill a gap, and their words are kept with them rather than in the lyrics
        // cache, so one turned off takes its words with it.
        let lyrics = match (lyrics, plugins) {
            (None, Some(plugins)) if !self.offline().offline_mode() => {
                let asked = plugin_host::wit::Song {
                    key: key.to_string(),
                    title: track.title.clone(),
                    artist: track.artist.clone(),
                    album: track.album.clone(),
                    duration_ms: (track.duration > 0).then_some(track.duration * 1_000),
                };
                plugins.lyrics(&asked).await
            }
            (lyrics, _) => lyrics,
        };
        lyrics
            .map(|lyrics| {
                lyrics_view(
                    lyrics,
                    config.lyrics.romanize_lyrics,
                    config.lyrics.romanize_scripts,
                )
            })
            .ok_or_else(|| ApiError::not_found("no lyrics found"))
    }

    /// Synthetic radio track, seeded from the manifest so no client ever sees
    /// raw ids while the first metadata update is in flight. The `u64::MAX`
    /// duration sentinel is translated to `TrackKind::Radio` at the wire.
    fn radio_track(&self, station_id: &str, stream_id: &str) -> Track {
        let registry = match self.station_registry.read() {
            Ok(registry) => registry.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        let station = registry.get(station_id);
        let title = station
            .map(|station| station.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| stream_id.to_string());
        let artist = station
            .and_then(|station| match &station.metadata {
                Some(radio::manifest::MetadataSourceDef::Static(meta)) => {
                    Some(meta.resolve(stream_id).1.to_string())
                }
                _ => None,
            })
            .or_else(|| {
                station
                    .and_then(|station| {
                        station.streams.iter().find(|stream| stream.id == stream_id)
                    })
                    .map(|stream| stream.name.clone())
            })
            .filter(|artist| !artist.trim().is_empty())
            .unwrap_or_else(|| "Live Radio".to_string());
        let cover = station.and_then(|station| match &station.metadata {
            Some(radio::manifest::MetadataSourceDef::Static(meta)) => {
                meta.resolve(stream_id).2.map(str::to_string)
            }
            _ => None,
        });

        Track {
            id: reader::TrackId::Local(std::path::PathBuf::from(format!(
                "radio:{station_id}:{stream_id}"
            ))),
            cover,
            album_id: String::new(),
            title,
            artist,
            album: "Live Radio".to_string(),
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
            credits: Vec::new(),
            artists: vec![],
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        }
    }

    /// Probe a single readable local audio file path outside the indexed DB.
    pub(crate) async fn probe_local_file(&self, key: &str) -> Option<Track> {
        Self::probe_local_files(vec![key.to_string()], self.cover_cache.clone())
            .await
            .into_iter()
            .next()
    }

    /// Keys the database does not know but that exist as local audio files are
    /// probed directly, so ad-hoc file playback keeps working alongside the
    /// library.
    async fn probe_local_files(keys: Vec<String>, cover_cache: PathBuf) -> Vec<Track> {
        if keys.is_empty() {
            return Vec::new();
        }
        tokio::task::spawn_blocking(move || {
            let mut library = reader::Library::default();
            keys.iter()
                .filter_map(|key| {
                    let path = Path::new(key);
                    path.is_file()
                        .then(|| reader::read(path, &cover_cache, &mut library))
                        .flatten()
                })
                .collect()
        })
        .await
        .unwrap_or_default()
    }
}

mod artist_art;
mod jobs;
mod lyrics_cache;
mod plugin_reads;
mod reads;

pub(crate) use reads::album_info;

/// `track`, under its library `key`, as a plugin is told of it.
fn song_of(key: &str, track: &Track) -> plugin_host::wit::Song {
    plugin_host::wit::Song {
        key: key.to_string(),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_ms: (track.duration > 0).then_some(track.duration * 1_000),
    }
}

#[async_trait::async_trait]
impl QueueMaterializer for LibraryService {
    async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
        match context {
            QueueContext::Tracks { keys } => {
                let known = self
                    .db
                    .tracks_by_keys(&self.query_source(), keys)
                    .await
                    .map_err(db_error)?;
                let mut by_key: HashMap<String, Track> = known
                    .into_iter()
                    .map(|track| (track.id.key().to_string(), track))
                    .collect();

                let mut seen_missing = HashSet::new();
                let missing: Vec<String> = keys
                    .iter()
                    .filter(|key| {
                        !by_key.contains_key(*key) && seen_missing.insert((*key).as_str())
                    })
                    .cloned()
                    .collect();
                let mut on_disk = Vec::new();
                for key in missing {
                    match self.transient_track(&key) {
                        Some(track) => {
                            by_key.insert(key, track);
                        }
                        None => on_disk.push(key),
                    }
                }
                for track in Self::probe_local_files(on_disk, self.cover_cache.clone()).await {
                    by_key.insert(track.id.key().to_string(), track);
                }
                // Anything left was never listed this session; only the source can name it.
                let mut seen_unresolved = HashSet::new();
                let unresolved: Vec<&String> = keys
                    .iter()
                    .filter(|key| {
                        !by_key.contains_key(*key) && seen_unresolved.insert((*key).as_str())
                    })
                    .collect();
                let mut unknown = Vec::new();
                for key in unresolved {
                    let found = match self.catalog_service() {
                        Ok(catalog) => catalog.track(key).await?,
                        Err(_) => None,
                    };
                    match found {
                        Some(track) => {
                            by_key.insert(key.clone(), track);
                        }
                        None => unknown.push(key.as_str()),
                    }
                }
                if !unknown.is_empty() {
                    return Err(ApiError::not_found(format!(
                        "no track has the key {}",
                        unknown.join(", ")
                    )));
                }
                // get(), not remove(): a playlist can hold the same track twice,
                // and dropping repeats shifts every later start_index off by one.
                Ok(keys
                    .iter()
                    .filter_map(|key| by_key.get(key).cloned())
                    .collect())
            }
            QueueContext::Album { id } => {
                let mut tracks = self.album_rows(id).await?;
                if !tracks.is_empty() {
                    self.keep_offline(&mut tracks);
                    if tracks.is_empty() {
                        return Err(crate::session::offline_refusal());
                    }
                    return Ok(tracks);
                }
                let catalog = self.catalog_service().map_err(|_| no_such("album"))?;
                catalog.album_tracks(id).await.map_err(missing_as("album"))
            }
            QueueContext::Artist { artist } => {
                let row = self.artist_row(artist).await?;
                let mut tracks = self
                    .db
                    .artist_tracks(&self.query_source(), &row.key, None)
                    .await
                    .map_err(db_error)?;
                if !tracks.is_empty() {
                    self.keep_offline(&mut tracks);
                    if tracks.is_empty() {
                        return Err(crate::session::offline_refusal());
                    }
                }
                Ok(tracks)
            }
            QueueContext::Genre { name } => {
                let mut tracks = self
                    .db
                    .genre_tracks(&self.query_source(), name)
                    .await
                    .map_err(db_error)?;
                if !tracks.is_empty() {
                    self.keep_offline(&mut tracks);
                    if tracks.is_empty() {
                        return Err(crate::session::offline_refusal());
                    }
                }
                Ok(tracks)
            }
            QueueContext::Playlist { id } => {
                let store = self
                    .db
                    .load_playlists(&self.query_source())
                    .await
                    .map_err(db_error)?;
                // A playlist the library does not hold is one the source lists.
                let Some(playlist) = store.playlists.iter().find(|playlist| playlist.id == *id)
                else {
                    let catalog = self.catalog_service().map_err(|_| no_such("playlist"))?;
                    return catalog
                        .playlist_tracks(id)
                        .await
                        .map_err(missing_as("playlist"));
                };
                let mut tracks = self
                    .db
                    .tracks_by_keys(&self.query_source(), &playlist.tracks)
                    .await
                    .map_err(db_error)?;
                if !tracks.is_empty() {
                    self.keep_offline(&mut tracks);
                    if tracks.is_empty() {
                        return Err(crate::session::offline_refusal());
                    }
                }
                Ok(tracks)
            }
            QueueContext::Filter { filter } => Ok(self
                .tracks_raw(
                    filter.clone(),
                    Page {
                        offset: 0,
                        limit: u32::MAX,
                    },
                )
                .await?
                .1),
            QueueContext::Radio {
                station_id,
                stream_id,
            } => {
                if stream_id == radio::browser::BROWSER_STREAM_ID {
                    radio::browser::count_click(station_id);
                }
                Ok(vec![self.radio_track(station_id, stream_id)])
            }
            QueueContext::TrackRadio { .. }
            | QueueContext::PlaylistRadio { .. }
            | QueueContext::AlbumRadio { .. }
            | QueueContext::ArtistRadio { .. }
            | QueueContext::MixRadio { .. }
            | QueueContext::SonicPath { .. } => Ok(self.materialize_queue(context).await?.tracks),
        }
    }

    async fn materialize_queue(&self, context: &QueueContext) -> Result<RadioPage, ApiError> {
        match context {
            QueueContext::TrackRadio { key } => self.catalog_service()?.track_radio(key).await,
            QueueContext::PlaylistRadio { id } => self.catalog_service()?.playlist_radio(id).await,
            QueueContext::AlbumRadio { id } => self.catalog_service()?.album_radio(id).await,
            QueueContext::ArtistRadio { artist } => {
                self.catalog_service()?.artist_radio(artist).await
            }
            QueueContext::MixRadio { keys } => self.catalog_service()?.mix_radio(keys).await,
            QueueContext::SonicPath { from, to } => {
                self.catalog_service()?.sonic_path(from, to).await
            }
            _ => Ok(RadioPage::last(self.materialize(context).await?)),
        }
    }

    async fn more_radio(&self, cursor: &str) -> Result<RadioPage, ApiError> {
        self.catalog_service()?.more_radio(cursor).await
    }

    async fn plugin_radio(&self, seed: &str, recent: &[String]) -> Vec<Track> {
        let Some(plugins) = self.plugins.get().and_then(std::sync::Weak::upgrade) else {
            return Vec::new();
        };
        let track = match self.library_tracks(&[seed.to_string()]).await.pop() {
            Some(track) => track,
            None => match self.transient_track(seed) {
                Some(track) => track,
                None => return Vec::new(),
            },
        };
        let keys = plugins.radio(&song_of(seed, &track), recent).await;
        self.library_tracks(&keys).await
    }

    async fn plugin_transition(
        &self,
        outgoing: &str,
        incoming: &str,
    ) -> crate::transition::TransitionAnswer {
        let Some(plugins) = self.plugins.get().and_then(std::sync::Weak::upgrade) else {
            return crate::transition::TransitionAnswer::default();
        };
        let song = |key: &str| {
            let key = key.to_string();
            async move {
                let track = match self.library_tracks(std::slice::from_ref(&key)).await.pop() {
                    Some(track) => track,
                    None => self.transient_track(&key)?,
                };
                Some(song_of(&key, &track))
            }
        };
        let (Some(outgoing), Some(incoming)) = (song(outgoing).await, song(incoming).await) else {
            return crate::transition::TransitionAnswer::default();
        };
        plugins.transition(&outgoing, &incoming).await
    }

    fn plugin_reads_audio(&self) -> bool {
        self.plugins
            .get()
            .and_then(std::sync::Weak::upgrade)
            .is_some_and(|plugins| plugins.transitions_read_audio())
    }

    fn register_unlisted(&self, tracks: &[Track]) {
        self.register_transient(tracks);
    }
}

const MAX_STARS: u8 = 5;

/// The source takes the stars first; a refusal leaves the stored ratings as
/// they were. `lock` keeps two quick ratings from crossing, where the source
/// ends on one and the store on the other.
async fn rate_track(
    lock: &tokio::sync::Mutex<()>,
    source: &dyn server::source::MediaSource,
    key: &str,
    stars: u8,
) -> Result<(), ApiError> {
    if key.trim().is_empty() {
        return Err(ApiError::invalid_input("nothing to rate"));
    }
    if stars > MAX_STARS {
        return Err(ApiError::invalid_input("a rating is 0 to 5 stars"));
    }
    if !source.capabilities().ratings {
        return Err(ApiError::unsupported("ratings"));
    }

    let _held = lock.lock().await;
    source
        .set_rating(key, stars)
        .await
        .map_err(crate::sources::source_error)?;
    source
        .db()
        .set_server_rating(source.source(), key, (stars > 0).then_some(stars))
        .await
        .map_err(db_error)
}

fn ranked(row: db::NamePlays) -> api::Ranked {
    api::Ranked {
        name: row.name,
        detail: row.detail,
        plays: row.plays,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use server::source::{Capabilities, MediaSource, SourceError};

    /// A local source that claims ratings and answers `set_rating` as told.
    /// It logs what it accepts; an answer for `slow` stars comes late.
    struct Rater {
        inner: Box<dyn MediaSource>,
        accept: bool,
        ratings: bool,
        slow: Option<u8>,
        accepted: std::sync::Mutex<Vec<u8>>,
    }

    #[async_trait::async_trait]
    impl MediaSource for Rater {
        fn source(&self) -> &config::Source {
            self.inner.source()
        }
        fn db(&self) -> &db::Db {
            self.inner.db()
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                ratings: self.ratings,
                ..self.inner.capabilities()
            }
        }
        async fn add_to_playlist(
            &self,
            id: &str,
            keys: &[String],
        ) -> Result<Vec<String>, SourceError> {
            self.inner.add_to_playlist(id, keys).await
        }
        async fn create_playlist(
            &self,
            name: &str,
            keys: &[String],
        ) -> Result<String, SourceError> {
            self.inner.create_playlist(name, keys).await
        }
        async fn remove_from_playlist(
            &self,
            id: &str,
            track: &Track,
            position: usize,
        ) -> Result<(), SourceError> {
            self.inner.remove_from_playlist(id, track, position).await
        }
        async fn resolve_stream(
            &self,
            key: &str,
            quality: config::StreamQuality,
        ) -> Result<server::source::StreamInfo, SourceError> {
            self.inner.resolve_stream(key, quality).await
        }
        async fn validate(&self) -> server::source::AuthOutcome {
            self.inner.validate().await
        }
        async fn fetch_favorites(&self) -> Result<Vec<String>, SourceError> {
            self.inner.fetch_favorites().await
        }
        async fn push_favorite(&self, key: &str, on: bool) -> Result<(), SourceError> {
            self.inner.push_favorite(key, on).await
        }
        async fn set_rating(&self, _: &str, stars: u8) -> Result<(), SourceError> {
            if !self.accept {
                return Err(SourceError::Connectivity);
            }
            self.accepted.lock().expect("log").push(stars);
            if self.slow == Some(stars) {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            Ok(())
        }
    }

    fn unlocked() -> tokio::sync::Mutex<()> {
        tokio::sync::Mutex::new(())
    }

    async fn rater(dir: &tempfile::TempDir, accept: bool, ratings: bool) -> Rater {
        let database = db::init(&dir.path().join("rating.db")).await.expect("db");
        Rater {
            inner: server::source::local(database, config::Source::default()),
            accept,
            ratings,
            slow: None,
            accepted: std::sync::Mutex::default(),
        }
    }

    async fn stored(source: &Rater) -> HashMap<String, u8> {
        source
            .db()
            .server_ratings(source.source())
            .await
            .expect("ratings")
    }

    #[tokio::test]
    async fn a_rating_the_source_took_is_stored_and_zero_clears_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = rater(&dir, true, true).await;

        rate_track(&unlocked(), &source, "t1", 4)
            .await
            .expect("rate");
        assert_eq!(stored(&source).await.get("t1"), Some(&4));

        rate_track(&unlocked(), &source, "t1", 0)
            .await
            .expect("clear");
        assert!(stored(&source).await.is_empty());
    }

    #[tokio::test]
    async fn two_quick_ratings_end_on_the_same_stars_in_both_places() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = Rater {
            slow: Some(1),
            ..rater(&dir, true, true).await
        };
        let lock = tokio::sync::Mutex::new(());

        // The source takes 1, then 5, but answers 1 last.
        let first = rate_track(&lock, &source, "t1", 1);
        let second = async {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            rate_track(&lock, &source, "t1", 5).await
        };
        let (first, second) = tokio::join!(first, second);
        first.expect("rate 1");
        second.expect("rate 5");

        let last = *source
            .accepted
            .lock()
            .expect("log")
            .last()
            .expect("accepted");
        assert_eq!(stored(&source).await.get("t1"), Some(&last));
    }

    #[tokio::test]
    async fn a_rating_the_source_refused_stores_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = rater(&dir, false, true).await;

        assert!(rate_track(&unlocked(), &source, "t1", 4).await.is_err());
        assert!(stored(&source).await.is_empty());
    }

    #[tokio::test]
    async fn too_many_stars_or_no_capability_is_refused_before_the_source() {
        let dir = tempfile::tempdir().expect("tempdir");
        let source = rater(&dir, true, true).await;
        let error = rate_track(&unlocked(), &source, "t1", 6)
            .await
            .expect_err("six stars");
        assert_eq!(error.code, api::ErrorCode::InvalidInput);

        let plain = rater(&dir, true, false).await;
        let error = rate_track(&unlocked(), &plain, "t1", 3)
            .await
            .expect_err("no ratings");
        assert_eq!(error.code, api::ErrorCode::Unsupported);
        assert!(stored(&plain).await.is_empty());
    }

    fn synced(text: &str) -> server::lyrics::LyricLine {
        server::lyrics::LyricLine {
            start_time: 1.0,
            end_time: None,
            text: text.into(),
            chunks: Vec::new(),
            parent_line_index: None,
            background: false,
            opposite_turn: false,
        }
    }

    #[test]
    fn lyrics_carry_a_reading_only_while_romanization_is_on() {
        let lyrics = server::lyrics::Lyrics::Synced(vec![synced("사랑해"), synced("love")]);
        let all = config::RomanizeScripts::all();

        let on = lyrics_view(lyrics.clone(), true, all);
        let readings: Vec<_> = on
            .synced
            .iter()
            .map(|line| line.romanized.clone())
            .collect();
        assert_eq!(readings, vec![Some("saranghae".to_string()), None]);

        let off = lyrics_view(lyrics, false, all);
        assert!(off.synced.iter().all(|line| line.romanized.is_none()));
    }

    #[tokio::test]
    async fn clients_hear_of_word_timing_found_after_the_first_answer() {
        let (dir, library) = seeded_library().await;
        let library = Arc::new(library);
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_player(
            library.clone(),
            player,
            crate::PlaybackServices::default(),
        );
        library.attach_session(session.clone());
        let mut events = session.subscribe();
        let song = dir.path().join("song.flac");
        std::fs::write(
            song.with_extension("lrc"),
            "[00:01.00]<00:01.00>better <00:01.50>words",
        )
        .expect("an lrc");
        let request =
            server::lyrics::LyricsRequest::new("Ada", "Song", "", 60, song.to_string_lossy());
        let held = server::lyrics::Lyrics::Synced(vec![synced("old words")]);
        let cache_key = request.cache_key();

        library.upgrade_to_word_sync(&cache_key, request, Some(&held));

        let told = async {
            loop {
                if let api::ApiEvent::LibraryInvalidated {
                    table: Table::Lyrics,
                } = events.recv().await.expect("an event")
                {
                    break;
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), told)
            .await
            .expect("clients are told");
        let stored = library.persisted_lyrics(&cache_key).await.flatten();
        assert!(stored.is_some_and(|lyrics| server::lyrics::has_word_timestamps(&lyrics)));
    }

    #[test]
    fn plain_lyrics_carry_one_reading_per_line() {
        let plain = server::lyrics::Lyrics::Plain("Привет\nhello".into());
        let all = config::RomanizeScripts::all();
        assert_eq!(
            lyrics_view(plain.clone(), true, all).plain_romanized,
            vec![Some("Privet".to_string()), None]
        );
        assert!(lyrics_view(plain, false, all).plain_romanized.is_empty());

        let latin = server::lyrics::Lyrics::Plain("hello\nworld".into());
        assert!(lyrics_view(latin, true, all).plain_romanized.is_empty());
    }

    fn track(n: usize, artist: &str) -> Track {
        Track {
            id: reader::TrackId::Local(std::path::PathBuf::from(format!("/lib/{n}.flac"))),
            cover: None,
            album_id: format!("album-{}", n % 2),
            title: format!("song {n}"),
            artist: artist.to_string(),
            album: format!("album {}", n % 2),
            duration: 60,
            khz: 44,
            bitrate: 320,
            bit_depth: 0,
            bpm: None,
            track_number: Some(n as u32),
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            credits: Vec::new(),
            artists: vec![],
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        }
    }

    async fn seeded_library() -> (tempfile::TempDir, LibraryService) {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("test.db"))
            .await
            .expect("db init");
        let source = config::Source::default();
        let tracks: Vec<Track> = (0..5)
            .map(|n| track(n, if n < 3 { "Ada" } else { "Boris" }))
            .collect();
        database
            .upsert_tracks(&source, &tracks)
            .await
            .expect("seed tracks");
        let cover_cache = dir.path().join("covers");
        let service = LibraryService::new(
            database,
            source,
            Arc::new(radio::registry::StationRegistry::default()),
            cover_cache,
        );
        (dir, service)
    }

    #[tokio::test]
    async fn tracks_pages_and_searches_the_database() {
        let (_dir, library) = seeded_library().await;

        let page = library
            .tracks(
                TrackFilter::default(),
                Page {
                    offset: 0,
                    limit: 2,
                },
            )
            .await
            .expect("page");
        assert_eq!(page.total, 5);
        assert_eq!(page.items.len(), 2);

        let page = library
            .tracks(
                TrackFilter {
                    search: Some("song 4".into()),
                    ..Default::default()
                },
                Page::default(),
            )
            .await
            .expect("search");
        assert_eq!(page.total, 1);
        assert_eq!(page.items[0].title, "song 4");

        let ada = library
            .artists(api::ArtistQuery::default(), Page::default())
            .await
            .expect("artist grid")
            .artists
            .into_iter()
            .find(|artist| artist.name == "Ada")
            .expect("Ada is listed");
        let page = library
            .artist_tracks(&ada.key, Page::default())
            .await
            .expect("artist listing");
        assert_eq!(page.total, 3);
    }

    #[tokio::test]
    async fn materialize_resolves_database_contexts() {
        let (_dir, library) = seeded_library().await;

        let tracks = library
            .materialize(&QueueContext::Album {
                id: "album-1".into(),
            })
            .await
            .expect("album context");
        assert_eq!(tracks.len(), 2);

        let tracks = library
            .materialize(&QueueContext::Tracks {
                keys: vec!["/lib/2.flac".into(), "/lib/0.flac".into()],
            })
            .await
            .expect("keys context");
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].title, "song 2");
        assert_eq!(tracks[1].title, "song 0");

        let missing = library
            .materialize(&QueueContext::Album { id: "ghost".into() })
            .await
            .expect_err("unknown album");
        assert_eq!(missing.code, api::ErrorCode::NotFound);

        let missing = library
            .materialize(&QueueContext::Playlist { id: "ghost".into() })
            .await
            .expect_err("unknown playlist");
        assert_eq!(missing.code, api::ErrorCode::NotFound);

        let radio = library
            .materialize(&QueueContext::Radio {
                station_id: "st".into(),
                stream_id: "hi".into(),
            })
            .await
            .expect("radio context");
        assert_eq!(radio[0].duration, u64::MAX);
        assert_eq!(radio[0].title, "hi");
    }

    /// A row from a live listing is not in the database and is not a file on
    /// disk, so without the transient cache it would silently vanish from a
    /// queue built by key -- which is every queue the API can build.
    #[tokio::test]
    async fn materialize_resolves_a_track_the_database_has_never_seen() {
        let (_dir, library) = seeded_library().await;
        let remote = Track {
            id: reader::TrackId::Server {
                service: config::MusicService::YtMusic,
                item_id: "vid-1".into(),
            },
            cover: Some("https://example.com/art.jpg".into()),
            album_id: String::new(),
            title: "from the catalog".into(),
            artist: "Someone".into(),
            album: String::new(),
            duration: 200,
            khz: 44,
            bitrate: 128,
            bit_depth: 0,
            bpm: None,
            track_number: None,
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            credits: Vec::new(),
            artists: vec![],
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        };

        let unregistered = library
            .materialize(&QueueContext::Tracks {
                keys: vec!["vid-1".into()],
            })
            .await
            .expect_err("nothing can name an unregistered key without a catalog");
        assert_eq!(unregistered.code, api::ErrorCode::NotFound);

        library.register_transient(std::slice::from_ref(&remote));
        let tracks = library
            .materialize(&QueueContext::Tracks {
                keys: vec!["vid-1".into(), "/lib/0.flac".into()],
            })
            .await
            .expect("keys context");
        assert_eq!(tracks.len(), 2, "the catalog row joins the library one");
        assert_eq!(tracks[0].title, "from the catalog");
        assert_eq!(tracks[1].title, "song 0");
    }

    /// Skip explicit filters a queue built from stored rows, not only fetched ones.
    #[tokio::test]
    async fn a_stored_explicit_track_is_skipped_when_queued_from_the_library() {
        let (_dir, library) = seeded_library().await;
        let mut explicit = track(9, "Ada");
        explicit.explicit = true;
        library
            .db
            .upsert_tracks(&config::Source::default(), std::slice::from_ref(&explicit))
            .await
            .expect("store the explicit track");

        let tracks = library
            .materialize(&QueueContext::Tracks {
                keys: vec!["/lib/0.flac".into(), "/lib/9.flac".into()],
            })
            .await
            .expect("keys context");
        assert_eq!(
            tracks.iter().map(|t| t.explicit).collect::<Vec<_>>(),
            [false, true],
            "the flag survives the database"
        );
        let (kept, _) = crate::queue_model::without_explicit(tracks, None);
        assert_eq!(
            kept.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
            ["song 0"]
        );
    }

    fn remote(id: &str) -> Track {
        Track {
            id: reader::TrackId::Server {
                service: config::MusicService::YtMusic,
                item_id: id.into(),
            },
            title: format!("remote {id}"),
            ..track(0, "Someone")
        }
    }

    /// A song played from the catalog is recorded in the history but never stored as a library
    /// row; the history still lists it while the transient cache holds it.
    #[tokio::test]
    async fn recent_tracks_lists_a_catalog_song_the_library_never_stored() {
        let (_dir, library) = seeded_library().await;
        let source = config::Source::default();
        let first = track(0, "Ada");
        for key in [first.id.key().into_owned(), "vid-1".to_owned()] {
            library
                .db
                .push_recent(&source, &key)
                .await
                .expect("record play");
        }
        let page = Page {
            offset: 0,
            limit: 10,
        };

        let before = library.recent_tracks(page).await.expect("recents");
        assert_eq!(before.items.len(), 1, "an unknown key has nothing to show");

        library.register_transient(&[remote("vid-1")]);
        let after = library.recent_tracks(page).await.expect("recents");
        let titles: Vec<_> = after
            .items
            .iter()
            .map(|track| track.title.as_str())
            .collect();
        assert_eq!(titles, ["remote vid-1", first.title.as_str()]);
    }

    /// Holds one album, playlist and track the library has never seen, and nothing else.
    struct FakeCatalog;

    #[async_trait::async_trait]
    impl crate::catalog::CatalogQueue for FakeCatalog {
        async fn album_tracks(&self, id: &str) -> Result<Vec<Track>, ApiError> {
            match id {
                "MPREalbum" => Ok(vec![remote("a1"), remote("a2")]),
                _ => Err(ApiError::unsupported("album by ref")),
            }
        }

        async fn playlist_tracks(&self, id: &str) -> Result<Vec<Track>, ApiError> {
            match id {
                "PLcommunity" => Ok(vec![remote("p1"), remote("p2"), remote("p3")]),
                _ => Err(ApiError::not_found("that playlist has no tracks to play")),
            }
        }

        async fn track(&self, key: &str) -> Result<Option<Track>, ApiError> {
            Ok((key == "unseen").then(|| remote("unseen")))
        }

        async fn track_radio(&self, _key: &str) -> Result<RadioPage, ApiError> {
            Err(ApiError::unsupported("radio"))
        }

        async fn playlist_radio(&self, _id: &str) -> Result<RadioPage, ApiError> {
            Err(ApiError::unsupported("radio"))
        }

        async fn album_radio(&self, _id: &str) -> Result<RadioPage, ApiError> {
            Err(ApiError::unsupported("radio"))
        }

        async fn artist_radio(&self, _artist: &str) -> Result<RadioPage, ApiError> {
            Err(ApiError::unsupported("radio"))
        }

        async fn mix_radio(&self, _keys: &[String]) -> Result<RadioPage, ApiError> {
            Err(ApiError::unsupported("radio"))
        }

        async fn sonic_path(&self, _from: &str, _to: &str) -> Result<RadioPage, ApiError> {
            Err(ApiError::unsupported("sonic path"))
        }

        async fn more_radio(&self, _cursor: &str) -> Result<RadioPage, ApiError> {
            Err(ApiError::unsupported("radio"))
        }
    }

    async fn library_with_catalog() -> (tempfile::TempDir, LibraryService) {
        let (dir, library) = seeded_library().await;
        library.attach_catalog(Arc::new(FakeCatalog));
        (dir, library)
    }

    fn titles(tracks: &[Track]) -> Vec<&str> {
        tracks.iter().map(|track| track.title.as_str()).collect()
    }

    #[tokio::test]
    async fn a_catalog_album_plays_by_its_id() {
        let (_dir, library) = library_with_catalog().await;

        let tracks = library
            .materialize(&QueueContext::Album {
                id: "MPREalbum".into(),
            })
            .await
            .expect("album the library does not hold");
        assert_eq!(titles(&tracks), ["remote a1", "remote a2"]);

        let held = library
            .materialize(&QueueContext::Album {
                id: "album-1".into(),
            })
            .await
            .expect("album the library holds");
        assert_eq!(
            held.len(),
            2,
            "an album its source cannot list keeps its own songs"
        );

        let missing = library
            .materialize(&QueueContext::Album { id: "nope".into() })
            .await
            .expect_err("a source that cannot look it up has no such album");
        assert_eq!(missing.code, api::ErrorCode::NotFound);
    }

    #[tokio::test]
    async fn an_album_known_from_one_saved_song_plays_whole() {
        let (_dir, library) = library_with_catalog().await;
        let saved = Track {
            title: "remote a2, saved".into(),
            album_id: "MPREalbum".into(),
            ..remote("a2")
        };
        library
            .db
            .upsert_tracks(&library.query_source(), &[saved])
            .await
            .expect("save one song");

        let queued = library
            .materialize(&QueueContext::Album {
                id: "MPREalbum".into(),
            })
            .await
            .expect("album");
        assert_eq!(titles(&queued), ["remote a1", "remote a2, saved"]);

        let page = Page {
            offset: 0,
            limit: 10,
        };
        let shown = library
            .album_tracks("MPREalbum", page)
            .await
            .expect("album page");
        assert_eq!(shown.total, 2, "the page lists what the queue plays");
    }

    #[test]
    fn a_saved_song_under_another_id_is_not_listed_twice() {
        let saved = Track {
            title: "REMOTE a1".into(),
            ..remote("other-pressing")
        };
        let tracks = whole_album(vec![remote("a1"), remote("a2")], vec![saved, remote("a3")]);
        assert_eq!(titles(&tracks), ["REMOTE a1", "remote a2", "remote a3"]);
    }

    #[test]
    fn a_saved_song_never_stands_in_for_another_of_the_same_title() {
        let interlude = |id: &str| Track {
            title: "Interlude".into(),
            ..remote(id)
        };
        let tracks = whole_album(
            vec![interlude("x1"), interlude("x2")],
            vec![interlude("x2")],
        );
        let keys: Vec<_> = tracks.iter().map(|track| track.id.key()).collect();
        assert_eq!(keys, ["x1", "x2"]);
    }

    #[tokio::test]
    async fn an_unsaved_playlist_plays_by_its_id() {
        let (_dir, library) = library_with_catalog().await;

        let tracks = library
            .materialize(&QueueContext::Playlist {
                id: "PLcommunity".into(),
            })
            .await
            .expect("playlist the library does not hold");
        assert_eq!(titles(&tracks), ["remote p1", "remote p2", "remote p3"]);

        let missing = library
            .materialize(&QueueContext::Playlist { id: "ghost".into() })
            .await
            .expect_err("unknown playlist");
        assert_eq!(missing.code, api::ErrorCode::NotFound);
    }

    #[tokio::test]
    async fn an_unseen_key_is_looked_up_or_refused() {
        let (_dir, library) = library_with_catalog().await;

        let tracks = library
            .materialize(&QueueContext::Tracks {
                keys: vec!["unseen".into(), "/lib/0.flac".into()],
            })
            .await
            .expect("the source names the unseen key");
        assert_eq!(titles(&tracks), ["remote unseen", "song 0"]);

        let refused = library
            .materialize(&QueueContext::Tracks {
                keys: vec!["/lib/0.flac".into(), "nobody".into()],
            })
            .await
            .expect_err("a key no one can name");
        assert_eq!(refused.code, api::ErrorCode::NotFound);
        assert!(refused.message.contains("nobody"), "{}", refused.message);
    }

    #[tokio::test]
    async fn duplicate_track_keys_keep_every_entry_and_their_indices() {
        let (_dir, library) = library_with_catalog().await;
        let library = Arc::new(library);

        let keys = vec![
            "/lib/0.flac".into(),
            "/lib/1.flac".into(),
            "/lib/0.flac".into(),
            "/lib/2.flac".into(),
            "unseen".into(),
            "unseen".into(),
        ];
        let tracks = library
            .materialize(&QueueContext::Tracks { keys: keys.clone() })
            .await
            .expect("duplicate keys materialize");
        assert_eq!(
            titles(&tracks),
            [
                "song 0",
                "song 1",
                "song 0",
                "song 2",
                "remote unseen",
                "remote unseen",
            ]
        );

        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_factory(
            library.clone(),
            player,
            crate::PlaybackServices::default(),
            Arc::new(|_| Some(crate::session::tests::wav_factory(6))),
        );
        session
            .set_queue(api::SetQueueRequest {
                mode: api::QueueMode::Replace,
                context: QueueContext::Tracks { keys },
                start_index: Some(3),
                shuffle: Some(false),
            })
            .await
            .expect("set queue");
        let window = session
            .queue_window(Page::default())
            .await
            .expect("queue window");
        assert_eq!(window.total, 6);
        assert_eq!(window.items[3].track.title, "song 2");
        let state = session.state();
        assert_eq!(state.queue.index, Some(3));
        assert_eq!(
            state.track.as_ref().map(|track| track.title.as_str()),
            Some("song 2")
        );
    }

    /// Offline mode on a source across the internet lists only songs with a copy here, and its search never leaves the library.
    #[tokio::test]
    async fn offline_mode_lists_only_songs_with_a_copy() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("test.db")).await.expect("db");
        let yt = config::Source::Server("yt".into());
        let songs: Vec<Track> = ["kept", "downloaded", "gone"]
            .iter()
            .enumerate()
            .map(|(n, id)| Track {
                album_id: format!("album-{n}"),
                ..remote(id)
            })
            .collect();
        database.upsert_tracks(&yt, &songs).await.expect("seed");
        database
            .set_playlist_tracks(
                &yt,
                "mix",
                &[
                    "gone".into(),
                    "kept".into(),
                    "downloaded".into(),
                    "kept".into(),
                ],
            )
            .await
            .expect("playlist");
        let download = dir.path().join("downloaded.webm");
        std::fs::write(&download, b"audio").expect("a download");
        database
            .set_offline_track("downloaded", Some(&download.to_string_lossy()))
            .await
            .expect("registered");
        let cache = crate::OfflineCache::load(
            &database,
            dir.path().join("cache"),
            &config::Settings::default(),
        )
        .await
        .expect("cache");
        cache
            .store(
                "kept",
                "yt",
                server::stream::stream_buffer::Captured {
                    bytes: b"audio".to_vec(),
                    content_type: Some("audio/webm".into()),
                },
            )
            .await
            .expect("cached");
        let offline = crate::OfflineIndex::load(&database)
            .await
            .expect("index")
            .with_cache(cache);
        let library = Arc::new(LibraryService::new(
            database,
            yt.clone(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.path().join("covers"),
        ));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_player(
            library.clone(),
            player,
            crate::PlaybackServices {
                sources: Arc::new(server::sources::Sources {
                    active: yt,
                    ..Default::default()
                }),
                offline: offline.clone(),
                ..Default::default()
            },
        );
        library.attach_session(session.clone());
        let catalog = crate::CatalogService::new(library.db.clone(), session, library.clone());
        let titles = async |filter: TrackFilter| -> Vec<String> {
            let page = library.tracks(filter, Page::default()).await.expect("page");
            assert_eq!(page.total as usize, page.items.len());
            let mut titles: Vec<String> = page.items.into_iter().map(|row| row.title).collect();
            titles.sort();
            titles
        };
        assert_eq!(titles(TrackFilter::default()).await.len(), 3);
        let filtered = TrackFilter {
            offline: Some(true),
            ..TrackFilter::default()
        };
        assert_eq!(
            titles(filtered).await,
            ["remote downloaded", "remote kept"],
            "the filter works with offline mode off too"
        );

        offline.set_offline_mode(true);

        assert_eq!(
            titles(TrackFilter::default()).await,
            ["remote downloaded", "remote kept"]
        );
        let without = TrackFilter {
            offline: Some(false),
            ..TrackFilter::default()
        };
        assert!(titles(without).await.is_empty());
        let rows = library
            .tracks(TrackFilter::default(), Page::default())
            .await
            .expect("page")
            .items;
        let kept = rows.iter().find(|row| row.key == "kept").expect("kept");
        assert!(kept.cached && !kept.offline);
        let downloaded = rows
            .iter()
            .find(|row| row.key == "downloaded")
            .expect("downloaded");
        assert!(downloaded.offline && !downloaded.cached);
        let album = library
            .album_tracks("album-2", Page::default())
            .await
            .expect("album");
        assert_eq!(album.total, 0, "gone has no copy");
        let found = library.search("remote").await.expect("search");
        assert_eq!(found.tracks.len(), 2);
        let keyed = library
            .tracks_by_keys(&["gone".to_string(), "kept".to_string()])
            .await
            .expect("by key");
        assert_eq!(keyed.len(), 1);
        let playlist = library
            .materialize(&QueueContext::Playlist { id: "mix".into() })
            .await
            .expect("offline playlist");
        assert_eq!(
            self::titles(&playlist),
            ["remote kept", "remote downloaded", "remote kept"]
        );

        let refused = catalog.catalog(None).await.expect_err("no live home");
        assert_eq!(refused.reason, Some(api::ErrorReason::OfflineMode));
        let request = |kind, id: &str| api::CatalogDetailRequest::new(kind, id.to_string());
        let refused = catalog
            .detail(request(api::CatalogItemKind::Album, "MPREalbum"))
            .await
            .expect_err("no live album");
        assert_eq!(refused.reason, Some(api::ErrorReason::OfflineMode));
        let artist = library
            .artists(api::ArtistQuery::default(), Page::default())
            .await
            .expect("artists")
            .artists
            .into_iter()
            .next()
            .expect("an artist with a copy");
        let page = catalog
            .detail(request(api::CatalogItemKind::Artist, &artist.key))
            .await
            .expect("the library's artist page");
        let mut shown: Vec<String> = page.tracks.into_iter().map(|row| row.title).collect();
        shown.sort();
        assert_eq!(shown, ["remote downloaded", "remote kept"]);
        let refused = catalog
            .detail(request(api::CatalogItemKind::Artist, "UCnowhere"))
            .await
            .expect_err("an artist the library does not file");
        assert_eq!(refused.reason, Some(api::ErrorReason::OfflineMode));
    }

    /// A plugin reads the audio of a catalog track the database has never seen,
    /// once it is downloaded; a key nothing has made known is still no path.
    #[tokio::test]
    async fn audio_file_finds_the_copy_of_a_transient_track() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("test.db")).await.expect("db");
        let yt = config::Source::Server("yt".into());
        let download = dir.path().join("vid-1.webm");
        std::fs::write(&download, b"audio").expect("a download");
        let offline = crate::OfflineIndex::load(&database).await.expect("index");
        offline
            .set(
                &database,
                "vid-1",
                Some(download.to_string_lossy().into_owned()),
            )
            .await
            .expect("registered");
        let library = Arc::new(LibraryService::new(
            database,
            yt.clone(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.path().join("covers"),
        ));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_player(
            library.clone(),
            player,
            crate::PlaybackServices {
                sources: Arc::new(server::sources::Sources {
                    active: yt,
                    ..Default::default()
                }),
                offline,
                ..Default::default()
            },
        );
        library.attach_session(session);

        library.register_transient(&[remote("vid-1")]);

        assert_eq!(
            library.audio_file("vid-1").await.expect("read"),
            Some(download)
        );
        assert_eq!(library.audio_file("unknown").await.expect("read"), None);
    }

    #[tokio::test]
    async fn offline_mode_materialize_filters_album_artist_and_genre() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("offline_mat.db"))
            .await
            .expect("db");
        let yt = config::Source::Server("yt".into());
        let mut online_only = remote("online-1");
        online_only.album_id = "alb-1".into();
        online_only.artist = "Ada".into();
        online_only.artists = vec!["Ada".into()];
        let mut downloaded = remote("dl-1");
        downloaded.album_id = "alb-1".into();
        downloaded.artist = "Ada".into();
        downloaded.artists = vec!["Ada".into()];
        let mut remote_only_album = remote("online-2");
        remote_only_album.album_id = "alb-2".into();
        remote_only_album.artist = "Boris".into();
        remote_only_album.artists = vec!["Boris".into()];

        database
            .upsert_albums(
                &yt,
                &[
                    reader::Album {
                        id: "alb-1".into(),
                        title: "Mixed".into(),
                        artist: "Ada".into(),
                        genre: "Synth".into(),
                        year: 2024,
                        cover_path: None,
                        manual_cover: false,
                        artist_id: None,
                        artist_key: None,
                    },
                    reader::Album {
                        id: "alb-2".into(),
                        title: "OnlineOnly".into(),
                        artist: "Boris".into(),
                        genre: "Jazz".into(),
                        year: 2024,
                        cover_path: None,
                        manual_cover: false,
                        artist_id: None,
                        artist_key: None,
                    },
                ],
            )
            .await
            .expect("albums");
        database
            .upsert_tracks(&yt, &[online_only, downloaded, remote_only_album])
            .await
            .expect("tracks");

        let dl_file = dir.path().join("dl-1.webm");
        std::fs::write(&dl_file, b"audio").expect("dl");
        let offline = crate::OfflineIndex::load(&database).await.expect("index");
        offline.set_active_source(yt.as_str());
        offline
            .set_for(
                &database,
                &yt,
                "dl-1",
                Some(dl_file.to_string_lossy().into_owned()),
            )
            .await
            .expect("set dl");
        offline.set_offline_mode(true);

        let library = Arc::new(LibraryService::new(
            database.clone(),
            yt.clone(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.path().join("covers"),
        ));
        let mut server = config::MusicServer::new_with_service(
            "YouTube Music".into(),
            "https://music.youtube.com".into(),
            config::MusicService::YtMusic,
        );
        server.id = Some("yt".into());
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_player(
            library.clone(),
            player,
            crate::PlaybackServices {
                sources: Arc::new(server::sources::Sources {
                    active: yt.clone(),
                    server: Some(server),
                    ..Default::default()
                }),
                offline,
                ..Default::default()
            },
        );
        library.attach_session(session);

        // Mixed album keeps only downloaded track.
        let alb_tracks = library
            .materialize(&QueueContext::Album { id: "alb-1".into() })
            .await
            .expect("mixed album");
        assert_eq!(alb_tracks.len(), 1);
        assert_eq!(alb_tracks[0].id.key(), "dl-1");

        // Online-only album is refused in offline mode.
        let err = library
            .materialize(&QueueContext::Album { id: "alb-2".into() })
            .await
            .expect_err("online-only album refused");
        assert_eq!(err.reason, Some(api::ErrorReason::OfflineMode));

        // Artist and genre also filter to offline copies and refuse when none remain.
        let ada_key = database
            .artists(&yt)
            .await
            .unwrap()
            .into_iter()
            .find(|a| a.name == "Ada")
            .unwrap()
            .key;
        let boris_key = database
            .artists(&yt)
            .await
            .unwrap()
            .into_iter()
            .find(|a| a.name == "Boris")
            .unwrap()
            .key;
        let artist_tracks = library
            .materialize(&QueueContext::Artist { artist: ada_key })
            .await
            .expect("ada");
        assert_eq!(artist_tracks.len(), 1);
        assert_eq!(artist_tracks[0].id.key(), "dl-1");
        let err = library
            .materialize(&QueueContext::Artist { artist: boris_key })
            .await
            .expect_err("boris refused");
        assert_eq!(err.reason, Some(api::ErrorReason::OfflineMode));

        let genre_tracks = library
            .materialize(&QueueContext::Genre {
                name: "Synth".into(),
            })
            .await
            .expect("synth");
        assert_eq!(genre_tracks.len(), 1);
        assert_eq!(genre_tracks[0].id.key(), "dl-1");
        let err = library
            .materialize(&QueueContext::Genre {
                name: "Jazz".into(),
            })
            .await
            .expect_err("jazz refused");
        assert_eq!(err.reason, Some(api::ErrorReason::OfflineMode));
    }

    #[tokio::test]
    async fn local_track_with_cached_miss_picks_up_newly_added_local_lyrics() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("local_lyrics_cache.db"))
            .await
            .expect("db");
        let source = config::Source::default();
        let audio_path = dir.path().join("fresh_song.wav");
        std::fs::write(&audio_path, b"RIFF").expect("audio");
        let key = audio_path.to_string_lossy().into_owned();

        let track = Track {
            id: reader::TrackId::Local(audio_path.clone()),
            cover: None,
            album_id: "alb-local-1".into(),
            title: "Fresh Song".into(),
            artist: "Local Artist".into(),
            album: "Local Album".into(),
            duration: 120,
            khz: 44_100,
            bitrate: 1_411,
            bit_depth: 16,
            bpm: None,
            track_number: Some(1),
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            artists: vec!["Local Artist".into()],
            credits: Vec::new(),
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        };
        database
            .upsert_tracks(&source, std::slice::from_ref(&track))
            .await
            .expect("track");

        let library = Arc::new(LibraryService::new(
            database.clone(),
            source,
            Arc::new(radio::registry::StationRegistry::default()),
            dir.path().join("covers"),
        ));

        let config = library.current_config();
        let request = server::lyrics::LyricsRequest::new(
            &track.artist,
            &track.title,
            &track.album,
            track.duration,
            track.id.uid(),
        )
        .prefer_local(config.lyrics.prefer_local_lyrics)
        .prefer_word_sync(config.lyrics.prefer_word_synced_lyrics)
        .providers(config.lyrics.lyrics_providers.clone())
        .find_sidecar();
        let cache_key = request.cache_key();
        database
            .cache_lyrics(&cache_key, None)
            .await
            .expect("cache miss");
        server::lyrics::prime(&cache_key, None);

        let before = library.lyrics(&key, None).await;
        assert!(before.is_err());

        std::fs::write(
            audio_path.with_extension("lrc"),
            "[00:01.00]First local line\n[00:04.00]Second local line\n",
        )
        .expect("lrc");

        let after = library
            .lyrics(&key, None)
            .await
            .expect("newly added local lyrics should bypass cached miss");
        assert_eq!(after.synced.len(), 2);
        assert_eq!(after.synced[0].text, "First local line");
        assert_eq!(after.synced[1].text, "Second local line");
    }

    #[tokio::test]
    async fn local_cached_miss_schedules_word_sync_upgrade_on_first_request_when_online() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("local_lyrics_upgrade.db"))
            .await
            .expect("db");
        let source = config::Source::default();
        let offline_audio = dir.path().join("offline_upgrade_song.wav");
        let online_audio = dir.path().join("online_upgrade_song.wav");
        std::fs::write(&offline_audio, b"RIFF").expect("offline audio");
        std::fs::write(&online_audio, b"RIFF").expect("online audio");
        std::fs::write(
            offline_audio.with_extension("lrc"),
            "[00:01.00]Offline line\n",
        )
        .expect("offline lrc");
        std::fs::write(
            online_audio.with_extension("lrc"),
            "[00:01.00]Online line\n",
        )
        .expect("online lrc");

        let make_track = |path: &Path, title: &str| Track {
            id: reader::TrackId::Local(path.to_path_buf()),
            cover: None,
            album_id: "alb-local-upgrade".into(),
            title: title.into(),
            artist: "Upgrade Test Artist".into(),
            album: "Upgrade Test Album".into(),
            duration: 120,
            khz: 44_100,
            bitrate: 1_411,
            bit_depth: 16,
            bpm: None,
            track_number: Some(1),
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            artists: vec!["Upgrade Test Artist".into()],
            credits: Vec::new(),
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        };
        let offline_track = make_track(&offline_audio, "Offline Upgrade Song");
        let online_track = make_track(&online_audio, "Online Upgrade Song");
        database
            .upsert_tracks(&source, &[offline_track.clone(), online_track.clone()])
            .await
            .expect("tracks");

        let settings = config::Settings {
            lyrics: config::Lyrics {
                prefer_word_synced_lyrics: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let offline = crate::OfflineIndex::load(&database).await.expect("index");
        offline.set_offline_mode(true);

        let library = Arc::new(LibraryService::new(
            database.clone(),
            source.clone(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.path().join("covers"),
        ));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_player(
            library.clone(),
            player,
            crate::PlaybackServices {
                settings: settings.clone(),
                sources: Arc::new(server::sources::Sources {
                    active: source,
                    ..Default::default()
                }),
                offline: offline.clone(),
                ..Default::default()
            },
        );
        library.attach_session(session);

        let cache_key_for = |track: &Track| {
            server::lyrics::LyricsRequest::new(
                &track.artist,
                &track.title,
                &track.album,
                track.duration,
                track.id.uid(),
            )
            .prefer_local(settings.lyrics.prefer_local_lyrics)
            .prefer_word_sync(settings.lyrics.prefer_word_synced_lyrics)
            .providers(settings.lyrics.lyrics_providers.clone())
            .find_sidecar()
            .cache_key()
        };

        let offline_cache_key = cache_key_for(&offline_track);
        database
            .cache_lyrics(&offline_cache_key, None)
            .await
            .expect("cache offline miss");
        server::lyrics::prime(&offline_cache_key, None);

        let offline_res = library
            .lyrics(&offline_track.id.key(), None)
            .await
            .expect("offline local lyrics");
        assert_eq!(offline_res.synced.len(), 1);
        assert!(!lyrics_cache::upgrade_scheduled(&offline_cache_key));

        offline.set_offline_mode(false);
        let online_cache_key = cache_key_for(&online_track);
        database
            .cache_lyrics(&online_cache_key, None)
            .await
            .expect("cache online miss");
        server::lyrics::prime(&online_cache_key, None);

        let online_res = library
            .lyrics(&online_track.id.key(), None)
            .await
            .expect("online local lyrics");
        assert_eq!(online_res.synced.len(), 1);
        assert!(lyrics_cache::upgrade_scheduled(&online_cache_key));
    }

    fn silent_wav() -> Vec<u8> {
        let samples = [0u8; 1600];
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8_000u32.to_le_bytes());
        wav.extend_from_slice(&16_000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(&samples);
        wav
    }

    fn tiny_png(rgb: [u8; 3]) -> Vec<u8> {
        let mut img = image::RgbImage::new(1, 1);
        img.put_pixel(0, 0, image::Rgb(rgb));
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .expect("encode png");
        bytes
    }

    async fn run_local_scan(
        library: &Arc<LibraryService>,
        session: &SessionHandle,
        config: &config::Settings,
    ) {
        let runner = JobRunner::new(session.clone());
        let (done_tx, done_rx) = tokio::sync::oneshot::channel();
        let lib = library.clone();
        let cfg = config.clone();
        runner
            .start(JobKind::Scan, move |ctx| async move {
                let res = lib.run_scan(&ctx, &cfg).await;
                let _ = done_tx.send(res.is_ok());
                res
            })
            .expect("start scan");
        assert!(done_rx.await.expect("scan task finished"));
    }

    #[tokio::test]
    async fn run_scan_clears_deleted_same_stem_cover_and_falls_back_to_album_cover() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("music");
        let loose = root.join("Loose");
        std::fs::create_dir_all(&loose).expect("create folder");

        let audio_a = loose.join("a.wav");
        let same_stem = loose.join("a.jpg");
        let folder_cover = loose.join("cover.jpg");
        std::fs::write(&audio_a, silent_wav()).expect("write a.wav");
        std::fs::write(&same_stem, tiny_png([255, 0, 0])).expect("write a.jpg");
        std::fs::write(&folder_cover, tiny_png([0, 0, 255])).expect("write cover.jpg");

        let database = db::init(&dir.path().join("scan_clear_cover.db"))
            .await
            .expect("db");
        let source = config::Source::default();
        let config = config::Settings {
            library: config::Library {
                local_sources: vec![config::SavedLocalSource::default_library(vec![root])],
                auto_fetch_covers: false,
                ..Default::default()
            },
            ..Default::default()
        };
        let library = Arc::new(LibraryService::new(
            database.clone(),
            source.clone(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.path().join("covers"),
        ));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_player(
            library.clone(),
            player,
            crate::PlaybackServices {
                settings: config.clone(),
                sources: Arc::new(server::sources::Sources {
                    active: source.clone(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        library.attach_session(session.clone());

        run_local_scan(&library, &session, &config).await;

        let key_a = audio_a.to_string_lossy().into_owned();
        let album_id = database
            .tracks_by_keys(&source, std::slice::from_ref(&key_a))
            .await
            .expect("track")
            .into_iter()
            .next()
            .expect("a.wav in db")
            .album_id;
        let folder_cover_str = folder_cover.to_string_lossy().into_owned();
        database
            .update_album_cover_if_not_manual(&source, &album_id, &folder_cover_str)
            .await
            .expect("set folder cover");

        let overrides_before = database
            .track_cover_overrides(&source)
            .await
            .expect("overrides");
        assert_eq!(
            overrides_before.get(&key_a).map(String::as_str),
            Some(same_stem.to_string_lossy().as_ref())
        );

        session
            .set_queue(api::SetQueueRequest {
                mode: api::QueueMode::Replace,
                context: QueueContext::Tracks {
                    keys: vec![key_a.clone()],
                },
                start_index: Some(0),
                shuffle: Some(false),
            })
            .await
            .expect("queue track");
        let queued_before = session.queued_track(&key_a).await.expect("queued before");
        assert_eq!(
            queued_before.cover.as_deref(),
            Some(same_stem.to_string_lossy().as_ref())
        );

        std::fs::remove_file(&same_stem).expect("delete same-stem cover");
        run_local_scan(&library, &session, &config).await;

        let overrides_after = database
            .track_cover_overrides(&source)
            .await
            .expect("overrides after");
        assert!(!overrides_after.contains_key(&key_a));

        let stored_after = database
            .tracks_by_keys(&source, std::slice::from_ref(&key_a))
            .await
            .expect("track after")
            .into_iter()
            .next()
            .expect("a.wav still in db");
        assert_eq!(
            stored_after.cover.as_deref(),
            Some(folder_cover_str.as_str())
        );

        let queued_after = session.queued_track(&key_a).await.expect("queued after");
        assert_eq!(
            queued_after.cover.as_deref(),
            Some(folder_cover_str.as_str())
        );
    }

    #[tokio::test]
    async fn run_scan_repairing_album_cover_preserves_unchanged_per_track_cover_in_queue() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("music");
        let loose = root.join("Loose");
        std::fs::create_dir_all(&loose).expect("create folder");

        let audio_a = loose.join("a.wav");
        let audio_b = loose.join("b.wav");
        std::fs::write(&audio_a, silent_wav()).expect("write a.wav");
        std::fs::write(&audio_b, silent_wav()).expect("write b.wav");
        reader::write_tags(
            &audio_a,
            &reader::TrackEdits {
                title: "Track A".to_string(),
                artist: "Artist".to_string(),
                artists: Vec::new(),
                album: String::new(),
                track_number: None,
                disc_number: None,
                cover: reader::CoverChange::Set(tiny_png([255, 0, 0])),
                ..Default::default()
            },
        )
        .expect("embed art on a.wav");

        let database = db::init(&dir.path().join("scan_repair_album_cover.db"))
            .await
            .expect("db");
        let source = config::Source::default();
        let config = config::Settings {
            library: config::Library {
                local_sources: vec![config::SavedLocalSource::default_library(vec![root])],
                auto_fetch_covers: false,
                ..Default::default()
            },
            ..Default::default()
        };
        let library = Arc::new(LibraryService::new(
            database.clone(),
            source.clone(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.path().join("covers"),
        ));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session = SessionHandle::spawn_with_player(
            library.clone(),
            player,
            crate::PlaybackServices {
                settings: config.clone(),
                sources: Arc::new(server::sources::Sources {
                    active: source.clone(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        library.attach_session(session.clone());

        run_local_scan(&library, &session, &config).await;

        let key_a = audio_a.to_string_lossy().into_owned();
        let key_b = audio_b.to_string_lossy().into_owned();
        let overrides = database
            .track_cover_overrides(&source)
            .await
            .expect("overrides");
        let track_a_cover = overrides
            .get(&key_a)
            .cloned()
            .expect("a.wav per-track cover");

        let album = database
            .albums(&source)
            .await
            .expect("albums")
            .into_iter()
            .next()
            .expect("untitled album");
        let old_album_cover = album.cover_path.expect("initial album cover");
        assert_ne!(
            old_album_cover.to_string_lossy().as_ref(),
            track_a_cover.as_str()
        );

        session
            .set_queue(api::SetQueueRequest {
                mode: api::QueueMode::Replace,
                context: QueueContext::Tracks {
                    keys: vec![key_a.clone(), key_b.clone()],
                },
                start_index: Some(0),
                shuffle: Some(false),
            })
            .await
            .expect("queue tracks");

        std::fs::remove_file(&old_album_cover).expect("delete cached album cover");
        let new_folder_cover = loose.join("folder.jpg");
        std::fs::write(&new_folder_cover, tiny_png([0, 255, 0])).expect("write folder.jpg");
        database
            .update_album_cover_if_not_manual(&source, &album.id, "/nonexistent/stale.jpg")
            .await
            .expect("mark album cover missing");

        run_local_scan(&library, &session, &config).await;

        let queued_a = session.queued_track(&key_a).await.expect("queued a");
        let queued_b = session.queued_track(&key_b).await.expect("queued b");
        let repaired_album = database
            .album(&source, &album.id)
            .await
            .expect("repaired album")
            .expect("album exists");
        let repaired_album_cover = repaired_album
            .cover_path
            .expect("repaired album cover")
            .to_string_lossy()
            .into_owned();

        assert_ne!(repaired_album_cover, track_a_cover);
        assert_eq!(queued_a.cover.as_deref(), Some(track_a_cover.as_str()));
        assert_eq!(
            queued_b.cover.as_deref(),
            Some(repaired_album_cover.as_str())
        );
    }
}
