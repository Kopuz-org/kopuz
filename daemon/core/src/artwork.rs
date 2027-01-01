//! Entity-addressed artwork: clients name a track, album, artist or playlist
//! and get bytes back.
//!
//! One resolution chain per entity, used twice. The `*_cover` functions say
//! where an entity's picture lives; [`ArtworkService::fetch`] turns that into
//! bytes, and the `*_ref` wrappers turn it into the [`ArtworkRef`] a library
//! row advertises. Because both walk the same chain, a row claims a cover
//! exactly when asking for one would produce it -- which is what lets a
//! client draw a placeholder without making a request.
//!
//! The daemon resolves covers because it holds the credentials that sign a
//! Jellyfin or Subsonic image URL, and it proxies remote ones so those URLs
//! never reach a client.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, UNIX_EPOCH};

use api::{ApiError, ArtworkRef, ArtworkSize, ArtworkTarget};
use reader::CoverRef;
use server::cover::Located;
use sha2::{Digest, Sha256};

use crate::session::SessionHandle;

use utils::artwork_image::{
    FULL_MAX, FULL_QUALITY, FULL_REENCODE_THRESHOLD, HQ_MAX, HQ_QUALITY, HQ_REENCODE_THRESHOLD,
    THUMB_MAX, THUMB_QUALITY, shrink_jpeg,
};
const MAX_REMOTE_ARTWORK_BYTES: usize = 32 * 1024 * 1024;
const REMOTE_ARTWORK_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_ARTWORK_REDIRECTS: usize = 10;
/// Cap the resized/proxied artwork disk cache so it cannot grow unbounded.
const MAX_ARTWORK_CACHE_BYTES: u64 = 256 * 1024 * 1024;
/// Evict at most once every N cache writes to amortize directory scans.
const EVICT_EVERY_WRITES: u64 = 64;
/// A cover cached by item id rather than URL never sees its URL change, so it is fetched again after this.
const REMOTE_ARTWORK_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// How many remote covers download at once. A grid of covers otherwise opens a
/// connection per tile, which on HTTP/1.1 servers runs past macOS's 256 open files.
const MAX_CONCURRENT_DOWNLOADS: usize = 16;

type InFlightArtwork = Arc<tokio::sync::OnceCell<Result<(Vec<u8>, &'static str), ApiError>>>;

/// The version an [`ArtworkRef`] carries: a hash of the resolved cover
/// reference, so it changes when and only when the picture would -- a photo
/// search lands, a scan indexes a cover, a server rotates its tag.
///
/// It hashes a stored key (a path, an image tag, an item id), never a signed
/// URL, so a client may cache under it without holding anything secret.
fn version_of(cover: &CoverRef) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    cover.hash(&mut hasher);
    hasher.finish()
}

/// The one place "this entity has no picture" is decided.
fn ref_for(target: ArtworkTarget, cover: CoverRef) -> Option<ArtworkRef> {
    match cover {
        CoverRef::None => None,
        cover => Some(ArtworkRef::new(target, version_of(&cover))),
    }
}

/// Whether `images` already holds a usable portrait for `key` under `source`, so fallback album/track covers are unnecessary.
pub fn has_stored_artist_image(source: &str, key: &str, images: &db::ArtistImages) -> bool {
    artist_cover(source, key, images, None) != CoverRef::None
}

/// An artist's picture: a custom override, then the source's own photo, then the cover of its first album or else its first track.
pub fn artist_cover(
    source: &str,
    key: &str,
    images: &db::ArtistImages,
    fallback: Option<&CoverRef>,
) -> CoverRef {
    artist_cover_inner(source, key, images, fallback, true)
}

/// An artist's picture restricted to custom overrides and source-provided images (excluding web lookups and album/track fallbacks).
pub fn artist_cover_native(source: &str, key: &str, images: &db::ArtistImages) -> CoverRef {
    artist_cover_inner(source, key, images, None, false)
}

fn artist_cover_inner(
    source: &str,
    key: &str,
    images: &db::ArtistImages,
    fallback: Option<&CoverRef>,
    allow_web: bool,
) -> CoverRef {
    let (overrides, photos) = images;
    let identity = (source.to_string(), key.to_string());
    if let Some(path) = overrides.get(&identity) {
        return CoverRef::Local(path.clone());
    }
    if let Some(photo) = photos.get(&identity) {
        match photo {
            reader::ArtistImageRef::Local(path) => return CoverRef::Local(path.clone()),
            reader::ArtistImageRef::Remote(url)
                if !server::artist_photo::is_placeholder_url(url) =>
            {
                return match CoverRef::parse(url) {
                    CoverRef::None | CoverRef::Local(_) => CoverRef::EmbeddedUrl(url.clone()),
                    typed => typed,
                };
            }
            reader::ArtistImageRef::Web(url)
                if allow_web && !server::artist_photo::is_placeholder_url(url) =>
            {
                return match CoverRef::parse(url) {
                    CoverRef::None | CoverRef::Local(_) => CoverRef::EmbeddedUrl(url.clone()),
                    typed => typed,
                };
            }
            reader::ArtistImageRef::Remote(_) | reader::ArtistImageRef::Web(_) => {}
        }
    }
    fallback.cloned().unwrap_or(CoverRef::None)
}

/// A playlist's cover: an explicit one, then the server's image tag, then the
/// first track's art. Only the daemon can sign the middle one.
pub fn playlist_cover(
    playlist: &reader::models::Playlist,
    server: Option<&config::MusicServer>,
    first_track: Option<&reader::Track>,
) -> CoverRef {
    if let Some(path) = playlist.cover_path.as_ref() {
        let explicit = CoverRef::parse(&path.to_string_lossy());
        if explicit != CoverRef::None {
            return explicit;
        }
    }
    if let (Some(tag), Some(server)) = (playlist.image_tag.as_ref(), server) {
        let tagged = CoverRef::remote_item(server.service, &playlist.id, Some(tag));
        if tagged != CoverRef::None {
            return tagged;
        }
    }
    first_track.map_or(CoverRef::None, CoverRef::for_track)
}

pub fn album_cover(album: &reader::Album) -> CoverRef {
    match album.cover_path.as_ref() {
        Some(path) => CoverRef::parse(&path.to_string_lossy()),
        None => CoverRef::None,
    }
}

/// A ref for a picture the daemon holds only a URL for -- a browse tile, a
/// station icon. Versioned by the URL, so a changed image is a changed ref.
pub fn url_ref(target: ArtworkTarget, url: &str) -> ArtworkRef {
    ArtworkRef::new(target, version_of(&CoverRef::EmbeddedUrl(url.to_string())))
}

/// Versioned by account, so signing in as someone else is a new picture.
pub fn account_ref(source_id: &str, account: &str) -> ArtworkRef {
    ArtworkRef::new(
        ArtworkTarget::Account(source_id.to_string()),
        version_of(&CoverRef::EmbeddedUrl(format!(
            "account:{source_id}:{account}"
        ))),
    )
}

