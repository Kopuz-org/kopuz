//! Offline downloads with hashed cache paths, partial-file publication, and
//! guarded deletes. Batch progress is reported through the job runner.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use api::{ApiError, JobKind, JobRef, Table};
use server::playback_ref::{PlaybackItemRef, ResolvedStreamRef};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::jobs::{JobCtx, JobRunner};
use crate::session::SessionHandle;

mod rip;

/// Upper bound on a single read from the download stream; a server that
/// accepts the request and then stalls without closing the socket would
/// otherwise leave the job Running forever.
const CHUNK_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// What one requested download is doing, for a progress list.
///
/// Only what a batch is currently working through: finished downloads are
/// answered by [`list`](DownloadsService::list) instead, since a file on disk
/// outlives the job that fetched it.
#[derive(Debug, Clone, Default)]
struct Batch {
    queued: Vec<String>,
    active: Option<String>,
    failed: Vec<String>,
}

pub struct DownloadsService {
    db: db::Db,
    session: SessionHandle,
    cache_dir: PathBuf,
    http: reqwest::Client,
    artwork: OnceLock<Arc<crate::ArtworkService>>,
    /// What the running batch is working through, for a progress list.
    batch: std::sync::Mutex<Batch>,
}

fn safe_extension(extension: &str) -> Result<&str, ApiError> {
    let extension = extension.trim_start_matches('.');
    if extension.is_empty()
        || extension.len() > 8
        || !extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err(ApiError::invalid_input(format!(
            "invalid download extension: {extension:?}"
        )));
    }
    Ok(extension)
}

pub(crate) fn content_type_to_ext(content_type: &str) -> Option<&'static str> {
    let content_type = content_type.split(';').next().unwrap_or("").trim();
    match content_type {
        "audio/mpeg" => Some("mp3"),
        "audio/mp4" | "audio/m4a" | "audio/x-m4a" => Some("m4a"),
        "audio/ogg" | "application/ogg" => Some("ogg"),
        "audio/opus" => Some("opus"),
        "audio/webm" | "video/webm" => Some("webm"),
        "audio/flac" | "audio/x-flac" => Some("flac"),
        "audio/wav" | "audio/x-wav" => Some("wav"),
        "audio/aac" => Some("aac"),
        _ => None,
    }
}

