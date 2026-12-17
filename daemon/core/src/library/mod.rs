//! LibraryService: database-backed track reads and queue materialization.
//!
//! First slice of the daemon's library ownership: read-only queries plus the
//! [`QueueMaterializer`] impl, so "play this album" resolves inside the daemon
//! and the track list never round-trips through a client. Scan, sync, and
//! write paths move in with the job runner.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use api::{ApiError, JobKind, JobRef, Page, QueueContext, Table, TrackFilter, TrackPage};
use reader::Track;
use server::source::RadioPage;
use tokio::sync::watch;

use crate::error::db_error;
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
    transient: std::sync::Mutex<TransientTracks>,
    /// Artists a photo lookup is out for, so a grid re-asking mid-batch does not send the same lookups again.
    artwork_in_flight: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    /// When each source's photos were last swept for, by source.
    photo_sweeps: std::sync::Mutex<HashMap<String, std::time::Instant>>,
    /// Asked for lyrics and radio the sources have none of. Weak, since the
    /// plugins reach back into the library through the API.
    plugins: OnceLock<std::sync::Weak<crate::plugin_integrations::PluginIntegrations>>,
    /// Held across a rating's source and store writes; see `rate_track`.
    rating: tokio::sync::Mutex<()>,
}

/// Tracks that exist but the database has never seen: a browse shelf, a
/// search hit from a remote catalog, a radio mix. Keeping them here is what
/// lets the rest of the API stay key-addressed -- a client queues, hearts or
/// asks for the artwork of a catalog row exactly as it would a library one.
///
/// Bounded and least-recently-registered-out, because the ceiling is however
/// much browsing someone does in one session.
#[derive(Default)]
struct TransientTracks {
    by_key: HashMap<String, Track>,
    order: std::collections::VecDeque<String>,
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
fn lyrics_view(lyrics: server::lyrics::Lyrics, romanize: bool) -> api::LyricsView {
    let to_ms = |seconds: f64| (seconds.max(0.0) * 1000.0) as u64;
    let readings = |lines: &[String]| {
        let readings = server::lyrics::romanize::romanize_lines(lines);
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
            transient: std::sync::Mutex::new(TransientTracks::default()),
            artwork_in_flight: Arc::default(),
            photo_sweeps: std::sync::Mutex::default(),
            plugins: OnceLock::new(),
            rating: tokio::sync::Mutex::default(),
        }
    }

    /// Remember rows that came from the network, so a later request naming
    /// one by key can still resolve it.
    pub fn register_transient(&self, tracks: &[Track]) {
        let mut cache = self
            .transient
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for track in tracks {
            let key = track.id.key().into_owned();
            cache.order.retain(|saved| saved != &key);
            cache.order.push_back(key.clone());
            cache.by_key.insert(key, track.clone());
        }
        while cache.order.len() > MAX_TRANSIENT_TRACKS {
            if let Some(key) = cache.order.pop_front() {
                cache.by_key.remove(&key);
            }
        }
    }

    pub fn transient_track(&self, key: &str) -> Option<Track> {
        self.transient
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .by_key
            .get(key)
            .cloned()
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
        *self
            .station_registry
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = registry.clone();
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
    /// session is attached, the construction-time source before that, and the
    /// pinned snapshot while a recovery attempt replays.
    fn query_source(&self) -> config::Source {
        self.current_sources().active.clone()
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
        let own = source.listen_count_key("");
        let listen_counts = self
            .db
            .listen_counts()
            .await
            .map_err(db_error)?
            .into_iter()
            .filter_map(|(key, count)| {
                if own.is_empty() {
                    (!key.starts_with("local:")).then_some((key, count))
                } else {
                    key.strip_prefix(&own).map(|uid| (uid.to_owned(), count))
                }
            })
            .collect();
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
        .prefer_word_sync(config.lyrics.prefer_word_synced_lyrics);
        if let Some(server) = &sources.server {
            request = request.with_server(
                Some(&server.url),
                server.access_token.as_deref(),
                server.user_id.as_deref(),
            );

            if server.service == config::MusicService::AppleMusic
                && !self.offline().offline_mode()
                && let Some(token) = server.access_token.clone()
                && let Some(catalog_id) = key.strip_prefix("applemusic:")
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
        // `stored`: the answer was looked up before, so it may predate a provider that now has word timing.
        let (lyrics, stored) = match server::lyrics::cached_lyrics_for_request(&request) {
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
            .map(|lyrics| lyrics_view(lyrics, config.lyrics.romanize_lyrics))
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
                let tracks = self
                    .db
                    .album_tracks(&self.query_source(), id)
                    .await
                    .map_err(db_error)?;
                if !tracks.is_empty() {
                    return Ok(tracks);
                }
                let catalog = self.catalog_service().map_err(|_| no_such("album"))?;
                catalog.album_tracks(id).await.map_err(missing_as("album"))
            }
            QueueContext::Artist { artist } => {
                let row = self.artist_row(artist).await?;
                self.db
                    .artist_tracks(&self.query_source(), &row.key, None)
                    .await
                    .map_err(db_error)
            }
            QueueContext::Genre { name } => self
                .db
                .genre_tracks(&self.query_source(), name)
                .await
                .map_err(db_error),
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

    fn register_restored(&self, tracks: &[Track]) {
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
mod tests;