pub fn track_ref(track: &reader::Track) -> Option<ArtworkRef> {
    ref_for(
        ArtworkTarget::Track(track.id.key().into_owned()),
        CoverRef::for_track(track),
    )
}

pub fn album_ref(album: &reader::Album) -> Option<ArtworkRef> {
    ref_for(ArtworkTarget::Album(album.id.clone()), album_cover(album))
}

pub fn artist_ref(
    artist: &db::ArtistRow,
    source: &config::Source,
    images: &db::ArtistImages,
    fallback: Option<&CoverRef>,
) -> Option<ArtworkRef> {
    ref_for(
        ArtworkTarget::Artist(artist.key.clone()),
        artist_cover(source.as_str(), &artist.key, images, fallback),
    )
}

pub fn artist_ref_native(
    artist: &db::ArtistRow,
    source: &config::Source,
    images: &db::ArtistImages,
) -> Option<ArtworkRef> {
    ref_for(
        ArtworkTarget::Artist(artist.key.clone()),
        artist_cover_native(source.as_str(), &artist.key, images),
    )
}

pub fn playlist_ref(
    playlist: &reader::models::Playlist,
    server: Option<&config::MusicServer>,
    first_track: Option<&reader::Track>,
) -> Option<ArtworkRef> {
    ref_for(
        ArtworkTarget::Playlist(playlist.id.clone()),
        playlist_cover(playlist, server, first_track),
    )
}

pub struct ArtworkService {
    db: db::Db,
    session: SessionHandle,
    library: OnceLock<Arc<crate::library::LibraryService>>,
    catalog: OnceLock<Arc<crate::catalog::CatalogService>>,
    radio: OnceLock<Arc<crate::radio::RadioService>>,
    cache_dir: PathBuf,
    http: reqwest::Client,
    downloads: tokio::sync::Semaphore,
    /// Deduplicates concurrent resizes/downloads for the same cache key.
    in_flight: Mutex<HashMap<String, InFlightArtwork>>,
    cache_writes: AtomicU64,
}

#[derive(Debug)]
pub struct ArtworkPayload {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
}

fn sniff_content_type(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.len() > 11 && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

fn hash_name(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    let mut name = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(name, "{byte:02x}");
    }
    name
}

/// What a proxied cover is cached under: its URL, unless signing salts that afresh on every request.
fn remote_cache_name(server: Option<&config::MusicServer>, cover: &CoverRef, url: &str) -> String {
    match cover {
        CoverRef::SubsonicItem { item_id } => {
            let server = server.map_or("", |server| server.url.as_str());
            hash_name(&format!("subsonic|{server}|{item_id}"))
        }
        _ => hash_name(url),
    }
}

/// Delete the oldest cached artwork files once `dir` exceeds `max_bytes`.
fn evict_disk_cache(dir: &Path, max_bytes: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total: u64 = 0;
    const STALE_PART_AGE: Duration = Duration::from_secs(10 * 60);
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.starts_with("part-"))
        {
            if meta
                .modified()
                .ok()
                .and_then(|m| m.elapsed().ok())
                .is_some_and(|age| age >= STALE_PART_AGE)
            {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        let len = meta.len();
        total = total.saturating_add(len);
        let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
        files.push((path, len, mtime));
    }
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(_, _, mtime)| *mtime);
    for (path, len, _) in files {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Applies the shared resize policy to a fetched remote cover, the way
/// `local_payload` does to one off disk. A cover that will not decode is
/// served as it arrived, which is what the local path does too.
async fn resize_remote(raw: Vec<u8>, size: ArtworkSize) -> (Vec<u8>, &'static str) {
    if raw.len() <= untouched_below(size) {
        let sniffed = sniff_content_type(&raw);
        return (raw, sniffed);
    }
    let for_shrink = raw.clone();
    match tokio::task::spawn_blocking(move || {
        shrink_jpeg(&for_shrink, max_edge(size), quality(size))
    })
    .await
    .ok()
    .flatten()
    {
        Some(shrunk) => (shrunk, "image/jpeg"),
        None => {
            let sniffed = sniff_content_type(&raw);
            (raw, sniffed)
        }
    }
}

fn size_name(size: ArtworkSize) -> &'static str {
    match size {
        ArtworkSize::Thumb => "thumb",
        ArtworkSize::Hq => "hq",
        ArtworkSize::Full => "full",
    }
}

fn max_edge(size: ArtworkSize) -> u32 {
    match size {
        ArtworkSize::Thumb => THUMB_MAX,
        ArtworkSize::Hq => HQ_MAX,
        ArtworkSize::Full => FULL_MAX,
    }
}

fn quality(size: ArtworkSize) -> u8 {
    match size {
        ArtworkSize::Thumb => THUMB_QUALITY,
        ArtworkSize::Hq => HQ_QUALITY,
        ArtworkSize::Full => FULL_QUALITY,
    }
}

/// An original no larger than this is served as it came.
fn untouched_below(size: ArtworkSize) -> usize {
    match size {
        ArtworkSize::Thumb => 0,
        ArtworkSize::Hq => HQ_REENCODE_THRESHOLD,
        ArtworkSize::Full => FULL_REENCODE_THRESHOLD,
    }
}