/// Sniff audio container format `(extension, content_type)` from leading bytes.
pub(crate) fn sniff_audio_format(bytes: &[u8]) -> (&'static str, &'static str) {
    if bytes.starts_with(b"fLaC") {
        return ("flac", "audio/flac");
    }
    if bytes.starts_with(b"OggS") {
        if bytes.windows(8).take(64).any(|w| w == b"OpusHead") {
            return ("opus", "audio/opus");
        }
        return ("ogg", "audio/ogg");
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return ("wav", "audio/wav");
    }
    if bytes.starts_with(b"\x1A\x45\xDF\xA3") {
        return ("webm", "audio/webm");
    }
    if bytes.len() >= 8 && &bytes[4..8] == b"ftyp" {
        return ("m4a", "audio/mp4");
    }
    if bytes.starts_with(b"ID3") {
        return ("mp3", "audio/mpeg");
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF {
        // ADTS AAC sync: 0xFFF0 mask with layer bits == 00
        if (bytes[1] & 0xF6) == 0xF0 {
            return ("aac", "audio/aac");
        }
        // MPEG Audio frame sync: 11 set bits with non-zero layer bits
        if (bytes[1] & 0xE0) == 0xE0 && (bytes[1] & 0x06) != 0 {
            return ("mp3", "audio/mpeg");
        }
    }
    ("m4a", "audio/mp4")
}

impl DownloadsService {
    pub fn new(db: db::Db, session: SessionHandle, cache_dir: PathBuf) -> Arc<Self> {
        let http = utils::http::builder()
            .read_timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Arc::new(Self {
            db,
            session,
            cache_dir,
            http,
            artwork: OnceLock::new(),
            batch: std::sync::Mutex::new(Batch::default()),
        })
    }

    pub(crate) fn attach_artwork(&self, artwork: Arc<crate::ArtworkService>) {
        let _ = self.artwork.set(artwork);
    }

    /// Per-item state for a progress list: what is queued, what is being
    /// fetched, and what failed. A finished item leaves this and shows up in
    /// [`Self::list`] instead.
    pub fn statuses(&self) -> Vec<api::DownloadItemStatus> {
        let Ok(batch) = self.batch.lock() else {
            return Vec::new();
        };
        batch
            .active
            .iter()
            .map(|key| api::DownloadItemStatus {
                key: key.clone(),
                state: api::DownloadItemState::Downloading,
            })
            .chain(batch.queued.iter().map(|key| api::DownloadItemStatus {
                key: key.clone(),
                state: api::DownloadItemState::Queued,
            }))
            .chain(batch.failed.iter().map(|key| api::DownloadItemStatus {
                key: key.clone(),
                state: api::DownloadItemState::Failed,
            }))
            .collect()
    }

    /// Item ids with an available offline copy in the active source.
    pub async fn list(&self) -> Vec<String> {
        let active = self.session.sources().active.clone();
        self.session.offline().ids_for(active.as_str())
    }

    /// Derive a cache-local filename scoped by `(source_id, item_id)` without trusting the remote item id.
    fn cache_file_path(
        &self,
        source_id: &str,
        item_id: &str,
        extension: &str,
    ) -> Result<PathBuf, ApiError> {
        let extension = safe_extension(extension)?;
        let mut hasher = Sha256::new();
        hasher.update(source_id.as_bytes());
        hasher.update([0]);
        hasher.update(item_id.as_bytes());
        let digest = hasher.finalize();
        let mut filename = String::with_capacity(digest.len() * 2 + extension.len() + 1);
        for byte in digest {
            let _ = write!(filename, "{byte:02x}");
        }
        filename.push('.');
        filename.push_str(extension);
        Ok(self.cache_dir.join(filename))
    }

    /// Delete only files whose parent resolves to the offline cache.
    fn remove_cache_file(&self, path: &Path) -> std::io::Result<bool> {
        let cache =
            std::fs::canonicalize(&self.cache_dir).unwrap_or_else(|_| self.cache_dir.clone());
        let Some(parent) = path.parent() else {
            return Ok(false);
        };
        let parent = std::fs::canonicalize(parent).unwrap_or_else(|_| parent.to_owned());
        if parent != cache {
            return Ok(false);
        }
        match std::fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn register(
        &self,
        source: &config::Source,
        item_id: &str,
        path: Option<String>,
    ) -> Result<(), ApiError> {
        let session = self.session.clone();
        let source_clone = source.clone();
        let cleanup_path = path.clone();
        let result = self
            .session
            .offline()
            .set_for_if(
                &self.db,
                source,
                item_id,
                path,
                move || match source_clone.server_id() {
                    Some(id) => session.sources().servers.iter().any(|s| s.id == id),
                    None => true,
                },
            )
            .await;
        if result.is_err()
            && let Some(file) = cleanup_path
        {
            let _ = self.remove_cache_file(Path::new(&file));
        }
        result?;
        self.session.invalidate(Table::Tracks);
        Ok(())
    }

    pub fn spawn_download(
        self: &Arc<Self>,
        runner: &JobRunner,
        keys: Vec<String>,
    ) -> Result<JobRef, ApiError> {
        if keys.is_empty() {
            return Err(ApiError::invalid_input("no track keys to download"));
        }
        let service = self.clone();
        runner.start(JobKind::Download, move |ctx| async move {
            service.run_downloads(&ctx, keys).await
        })
    }

    async fn run_downloads(&self, ctx: &JobCtx, keys: Vec<String>) -> Result<(), ApiError> {
        let sources = self.session.sources();
        let source: server::source::ActiveSource =
            Arc::from(server::source::active(self.db.clone(), &sources));
        let total = keys.len() as u64;
        if let Ok(mut batch) = self.batch.lock() {
            *batch = Batch {
                queued: keys.clone(),
                ..Default::default()
            };
        }
        let clear_batch = || {
            if let Ok(mut batch) = self.batch.lock() {
                batch.active = None;
                batch.queued.clear();
            }
        };
        let mut failed: Vec<String> = Vec::new();
        for (index, key) in keys.iter().enumerate() {
            if ctx.cancelled() || self.source_is_gone(&sources.active) {
                clear_batch();
                return Ok(());
            }
            ctx.progress(
                "downloading",
                Some(index as u64),
                Some(total),
                Some(key.clone()),
            );
            if let Ok(mut batch) = self.batch.lock() {
                batch.queued.retain(|queued| queued != key);
                batch.active = Some(key.clone());
            }
            if let Err(error) = self.download_one(ctx, &source, &sources.active, key).await {
                if ctx.cancelled() {
                    clear_batch();
                    return Ok(());
                }
                tracing::warn!(%error, %key, "download failed");
                failed.push(key.clone());
                if let Ok(mut batch) = self.batch.lock() {
                    batch.failed.push(key.clone());
                }
            }
        }
        clear_batch();
        ctx.progress("done", Some(total), Some(total), None);
        if failed.is_empty() {
            Ok(())
        } else {
            Err(ApiError::internal(format!(
                "{} of {} downloads failed: {}",
                failed.len(),
                total,
                failed.join(", ")
            )))
        }
    }

    async fn download_one(
        &self,
        ctx: &JobCtx,
        source: &server::source::ActiveSource,
        active: &config::Source,
        key: &str,
    ) -> Result<(), ApiError> {
        let uid = self
            .db
            .tracks_by_keys(active, &[key.to_string()])
            .await
            .map_err(|error| ApiError::internal(format!("database error: {error}")))?
            .into_iter()
            .next()
            .map(|track| track.id.uid())
            .unwrap_or_else(|| key.to_string());
        let item_ref = PlaybackItemRef::parse(&uid);
        if !item_ref.is_server() {
            return Err(ApiError::invalid_input(
                "only server tracks can be cached offline",
            ));
        }
        let item_id = item_ref
            .primary_id()
            .ok_or_else(|| ApiError::invalid_input("track key has no item id"))?
            .to_string();

        let source_id = active.as_str();
        if self
            .session
            .offline()
            .present_for(source_id, &item_id)
            .is_some()
        {
            return Ok(());
        }
        if let Some(copy) = self
            .session
            .offline()
            .cache()
            .take_for(source_id, &item_id)
            .await
        {
            match self.adopt_cached(source_id, &item_id, &copy.path).await {
                Ok(path) => {
                    return self
                        .register(active, &item_id, Some(path.to_string_lossy().into_owned()))
                        .await;
                }
                Err(error) => {
                    tracing::warn!(%error, "moving a cached song into the downloads failed; fetching it");
                    let _ = tokio::fs::remove_file(&copy.path).await;
                }
            }
        }

        let path = match source.download_track(&item_id, None).await {
            Ok(bytes) => {
                if ctx.cancelled() {
                    return Ok(());
                }
                let (ext, _) = sniff_audio_format(&bytes);
                let path = self.cache_file_path(source_id, &item_id, ext)?;
                self.publish_bytes(&path, &bytes).await?
            }
            Err(server::source::SourceError::Unsupported(_)) => {
                let info = source
                    .resolve_stream(&item_id, config::StreamQuality::High)
                    .await
                    .map_err(|error| {
                        ApiError::internal(format!("stream resolve failed: {error}"))
                    })?;
                if ctx.cancelled() {
                    return Ok(());
                }
                if let ResolvedStreamRef::SoundCloudHls(url) = ResolvedStreamRef::parse(&info.url) {
                    let (url, agent, guard) =
                        (url.to_string(), info.user_agent.clone(), info.guard.clone());
                    let bytes = tokio::task::spawn_blocking(move || {
                        server::stream::hls_source::assemble(&url, agent.as_deref(), guard)
                    })
                    .await
                    .map_err(|error| ApiError::internal(format!("HLS download failed: {error}")))?
                    .map_err(|error| ApiError::internal(format!("HLS download failed: {error}")))?;
                    if ctx.cancelled() {
                        return Ok(());
                    }
                    let (ext, _) = sniff_audio_format(&bytes);
                    let path = self.cache_file_path(source_id, &item_id, ext)?;
                    self.publish_bytes(&path, &bytes).await?
                } else {
                    let hint = info
                        .format
                        .map(|(format, _)| format.extension())
                        .unwrap_or("m4a");
                    self.fetch_to_cache(
                        ctx,
                        source_id,
                        &item_id,
                        &info.url,
                        hint,
                        info.user_agent.as_deref(),
                        info.guard,
                    )
                    .await?
                }
            }
            Err(error) => {
                return Err(ApiError::internal(format!("download failed: {error}")));
            }
        };
        self.register(active, &item_id, Some(path.to_string_lossy().into_owned()))
            .await
    }

    /// Whether `source` was removed, which already deleted its downloads.
    fn source_is_gone(&self, source: &config::Source) -> bool {
        source
            .server_id()
            .is_some_and(|id| self.session.sources().find_saved_server(id).is_none())
    }

    /// Move a cached song's file into the downloads, copying it where the two sit on different filesystems.
    async fn adopt_cached(
        &self,
        source_id: &str,
        item_id: &str,
        cached: &Path,
    ) -> Result<PathBuf, ApiError> {
        let io = |error: std::io::Error| ApiError::internal(format!("offline cache io: {error}"));
        let extension = cached
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(|extension| safe_extension(extension).ok())
            .unwrap_or("m4a");
        let target = self.cache_file_path(source_id, item_id, extension)?;
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(io)?;
        }
        if tokio::fs::rename(cached, &target).await.is_ok() {
            return Ok(target);
        }
        let partial = target.with_extension(format!("{extension}.part-{}", uuid::Uuid::new_v4()));
        if let Err(error) = tokio::fs::copy(cached, &partial).await {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(io(error));
        }
        tokio::fs::rename(&partial, &target).await.map_err(io)?;
        let _ = tokio::fs::remove_file(cached).await;
        Ok(target)
    }

    async fn publish_bytes(&self, path: &Path, bytes: &[u8]) -> Result<PathBuf, ApiError> {
        let io = |error: std::io::Error| ApiError::internal(format!("offline cache io: {error}"));
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(io)?;
        }
        let partial = path.with_extension(format!("part-{}", uuid::Uuid::new_v4()));
        if let Err(error) = tokio::fs::write(&partial, bytes).await {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(io(error));
        }
        if let Err(error) = tokio::fs::rename(&partial, path).await {
            let _ = tokio::fs::remove_file(&partial).await;
            return Err(io(error));
        }
        Ok(path.to_path_buf())
    }

    #[allow(clippy::too_many_arguments)]
    async fn fetch_to_cache(
        &self,
        ctx: &JobCtx,
        source_id: &str,
        item_id: &str,
        url: &str,
        extension_hint: &str,
        user_agent: Option<&str>,
        guard: Option<utils::http::Guard>,
    ) -> Result<PathBuf, ApiError> {
        let http = |error: reqwest::Error| {
            ApiError::internal(format!("download request failed: {}", error.without_url()))
        };
        let client = match guard {
            Some(guard) => utils::http::guarded_builder(Some(guard))
                .read_timeout(Duration::from_secs(15))
                .build()
                .map_err(http)?,
            None => self.http.clone(),
        };
        let mut req = client.get(url);
        if let Some(ua) = user_agent.filter(|ua| !ua.is_empty()) {
            req = req.header(reqwest::header::USER_AGENT, ua);
        }
        let mut response = tokio::time::timeout(CHUNK_READ_TIMEOUT, req.send())
            .await
            .map_err(|_| ApiError::internal("download request timed out"))?
            .map_err(http)?;
        response.error_for_status_ref().map_err(http)?;

        let extension = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(content_type_to_ext)
            .unwrap_or(extension_hint);
        let final_path = self.cache_file_path(source_id, item_id, extension)?;
        let io = |error: std::io::Error| ApiError::internal(format!("offline cache io: {error}"));
        if let Some(parent) = final_path.parent() {
            tokio::fs::create_dir_all(parent).await.map_err(io)?;
        }
        let partial_path = final_path.with_extension(format!(
            "{}.part-{}",
            safe_extension(extension)?,
            uuid::Uuid::new_v4()
        ));
        let result: Result<(), ApiError> = async {
            let file = tokio::fs::File::create(&partial_path).await.map_err(io)?;
            let mut writer = tokio::io::BufWriter::with_capacity(256 * 1024, file);
            loop {
                if ctx.cancelled() {
                    return Err(ApiError::internal("download cancelled"));
                }
                let chunk = tokio::time::timeout(CHUNK_READ_TIMEOUT, response.chunk())
                    .await
                    .map_err(|_| ApiError::internal("download stalled: chunk read timed out"))?
                    .map_err(http)?;
                if ctx.cancelled() {
                    return Err(ApiError::internal("download cancelled"));
                }
                let Some(chunk) = chunk else {
                    break;
                };
                writer.write_all(&chunk).await.map_err(io)?;
            }
            writer.flush().await.map_err(io)?;
            if ctx.cancelled() {
                return Err(ApiError::internal("download cancelled"));
            }
            Ok(())
        }
        .await;
        if let Err(error) = result {
            let _ = tokio::fs::remove_file(&partial_path).await;
            return Err(error);
        }
        tokio::fs::rename(&partial_path, &final_path)
            .await
            .map_err(io)?;
        Ok(final_path)
    }

    pub async fn remove(&self, key: &str) -> Result<(), ApiError> {
        let active = self.session.sources().active.clone();
        let item_ref = PlaybackItemRef::parse(key);
        let item_id = item_ref.primary_id().unwrap_or(key).to_string();
        let Some((stored_source, path)) =
            self.session.offline().entry_for(active.as_str(), &item_id)
        else {
            return Err(ApiError::not_found("no offline copy for this track"));
        };
        self.discard(&stored_source, &item_id, &path).await?;
        self.session.invalidate(Table::Tracks);
        Ok(())
    }

    /// Remove the copies of these items registered under no source, going on past one that will not go.
    pub(crate) async fn remove_unscoped(&self, item_ids: &[String]) {
        for item_id in item_ids {
            let Some(path) = self.session.offline().path_for("", item_id) else {
                continue;
            };
            if let Err(error) = self.discard("", item_id, &path).await {
                tracing::warn!(%error, item = %item_id, "removing a download failed");
            }
        }
        if !item_ids.is_empty() {
            self.session.invalidate(Table::Tracks);
        }
    }

    async fn discard(
        &self,
        stored_source: &str,
        item_id: &str,
        path: &str,
    ) -> Result<(), ApiError> {
        if let Err(error) = self.remove_cache_file(Path::new(path)) {
            tracing::warn!(%error, %path, "offline file removal failed; unregistering anyway");
        }
        self.session
            .offline()
            .remove_entry(&self.db, stored_source, item_id)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashed_filenames_cannot_escape_the_cache() {
        let extension = safe_extension("mp3").expect("valid");
        assert_eq!(extension, "mp3");
        assert!(safe_extension("../../etc").is_err());
        assert!(safe_extension("audio").is_ok());
        assert!(safe_extension("").is_err());
    }

    #[test]
    fn content_types_map_to_extensions() {
        assert_eq!(content_type_to_ext("audio/mpeg"), Some("mp3"));
        assert_eq!(
            content_type_to_ext("audio/mp4; charset=binary"),
            Some("m4a")
        );
        assert_eq!(content_type_to_ext("text/html"), None);
    }

    #[test]
    fn sniff_audio_format_recognizes_common_containers() {
        assert_eq!(sniff_audio_format(b"fLaC\x00\x00"), ("flac", "audio/flac"));
        assert_eq!(sniff_audio_format(b"ID3\x03\x00"), ("mp3", "audio/mpeg"));
        assert_eq!(
            sniff_audio_format(b"OggS\x00\x02OpusHead"),
            ("opus", "audio/opus")
        );
        assert_eq!(
            sniff_audio_format(b"OggS\x00\x02vorbis"),
            ("ogg", "audio/ogg")
        );
        assert_eq!(
            sniff_audio_format(b"RIFF\x24\x00\x00\x00WAVEfmt "),
            ("wav", "audio/wav")
        );
        assert_eq!(
            sniff_audio_format(b"\x1A\x45\xDF\xA3webm"),
            ("webm", "audio/webm")
        );
        assert_eq!(
            sniff_audio_format(b"\x00\x00\x00\x18ftypM4A "),
            ("m4a", "audio/mp4")
        );
    }

    /// Downloading a cached song moves its file into the downloads, where it is never evicted, and the cache forgets it.
    #[tokio::test]
    async fn a_download_of_a_cached_song_promotes_its_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("downloads.db"))
            .await
            .expect("db");
        let cache = crate::OfflineCache::load(
            &database,
            dir.path().join("cache"),
            &config::Settings::default(),
        )
        .await
        .expect("cache");
        cache
            .store(
                "abc",
                "local",
                server::stream::stream_buffer::Captured {
                    bytes: b"the song".to_vec(),
                    content_type: Some("audio/webm".into()),
                },
            )
            .await
            .expect("cached");
        let cached = cache.path("abc").expect("a cached file");
        let offline = crate::OfflineIndex::load(&database)
            .await
            .expect("index")
            .with_cache(cache.clone());
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        struct Nothing;
        #[async_trait::async_trait]
        impl crate::QueueMaterializer for Nothing {
            async fn materialize(
                &self,
                _: &api::QueueContext,
            ) -> Result<Vec<reader::Track>, ApiError> {
                Ok(Vec::new())
            }
        }
        let session = SessionHandle::spawn_with_player(
            Arc::new(Nothing),
            player,
            crate::PlaybackServices {
                offline: offline.clone(),
                ..Default::default()
            },
        );
        let runner = JobRunner::new(session.clone());
        let downloads =
            DownloadsService::new(database.clone(), session, dir.path().join("downloads"));

        downloads
            .spawn_download(&runner, vec!["ytmusic:abc".into()])
            .expect("started");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while offline.present("abc").is_none() {
            assert!(std::time::Instant::now() < deadline, "{:?}", runner.list());
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        let downloaded = PathBuf::from(offline.present("abc").expect("a download"));
        assert_eq!(std::fs::read(&downloaded).expect("read"), b"the song");
        assert!(downloaded.starts_with(dir.path().join("downloads")));
        assert!(!cached.exists(), "moved, not copied");
        assert!(!cache.contains("abc"));
        assert!(database.offline_cache().await.expect("rows").is_empty());
    }
}