impl ArtworkService {
    pub fn new(db: db::Db, session: SessionHandle, cache_dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            db,
            session,
            library: OnceLock::new(),
            catalog: OnceLock::new(),
            radio: OnceLock::new(),
            cache_dir,
            http: utils::http::client(),
            downloads: tokio::sync::Semaphore::new(MAX_CONCURRENT_DOWNLOADS),
            in_flight: Mutex::new(HashMap::new()),
            cache_writes: AtomicU64::new(0),
        })
    }

    /// Late-bound, because these services are built alongside this one.
    /// Without them, a browse tile or a station icon has no picture.
    pub fn attach_library(&self, library: Arc<crate::library::LibraryService>) {
        let _ = self.library.set(library);
    }

    pub fn attach_catalog(&self, catalog: Arc<crate::catalog::CatalogService>) {
        let _ = self.catalog.set(catalog);
    }

    pub fn attach_radio(&self, radio: Arc<crate::radio::RadioService>) {
        let _ = self.radio.set(radio);
    }

    pub async fn fetch(
        &self,
        target: &ArtworkTarget,
        size: ArtworkSize,
    ) -> Result<ArtworkPayload, ApiError> {
        let sources = self.session.sources();
        let cover = self.cover_for(target, &sources).await?;
        self.fetch_cover(sources.server.as_ref(), cover, size).await
    }

    pub(crate) async fn fetch_cover(
        &self,
        server: Option<&config::MusicServer>,
        cover: CoverRef,
        size: ArtworkSize,
    ) -> Result<ArtworkPayload, ApiError> {
        let width = max_edge(size);
        let missing = || ApiError::not_found("no artwork for this entity");
        match server::cover::locate(server, cover.clone(), width).ok_or_else(missing)? {
            Located::File(path) => self.local_payload(&path.to_string_lossy(), size).await,
            Located::Url(url) => {
                let cache_name = remote_cache_name(server, &cover, &url);
                let reach = server.and_then(server::plugins::Reach::of_installed);
                match self
                    .proxied_payload(&url, &cache_name, size, reach.as_ref())
                    .await
                {
                    Ok(payload) => Ok(payload),
                    Err(error)
                        if error.code == api::ErrorCode::SourceAuthExpired
                            && matches!(cover, CoverRef::SubsonicItem { .. }) =>
                    {
                        let Some(subsonic) = server.filter(|s| {
                            matches!(
                                s.service,
                                config::MusicService::Subsonic | config::MusicService::Custom
                            )
                        }) else {
                            return Err(error);
                        };
                        if server::subsonic::url_has_legacy_password(&url)
                            || !server::subsonic::mark_legacy_auth(&subsonic.url)
                        {
                            return Err(error);
                        }
                        let Located::Url(retry_url) =
                            server::cover::locate(Some(subsonic), cover.clone(), width)
                                .ok_or_else(missing)?
                        else {
                            return Err(error);
                        };
                        let retry_cache = remote_cache_name(Some(subsonic), &cover, &retry_url);
                        self.proxied_payload(&retry_url, &retry_cache, size, reach.as_ref())
                            .await
                    }
                    Err(error) => Err(error),
                }
            }
        }
    }

    /// Load the entity and walk its cover chain -- the same chain the `*_ref`
    /// functions walk when a row advertises artwork.
    async fn cover_for(
        &self,
        target: &ArtworkTarget,
        sources: &server::sources::Sources,
    ) -> Result<CoverRef, ApiError> {
        let db_error = |error: db::DbError| ApiError::internal(format!("database error: {error}"));
        let active = &sources.active;
        match target {
            ArtworkTarget::Track(key) => Ok(CoverRef::for_track(&self.track(key, active).await?)),
            ArtworkTarget::Album(id) => {
                let album = self
                    .db
                    .album(active, id)
                    .await
                    .map_err(db_error)?
                    .ok_or_else(|| ApiError::not_found("unknown album id"))?;
                Ok(album_cover(&album))
            }
            ArtworkTarget::Artist(key) => {
                let artist = crate::artist_row::require(&self.db, active, key).await?;
                let images = self.db.artist_images().await.map_err(db_error)?;
                if sources.service_for(active) == Some(config::MusicService::Jellyfin) {
                    return Ok(artist_cover_native(active.as_str(), &artist.key, &images));
                }
                let fallback = if !has_stored_artist_image(active.as_str(), &artist.key, &images) {
                    self.db
                        .artist_fallback_cover(active, &artist.key)
                        .await
                        .map_err(db_error)?
                } else {
                    None
                };
                Ok(artist_cover(
                    active.as_str(),
                    &artist.key,
                    &images,
                    fallback.as_ref(),
                ))
            }
            ArtworkTarget::Playlist(id) => {
                let store = self.db.load_playlists(active).await.map_err(db_error)?;
                let playlist = store
                    .playlists
                    .iter()
                    .find(|playlist| &playlist.id == id)
                    .ok_or_else(|| ApiError::not_found("unknown playlist id"))?;
                let first = match playlist.tracks.first() {
                    Some(key) => self.track(key, active).await.ok(),
                    None => None,
                };
                Ok(playlist_cover(
                    playlist,
                    sources.server.as_ref(),
                    first.as_ref(),
                ))
            }

            ArtworkTarget::Catalog(id) => self
                .catalog
                .get()
                .and_then(|catalog| catalog.thumbnail(id))
                .map(CoverRef::EmbeddedUrl)
                .ok_or_else(|| ApiError::not_found("no artwork for this catalog item")),
            // Only the active source's listing hands out an avatar ref.
            ArtworkTarget::Account(id) => {
                if id != active.as_str() {
                    return Err(ApiError::not_found("no picture for that account"));
                }
                server::source::active(self.db.clone(), sources)
                    .account_avatar()
                    .await
                    .map_err(|error| {
                        ApiError::new(api::ErrorCode::SourceUnreachable, error.to_string())
                    })?
                    .map(CoverRef::EmbeddedUrl)
                    .ok_or_else(|| ApiError::not_found("the account has no picture"))
            }
            ArtworkTarget::Station(id) => {
                let radio = self
                    .radio
                    .get()
                    .ok_or_else(|| ApiError::unsupported("this daemon runs without radio"))?;
                radio
                    .artwork_url(id)
                    .await
                    .map(CoverRef::EmbeddedUrl)
                    .ok_or_else(|| ApiError::not_found("no artwork for this station"))
            }
        }
    }

    /// A track the library holds, or one the session is playing that came
    /// from a live listing the database has never seen.
    async fn track(&self, key: &str, active: &config::Source) -> Result<reader::Track, ApiError> {
        let found = self
            .db
            .tracks_by_keys(active, &[key.to_string()])
            .await
            .map_err(|error| ApiError::internal(format!("database error: {error}")))?
            .into_iter()
            .next();
        if let Some(track) = found {
            return Ok(track);
        }
        if let Some(track) = self
            .library
            .get()
            .and_then(|library| library.transient_track(key))
        {
            return Ok(track);
        }
        self.session
            .queued_track(key)
            .await
            .ok_or_else(|| ApiError::not_found("unknown track key"))
    }

    async fn dedup_build<F>(
        &self,
        key: String,
        build: F,
    ) -> Result<(Vec<u8>, &'static str), ApiError>
    where
        F: std::future::Future<Output = Result<(Vec<u8>, &'static str), ApiError>>,
    {
        let (cell, leader) = {
            let mut map = self
                .in_flight
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            if let Some(existing) = map.get(&key) {
                (existing.clone(), false)
            } else {
                let cell = Arc::new(tokio::sync::OnceCell::new());
                map.insert(key.clone(), cell.clone());
                (cell, true)
            }
        };
        if leader {
            struct Guard<'a> {
                map: &'a Mutex<HashMap<String, InFlightArtwork>>,
                key: String,
            }
            impl Drop for Guard<'_> {
                fn drop(&mut self) {
                    if let Ok(mut map) = self.map.lock() {
                        map.remove(&self.key);
                    }
                }
            }
            let _guard = Guard {
                map: &self.in_flight,
                key,
            };
            cell.get_or_init(|| build).await.clone()
        } else {
            // Wait for the leader to initialize the cell.
            cell.get_or_init(|| async {
                Err(ApiError::internal("artwork leader dropped without result"))
            })
            .await
            .clone()
        }
    }

    async fn write_cache_atomic(&self, cache_path: &Path, bytes: &[u8]) {
        if let Some(parent) = cache_path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        let part = cache_path.with_extension(format!("part-{}", uuid::Uuid::new_v4()));
        if tokio::fs::write(&part, bytes).await.is_ok() {
            if tokio::fs::rename(&part, cache_path).await.is_err() {
                let _ = tokio::fs::remove_file(&part).await;
                return;
            }
            let writes = self.cache_writes.fetch_add(1, Ordering::Relaxed) + 1;
            if writes.is_multiple_of(EVICT_EVERY_WRITES) {
                let dir = self.cache_dir.clone();
                tokio::spawn(async move {
                    let _ = tokio::task::spawn_blocking(move || {
                        evict_disk_cache(&dir, MAX_ARTWORK_CACHE_BYTES)
                    })
                    .await;
                });
            }
        } else {
            let _ = tokio::fs::remove_file(&part).await;
        }
    }

    /// Resized by the shared policy in `utils::artwork_image`, then cached on
    /// disk keyed by `(path, mtime, len)` so replaced covers never serve stale thumbnails.
    async fn local_payload(
        &self,
        path: &str,
        size: ArtworkSize,
    ) -> Result<ArtworkPayload, ApiError> {
        let meta = tokio::fs::metadata(path)
            .await
            .map_err(|_| ApiError::not_found("artwork file missing"))?;
        let mtime_nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0u128, |d| d.as_nanos());
        let len = meta.len();
        let cache_key = format!(
            "{}_{}.jpg",
            size_name(size),
            hash_name(&format!("{path}|{mtime_nanos}|{len}"))
        );
        let cache_path = self.cache_dir.join(&cache_key);
        if let Ok(bytes) = tokio::fs::read(&cache_path).await {
            return Ok(self.payload(bytes, "image/jpeg"));
        }
        let (bytes, content_type) = self
            .dedup_build(cache_key, async {
                if let Ok(bytes) = tokio::fs::read(&cache_path).await {
                    return Ok((bytes, "image/jpeg"));
                }
                let raw = tokio::fs::read(path)
                    .await
                    .map_err(|_| ApiError::not_found("artwork file missing"))?;
                if raw.len() <= untouched_below(size) {
                    let sniffed = sniff_content_type(&raw);
                    return Ok((raw, sniffed));
                }
                let raw_for_shrink = raw.clone();
                match tokio::task::spawn_blocking(move || {
                    shrink_jpeg(&raw_for_shrink, max_edge(size), quality(size))
                })
                .await
                .ok()
                .flatten()
                {
                    Some(shrunk) => {
                        self.write_cache_atomic(&cache_path, &shrunk).await;
                        Ok((shrunk, "image/jpeg"))
                    }
                    None => {
                        let sniffed = sniff_content_type(&raw);
                        Ok((raw, sniffed))
                    }
                }
            })
            .await?;
        Ok(self.payload(bytes, content_type))
    }

    /// Remote covers are fetched daemon-side (the URL may embed credentials)
    /// and cached on disk keyed by the URL, so a client never sees the origin.
    ///
    /// The width handed to `locate` is only a hint a service may ignore, so the
    /// shared resize policy is applied here too rather than trusting the origin.
    async fn proxied_payload(
        &self,
        url: &str,
        cache_name: &str,
        size: ArtworkSize,
        reach: Option<&server::plugins::Reach>,
    ) -> Result<ArtworkPayload, ApiError> {
        // A megabyte for each song opened full-window would soon outgrow every other cover.
        let size = match size {
            ArtworkSize::Full => match self.download(url, size, reach).await {
                Ok((bytes, content_type)) => return Ok(self.payload(bytes, content_type)),
                Err(error) => {
                    tracing::debug!(%error, "no full-size cover; the cached one will do");
                    ArtworkSize::Hq
                }
            },
            size => size,
        };
        let cache_key = format!(
            "remote_{}_{cache_name}",
            if size == ArtworkSize::Hq {
                "hq2"
            } else {
                "thumb"
            },
        );
        let cache_path = self.cache_dir.join(&cache_key);
        let cached = read_cached(&cache_path).await;
        let fresh = tokio::fs::metadata(&cache_path)
            .await
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|written| written.elapsed().ok())
            .is_some_and(|age| age < REMOTE_ARTWORK_TTL);
        if let Some(bytes) = cached.as_ref().filter(|_| fresh || utils::http::offline()) {
            let content_type = sniff_content_type(bytes);
            return Ok(self.payload(bytes.clone(), content_type));
        }
        match self
            .dedup_build(cache_key, async {
                let (bytes, content_type) = self.download(url, size, reach).await?;
                self.write_cache_atomic(&cache_path, &bytes).await;
                Ok((bytes, content_type))
            })
            .await
        {
            Ok((bytes, content_type)) => Ok(self.payload(bytes, content_type)),
            // A stale cover beats none while the server is away.
            Err(error) => match cached {
                Some(bytes) => {
                    let content_type = sniff_content_type(&bytes);
                    Ok(self.payload(bytes, content_type))
                }
                None => Err(error),
            },
        }
    }

    async fn download(
        &self,
        url: &str,
        size: ArtworkSize,
        reach: Option<&server::plugins::Reach>,
    ) -> Result<(Vec<u8>, &'static str), ApiError> {
        let _permit = self
            .downloads
            .acquire()
            .await
            .map_err(|_| ApiError::internal("artwork downloads have shut down"))?;
        let candidates = candidates(url, size);
        let mut last_error = None;
        for candidate in &candidates {
            match self.download_one(candidate, size, reach).await {
                Ok(image) => return Ok(image),
                Err(error) => last_error = Some(error),
            }
        }
        Err(last_error.unwrap_or_else(|| ApiError::not_found("artwork not found")))
    }

    async fn download_one(
        &self,
        url: &str,
        size: ArtworkSize,
        reach: Option<&server::plugins::Reach>,
    ) -> Result<(Vec<u8>, &'static str), ApiError> {
        let mut response = get(&self.http, url, reach)
            .await?
            .error_for_status()
            .map_err(fetch_failed)?;
        if response
            .content_length()
            .is_some_and(|length| length > MAX_REMOTE_ARTWORK_BYTES as u64)
        {
            return Err(ApiError::internal("artwork exceeds the maximum size"));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(fetch_failed)? {
            if bytes.len().saturating_add(chunk.len()) > MAX_REMOTE_ARTWORK_BYTES {
                return Err(ApiError::internal("artwork exceeds the maximum size"));
            }
            bytes.extend_from_slice(&chunk);
        }

        // Kept out of the cache, or the error would be served as a cover for a week.
        if !is_picture(&bytes) {
            if server::subsonic::is_token_auth_error_41_body(&bytes) {
                return Err(ApiError::new(
                    api::ErrorCode::SourceAuthExpired,
                    "Subsonic server requires legacy authentication",
                ));
            }
            return Err(ApiError::not_found(
                "the server answered with an error, not artwork",
            ));
        }
        Ok(resize_remote(bytes, size).await)
    }

    fn payload(&self, bytes: Vec<u8>, content_type: &'static str) -> ArtworkPayload {
        ArtworkPayload {
            bytes,
            content_type,
        }
    }
}

/// Ordered artwork URLs to try: the largest rendition worth having for `size` first, `url` last.
///
/// Sources store the cover their API listed, which is sized for a list. Their
/// image hosts serve larger renditions of it under a predictable name.
fn candidates(url: &str, size: ArtworkSize) -> Vec<String> {
    let mut out = match size {
        ArtworkSize::Thumb => Vec::new(),
        ArtworkSize::Hq => hq_renditions(url).unwrap_or_default(),
        ArtworkSize::Full => full_renditions(url)
            .or_else(|| hq_renditions(url))
            .unwrap_or_default(),
    };
    out.retain(|candidate| candidate != url);
    out.push(url.to_string());
    out
}

fn hq_renditions(url: &str) -> Option<Vec<String>> {
    let parsed = reqwest::Url::parse(url).ok()?;
    match parsed.host_str()? {
        "lh3.googleusercontent.com" | "yt3.googleusercontent.com" | "yt3.ggpht.com" => {
            Some(vec![google_rendition(url, 1200)?])
        }
        "i.ytimg.com" | "i9.ytimg.com" => {
            let mut segments = parsed.path_segments()?;
            if !matches!(segments.next(), Some("vi" | "vi_webp")) {
                return None;
            }
            let video = segments.next().filter(|id| !id.is_empty())?;
            Some(
                ["maxresdefault", "sddefault"]
                    .map(|name| format!("https://i.ytimg.com/vi/{video}/{name}.jpg"))
                    .to_vec(),
            )
        }
        _ => None,
    }
}

fn full_renditions(url: &str) -> Option<Vec<String>> {
    let parsed = reqwest::Url::parse(url).ok()?;
    let host = parsed.host_str()?;
    let (folder, file) = url.rsplit_once('/')?;
    if matches!(
        host,
        "lh3.googleusercontent.com" | "yt3.googleusercontent.com" | "yt3.ggpht.com"
    ) {
        Some(vec![
            google_rendition(url, FULL_MAX)?,
            google_rendition(url, 1200)?,
        ])
    } else if host == "i.scdn.co" {
        // An album cover id starts with its size: 64, 300 and 640 px, then the original.
        let id = ["ab67616d00004851", "ab67616d00001e02", "ab67616d0000b273"]
            .iter()
            .find_map(|size| file.strip_prefix(size))?;
        Some(
            ["ab67616d000082c1", "ab67616d0000b273"]
                .map(|size| format!("{folder}/{size}{id}"))
                .to_vec(),
        )
    } else if host.ends_with(".mzstatic.com") || host.ends_with(".dzcdn.net") {
        // `600x600bb.jpg` and `1000x1000-000000-80-0-0.jpg`; both cap at the original.
        let (width, rest) = file.split_once('x')?;
        let suffix = rest.trim_start_matches(|c: char| c.is_ascii_digit());
        if width.parse::<u32>().is_err() || suffix.len() == rest.len() {
            return None;
        }
        let edge = if host.ends_with(".dzcdn.net") {
            1900
        } else {
            FULL_MAX
        };
        Some(vec![format!("{folder}/{edge}x{edge}{suffix}")])
    } else if host.ends_with(".sndcdn.com") {
        let (name, extension) = file.rsplit_once('.')?;
        let (name, _) = name.rsplit_once('-')?;
        Some(vec![
            format!("{folder}/{name}-original.{extension}"),
            format!("{folder}/{name}-original.png"),
            format!("{folder}/{name}-t1080x1080.{extension}"),
        ])
    } else {
        None
    }
}

/// Google's image hosts take the size as a suffix, and never enlarge.
fn google_rendition(url: &str, edge: u32) -> Option<String> {
    let (image, options) = url.rsplit_once('=')?;
    options
        .starts_with(['w', 's'])
        .then(|| format!("{image}=w{edge}-h{edge}-l90-rj"))
}

/// A cached remote cover. Bytes that are no picture, e.g. an error answer
/// cached before downloads were checked, count as no cover, so they are
/// neither served nor kept as fallback.
async fn read_cached(path: &std::path::Path) -> Option<Vec<u8>> {
    let bytes = tokio::fs::read(path).await.ok()?;
    is_picture(&bytes).then_some(bytes)
}

/// Whether `bytes` are a picture, judged by the bytes alone. Subsonic servers
/// report a bad `getCoverArt` id with HTTP 200 and a JSON or XML error, and a
/// header can be wrong either way: a picture sent as `text/plain` is kept, an
/// error page sent as `image/jpeg` is not.
fn is_picture(bytes: &[u8]) -> bool {
    image::guess_format(bytes).is_ok()
}

/// A client that follows no redirect, for a fetch that checks each hop itself.
fn fetch_failed(error: reqwest::Error) -> ApiError {
    ApiError::internal(format!("artwork fetch failed: {}", error.without_url()))
}

/// The response for `url`. Under a community plugin every remote picture came
/// from it, so the URL and each redirect are held to the hosts it may reach:
/// one stored before the plugin narrowed them is refused, not fetched. Each
/// name resolves through the plugin's guard as its streams do, so an allowed
/// name cannot lead to this machine or its network either.
pub(crate) async fn get(
    http: &reqwest::Client,
    url: &str,
    reach: Option<&server::plugins::Reach>,
) -> Result<reqwest::Response, ApiError> {
    let Some(reach) = reach else {
        let client = if server::subsonic::url_has_legacy_password(url) {
            server::subsonic::legacy_https_client()
        } else {
            http
        };
        return client
            .get(url)
            .timeout(REMOTE_ARTWORK_TIMEOUT)
            .send()
            .await
            .map_err(fetch_failed);
    };
    let outside = || ApiError::internal("artwork is outside the hosts its plugin may reach");
    if !reach.allows(url) {
        return Err(outside());
    }
    let unredirected = utils::http::guarded_builder(reach.stream_guard())
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(fetch_failed)?;
    let mut url = reqwest::Url::parse(url)
        .map_err(|error| ApiError::internal(format!("artwork URL is invalid: {error}")))?;
    for _ in 0..=MAX_ARTWORK_REDIRECTS {
        let response = unredirected
            .get(url.clone())
            .timeout(REMOTE_ARTWORK_TIMEOUT)
            .send()
            .await
            .map_err(fetch_failed)?;
        if !response.status().is_redirection() {
            return Ok(response);
        }
        let next = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|location| location.to_str().ok())
            .and_then(|location| url.join(location).ok())
            .ok_or_else(|| ApiError::internal("artwork redirect names no location"))?;
        if !reach.allows(next.as_str()) {
            return Err(outside());
        }
        if (server::subsonic::url_has_legacy_password(url.as_str())
            || server::subsonic::url_has_legacy_password(next.as_str()))
            && !next.scheme().eq_ignore_ascii_case("https")
        {
            return Err(ApiError::internal(
                "refusing non-https redirect for legacy Subsonic auth",
            ));
        }
        url = next;
    }
    Err(ApiError::internal("artwork redirected too many times"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers each request from `routes` by path, counting what arrives.
    async fn serve_on(
        host: &str,
        routes: Vec<(&'static str, String)>,
    ) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind((host, 0))
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = Arc::clone(&hits);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut request = vec![0u8; 4096];
                let read = stream.read(&mut request).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]).into_owned();
                let path = request.split_whitespace().nth(1).unwrap_or_default();
                let reply = match routes.iter().find(|(route, _)| *route == path) {
                    Some((_, location)) if !location.is_empty() => format!(
                        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    ),
                    Some(_) => {
                        "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                            .to_string()
                    }
                    None => {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_string()
                    }
                };
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        });
        (format!("http://{address}"), hits)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_allowed_name_leading_to_this_machine_is_not_fetched_for_a_plugin() {
        let (local, hits) = serve_on("127.0.0.1", vec![("/x.jpg", String::new())]).await;
        let port = local.rsplit(':').next().expect("port");
        let reach = server::plugins::Reach::from_parts(
            false,
            plugin_host::manifest::Permissions {
                network: vec!["localhost".into()],
                ..Default::default()
            },
            "https://music.example",
        );
        let fetched = get(
            &utils::http::client(),
            &format!("http://localhost:{port}/x.jpg"),
            Some(&reach),
        )
        .await;
        assert!(fetched.is_err());
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// Skipped where 127.0.0.2 is not a loopback address, as on macOS by default.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_plugin_cover_never_leaves_the_plugins_hosts() {
        if std::net::TcpListener::bind(("127.0.0.2", 0)).is_err() {
            return;
        }
        let (elsewhere, elsewhere_hits) =
            serve_on("127.0.0.2", vec![("/x.jpg", String::new())]).await;
        let (allowed, _) = serve_on(
            "127.0.0.1",
            vec![
                ("/moved.jpg", "/cover.jpg".to_string()),
                ("/cover.jpg", String::new()),
                ("/away.jpg", format!("{elsewhere}/x.jpg")),
            ],
        )
        .await;
        let reach = server::plugins::Reach::from_parts(
            false,
            plugin_host::manifest::Permissions {
                network: vec!["$server".into()],
                ..Default::default()
            },
            // An address on this network is reachable only as the plugin's server.
            &allowed,
        );
        let http = utils::http::client();

        let followed = get(&http, &format!("{allowed}/moved.jpg"), Some(&reach))
            .await
            .expect("a redirect on an allowed host is followed");
        assert_eq!(followed.status(), reqwest::StatusCode::OK);

        let refused = get(&http, &format!("{allowed}/away.jpg"), Some(&reach)).await;
        assert!(refused.is_err());
        let denied = get(&http, &format!("{elsewhere}/x.jpg"), Some(&reach)).await;
        assert!(
            denied.is_err(),
            "a stored URL off its hosts is refused outright"
        );
        assert_eq!(
            elsewhere_hits.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "the undeclared host is never asked"
        );

        let unrestricted = get(&http, &format!("{elsewhere}/x.jpg"), None)
            .await
            .expect("without a community plugin the URL is fetched as before");
        assert_eq!(unrestricted.status(), reqwest::StatusCode::OK);
    }

    fn jpeg_of(edge: u32) -> Vec<u8> {
        let image = image::DynamicImage::new_rgb8(edge, edge);
        let mut bytes = Vec::new();
        image
            .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
                &mut bytes, 90,
            ))
            .expect("the encoder writes to a vec");
        bytes
    }

    fn edge_of(bytes: &[u8]) -> u32 {
        image::load_from_memory(bytes)
            .expect("a decodable cover")
            .width()
    }

    #[tokio::test]
    async fn a_remote_thumbnail_is_capped_like_a_local_one() {
        let (bytes, content_type) = resize_remote(jpeg_of(THUMB_MAX * 3), ArtworkSize::Thumb).await;
        assert_eq!(edge_of(&bytes), THUMB_MAX, "a proxied cover is resized too");
        assert_eq!(content_type, "image/jpeg");
    }

    #[tokio::test]
    async fn a_remote_cover_already_small_is_left_alone() {
        let small = THUMB_MAX / 4;
        let (bytes, _) = resize_remote(jpeg_of(small), ArtworkSize::Thumb).await;
        assert_eq!(edge_of(&bytes), small, "shrinking only ever goes down");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_burst_of_remote_covers_opens_a_bounded_number_of_connections() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        const COVERS: usize = MAX_CONCURRENT_DOWNLOADS * 3;
        let root = tempfile::tempdir().expect("tempdir");
        let db = db::init(&root.path().join("library.db")).await.expect("db");
        let library = Arc::new(crate::LibraryService::new(
            db.clone(),
            config::Source::default(),
            Arc::new(radio::registry::StationRegistry::default()),
            root.path().join("covers"),
        ));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("player");
        let session = crate::SessionHandle::spawn_with_player(
            library,
            player,
            crate::PlaybackServices::default(),
        );
        let service = ArtworkService::new(db, session, root.path().join("cache"));

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        let open = Arc::new(AtomicUsize::new(0));
        let most_open = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(tokio::sync::Notify::new());
        let jpeg = Arc::new(jpeg_of(8));
        {
            let (open, most_open, release) = (open.clone(), most_open.clone(), release.clone());
            tokio::spawn(async move {
                while let Ok((mut stream, _)) = listener.accept().await {
                    let now = open.fetch_add(1, Ordering::SeqCst) + 1;
                    most_open.fetch_max(now, Ordering::SeqCst);
                    let (open, release, jpeg) = (open.clone(), release.clone(), jpeg.clone());
                    tokio::spawn(async move {
                        let _ = stream.read(&mut [0u8; 4096]).await;
                        release.notified().await;
                        open.fetch_sub(1, Ordering::SeqCst);
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            jpeg.len()
                        );
                        let _ = stream.write_all(head.as_bytes()).await;
                        let _ = stream.write_all(&jpeg).await;
                        let _ = stream.shutdown().await;
                    });
                }
            });
        }

        let fetches: Vec<_> = (0..COVERS)
            .map(|index| {
                let service = service.clone();
                let cover = CoverRef::EmbeddedUrl(format!("http://{address}/{index}.jpg"));
                tokio::spawn(
                    async move { service.fetch_cover(None, cover, ArtworkSize::Thumb).await },
                )
            })
            .collect();
        tokio::time::timeout(Duration::from_secs(10), async {
            while open.load(Ordering::SeqCst) < MAX_CONCURRENT_DOWNLOADS {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the first downloads connect");
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(open.load(Ordering::SeqCst), MAX_CONCURRENT_DOWNLOADS);

        let releasing = tokio::spawn(async move {
            loop {
                release.notify_waiters();
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        for fetch in fetches {
            fetch.await.expect("join").expect("every cover arrives");
        }
        releasing.abort();
        assert_eq!(most_open.load(Ordering::SeqCst), MAX_CONCURRENT_DOWNLOADS);
    }

    #[test]
    fn a_subsonic_error_answer_is_not_a_cover() {
        // Navidrome answers a bad `getCoverArt` id with 200 and a JSON error.
        let body = br#"{"subsonic-response":{"status":"failed","error":{"code":0}}}"#;
        assert!(!is_picture(body));
        assert!(!is_picture(b"<subsonic-response/>"));
        assert!(is_picture(&jpeg_of(4)));
    }

    #[tokio::test]
    async fn an_error_answer_cached_before_the_check_is_no_cover() {
        let dir = tempfile::tempdir().unwrap();
        let error = dir.path().join("remote_thumb_error");
        let cover = dir.path().join("remote_thumb_cover");
        std::fs::write(&error, br#"{"subsonic-response":{"status":"failed"}}"#).unwrap();
        std::fs::write(&cover, jpeg_of(4)).unwrap();

        assert_eq!(read_cached(&error).await, None);
        assert_eq!(read_cached(&cover).await, Some(jpeg_of(4)));
        assert_eq!(read_cached(&dir.path().join("missing")).await, None);
    }

    #[tokio::test]
    async fn a_cached_body_that_is_no_picture_is_no_cover() {
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("remote_thumb_text");
        std::fs::write(&text, b"Internal server error").unwrap();

        assert_eq!(read_cached(&text).await, None, "plain text is not artwork");
    }

    #[test]
    fn the_body_decides_over_a_wrong_or_missing_header() {
        assert!(!is_picture(
            br#"<?xml version="1.0"?><subsonic-response status="failed"/>"#
        ));
        assert!(!is_picture(b"\n  {\"error\":1}"));
    }

    #[test]
    fn a_body_that_is_no_picture_is_no_cover_whatever_its_header() {
        // Sent as `image/jpeg`. Cached, it would count as none and be fetched again on every request.
        assert!(!is_picture(b"Internal server error"));
    }

    #[tokio::test]
    async fn a_remote_cover_that_will_not_decode_is_served_as_it_arrived() {
        let raw = b"\x89PNG\r\n\x1a\nnot an image".to_vec();
        let (bytes, _) = resize_remote(raw.clone(), ArtworkSize::Thumb).await;
        assert_eq!(bytes, raw, "an undecodable cover still reaches the client");
    }

    fn track_with_cover(cover: Option<&str>) -> reader::Track {
        reader::Track {
            id: reader::TrackId::Local(std::path::PathBuf::from("/lib/art.flac")),
            cover: cover.map(str::to_string),
            album_id: "a".into(),
            title: "art".into(),
            artist: String::new(),
            album: String::new(),
            duration: 60,
            khz: 44,
            bitrate: 320,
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

    #[test]
    fn a_signed_cover_is_cached_under_its_id_not_its_salted_url() {
        let server = config::MusicServer {
            url: "https://sub.example".into(),
            service: config::MusicService::Subsonic,
            ..Default::default()
        };
        let server = Some(&server);
        let cover = CoverRef::SubsonicItem {
            item_id: "al-1".into(),
        };
        assert_eq!(
            remote_cache_name(
                server,
                &cover,
                "https://sub.example/rest/getCoverArt.view?s=a"
            ),
            remote_cache_name(
                server,
                &cover,
                "https://sub.example/rest/getCoverArt.view?s=b"
            ),
        );
        let url = "https://img.example/x.jpg";
        assert_eq!(
            remote_cache_name(server, &CoverRef::EmbeddedUrl(url.into()), url),
            hash_name(url)
        );
    }

    #[test]
    fn content_type_sniffing_recognizes_magic_bytes() {
        assert_eq!(sniff_content_type(b"\x89PNG\r\n\x1a\n"), "image/png");
        assert_eq!(
            sniff_content_type(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            "image/webp"
        );
        assert_eq!(sniff_content_type(b"\xff\xd8\xff\xe0"), "image/jpeg");
    }

    /// A row without a cover advertises nothing, so a client draws the
    /// placeholder instead of asking for a picture that does not exist.
    #[test]
    fn a_row_without_a_cover_advertises_no_artwork() {
        assert!(track_ref(&track_with_cover(None)).is_none());
        assert!(track_ref(&track_with_cover(Some(reader::CoverRef::NO_COVER))).is_none());
        assert!(
            album_ref(&reader::Album {
                id: "al".into(),
                title: String::new(),
                artist: String::new(),
                genre: String::new(),
                year: 0,
                cover_path: None,
                manual_cover: false,
                artist_id: None,
                artist_key: None,
            })
            .is_none()
        );
    }

    #[test]
    fn the_version_follows_the_cover_and_nothing_else() {
        let first = track_ref(&track_with_cover(Some("/music/a.jpg"))).expect("artwork");
        let same = track_ref(&track_with_cover(Some("/music/a.jpg"))).expect("artwork");
        let other = track_ref(&track_with_cover(Some("/music/b.jpg"))).expect("artwork");
        assert_eq!(first.version, same.version, "same cover, same version");
        assert_ne!(first.version, other.version, "new cover, new version");
        assert_eq!(first.target, other.target, "the target is the identity");
    }

    /// The artist chain the grid depends on: an override wins, then the source's photo, then the album or track cover.
    #[test]
    fn artist_art_falls_back_through_override_photo_then_album() {
        let album = &CoverRef::Local(PathBuf::from("/music/band/cover.jpg"));
        let artist_cover = |images, album| artist_cover("srv", "k-band", images, album);
        let identity = ("srv".to_string(), "k-band".to_string());
        let mut overrides = std::collections::HashMap::new();
        let mut photos = std::collections::HashMap::new();
        photos.insert(
            identity.clone(),
            reader::ArtistImageRef::Remote("https://p/band.jpg".into()),
        );
        let images: db::ArtistImages = (overrides.clone(), photos.clone());
        assert_eq!(
            artist_cover(&images, Some(album)),
            CoverRef::EmbeddedUrl("https://p/band.jpg".into())
        );

        overrides.insert(identity, PathBuf::from("/pics/band.png"));
        let images: db::ArtistImages = (overrides, photos);
        assert_eq!(
            artist_cover(&images, Some(album)),
            CoverRef::Local(PathBuf::from("/pics/band.png"))
        );

        let empty: db::ArtistImages = Default::default();
        assert_eq!(artist_cover(&empty, Some(album)), album.clone());
        assert_eq!(artist_cover(&empty, None), CoverRef::None);
    }

    #[test]
    fn a_photo_belongs_to_its_own_artist_and_source() {
        let mut photos = std::collections::HashMap::new();
        let photo = |url: &str| reader::ArtistImageRef::Remote(url.into());
        photos.insert(
            ("a".to_string(), "k1".to_string()),
            photo("https://p/a.jpg"),
        );
        let images: db::ArtistImages = (Default::default(), photos);

        assert_eq!(
            artist_cover("a", "k1", &images, None),
            CoverRef::EmbeddedUrl("https://p/a.jpg".into())
        );
        assert_eq!(artist_cover("a", "k2", &images, None), CoverRef::None);
        assert_eq!(artist_cover("b", "k1", &images, None), CoverRef::None);
    }

    #[test]
    fn evict_disk_cache_trims_oldest_files_to_cap() {
        let dir = tempfile::tempdir().expect("tempdir");
        let f1 = dir.path().join("a.jpg");
        let f2 = dir.path().join("b.jpg");
        let f3 = dir.path().join("c.jpg");
        std::fs::write(&f1, vec![1u8; 100]).expect("write f1");
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&f2, vec![2u8; 100]).expect("write f2");
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&f3, vec![3u8; 100]).expect("write f3");

        evict_disk_cache(dir.path(), 200);

        let kept: Vec<bool> = [f1.exists(), f2.exists(), f3.exists()].into();
        let remaining = kept.iter().filter(|&&b| b).count();
        assert!(
            remaining <= 2,
            "cache should trim down to <= 200 bytes: {kept:?}"
        );
        assert!(f3.exists(), "newest entry stays");
    }
}

/// Whether missing covers are fetched from MusicBrainz.
pub mod settings {
    use api::schema::{FieldKind, FieldSpec, FieldValue, Text, value_of};
    use config::{FetchStrategy, LibraryKey, SettingKey, Settings};

    pub const AUTO_FETCH: &str = "auto_fetch_covers";
    pub const STRATEGY: &str = "cover_fetch_strategy";

    pub fn fields(config: &Settings) -> Vec<FieldSpec> {
        vec![FieldSpec {
            key: AUTO_FETCH.to_string(),
            label: Text::key(AUTO_FETCH),
            kind: FieldKind::Toggle,
            value: Some(config.library.auto_fetch_covers.to_string()),
            config_key: Some(AUTO_FETCH.to_string()),
            ..Default::default()
        }]
    }

    /// The settings keys an answer list would write.
    pub fn written_keys(values: &[FieldValue]) -> Vec<SettingKey> {
        let mut keys = Vec::new();
        if value_of(values, AUTO_FETCH).is_some() {
            keys.push(SettingKey::Library(LibraryKey::AutoFetchCovers));
        }
        if value_of(values, STRATEGY).is_some() {
            keys.push(SettingKey::Library(LibraryKey::CoverFetchStrategy));
        }
        keys
    }

    /// Fold answers in. An absent key is left alone.
    pub fn apply(values: &[FieldValue], config: &mut Settings) {
        if let Some(on) = value_of(values, AUTO_FETCH) {
            config.library.auto_fetch_covers = on == "true";
        }
        if value_of(values, STRATEGY).is_some() {
            config.library.cover_fetch_strategy = FetchStrategy::MusicBrainzOnly;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use api::ArtworkSize;

        #[test]
        fn missing_covers_have_one_provider_and_no_provider_picker() {
            let mut config = Settings::default();
            let fields = fields(&config);
            assert_eq!(fields.len(), 1);
            assert_eq!(fields[0].key, AUTO_FETCH);
            apply(&[FieldValue::new(STRATEGY, "lastfm_only")], &mut config);
            assert_eq!(
                config.library.cover_fetch_strategy,
                FetchStrategy::MusicBrainzOnly
            );
        }

        #[test]
        fn candidates_upgrade_each_host_and_fall_back_to_the_stored_cover() {
            let yt = "https://i.ytimg.com/vi/7pY2y3ABo_Y/hqdefault.jpg?sqp=abc";
            assert_eq!(
                super::super::candidates(yt, ArtworkSize::Hq),
                vec![
                    "https://i.ytimg.com/vi/7pY2y3ABo_Y/maxresdefault.jpg",
                    "https://i.ytimg.com/vi/7pY2y3ABo_Y/sddefault.jpg",
                    yt,
                ]
            );
            assert_eq!(super::super::candidates(yt, ArtworkSize::Thumb), vec![yt]);

            let lh3 = "https://lh3.googleusercontent.com/abc=w226-h226-l90-rj";
            assert_eq!(
                super::super::candidates(lh3, ArtworkSize::Hq),
                vec![
                    "https://lh3.googleusercontent.com/abc=w1200-h1200-l90-rj",
                    lh3,
                ]
            );

            for (stored, largest) in [
                (
                    lh3,
                    "https://lh3.googleusercontent.com/abc=w3000-h3000-l90-rj",
                ),
                (
                    "https://i.scdn.co/image/ab67616d0000b2731234",
                    "https://i.scdn.co/image/ab67616d000082c11234",
                ),
                (
                    "https://is1-ssl.mzstatic.com/image/thumb/a/b.jpg/600x600bb.jpg",
                    "https://is1-ssl.mzstatic.com/image/thumb/a/b.jpg/3000x3000bb.jpg",
                ),
                (
                    "https://cdn-images.dzcdn.net/images/artist/a/1000x1000-000000-80-0-0.jpg",
                    "https://cdn-images.dzcdn.net/images/artist/a/1900x1900-000000-80-0-0.jpg",
                ),
                (
                    "https://i1.sndcdn.com/artworks-a-b-t500x500.jpg",
                    "https://i1.sndcdn.com/artworks-a-b-original.jpg",
                ),
            ] {
                let tried = super::super::candidates(stored, ArtworkSize::Full);
                assert_eq!(tried.first().map(String::as_str), Some(largest));
                assert_eq!(tried.last().map(String::as_str), Some(stored));
            }
            // An artist photo or a server's own cover has no rendition to guess.
            for stored in [
                "https://i.scdn.co/image/ab6761610000e5eb1234",
                "https://music.example.com/rest/getCoverArt.view?id=1&size=3000",
            ] {
                assert_eq!(
                    super::super::candidates(stored, ArtworkSize::Full),
                    vec![stored]
                );
            }
        }

        #[test]
        fn artist_cover_ignores_cached_placeholder_urls() {
            let mut photos = std::collections::HashMap::new();
            photos.insert(
                ("local".to_string(), "k1".to_string()),
                reader::ArtistImageRef::Remote(
                    "https://cdn-images.dzcdn.net/images/artist/d41d8cd98f00b204e9800998ecf8427e/1000x1000-000000-80-0-0.jpg"
                        .into(),
                ),
            );
            let images = (std::collections::HashMap::new(), photos);
            assert_eq!(
                super::super::artist_cover("local", "k1", &images, None),
                reader::CoverRef::None
            );
            let fallback = reader::CoverRef::Local("/covers/solo.jpg".into());
            assert_eq!(
                super::super::artist_cover("local", "k1", &images, Some(&fallback)),
                fallback
            );
        }
    }
}
