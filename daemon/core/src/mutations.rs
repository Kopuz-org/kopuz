//! Changing the library: tags, deletions, artwork.
//!
//! These write files and push to servers, so they run where the credentials
//! and the library roots are. A caller names a track by key and says what it
//! wants changed; it never passes a path, and a path that would escape the
//! configured roots is refused rather than trusted.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use api::{ApiError, ArtworkChange, ArtworkTarget, ArtworkUpload, Table, TrackMetadataPatch};
use sha2::{Digest, Sha256};

use crate::session::SessionHandle;
use crate::sources::source_error;

/// Big enough for a scanned LP sleeve, small enough that a mistake is not a
/// denial of service.
const MAX_ARTWORK_BYTES: usize = 32 * 1024 * 1024;

/// MP4 keeps track and disc numbers, and their totals, in 16 bits each.
const MP4_NUMBER_MAX: u32 = u16::MAX as u32;

pub struct MutationService {
    db: db::Db,
    session: SessionHandle,
    /// Where uploaded pictures live, content-addressed.
    uploads: PathBuf,
}

fn db_error(error: db::DbError) -> ApiError {
    ApiError::internal(format!("database error: {error}"))
}

/// The roots the active source may delete inside. A server source has none:
/// its files are not ours to unlink.
fn configured_roots<'a>(config: &'a config::Settings, active: &config::Source) -> Vec<&'a Path> {
    match active {
        config::Source::LocalLibrary(id) => config
            .library
            .local_sources
            .iter()
            .find(|saved| &saved.id == id)
            .map(|saved| saved.directories.iter().map(PathBuf::as_path).collect())
            .unwrap_or_default(),
        config::Source::Server(_) => Vec::new(),
    }
}

/// Whether a path is genuinely inside a configured root, canonicalized on
/// both sides so a symlink or `..` cannot walk out of the library.
fn inside_a_root(config: &config::Settings, active: &config::Source, path: &Path) -> bool {
    let Ok(target) = std::fs::canonicalize(path) else {
        return false;
    };
    configured_roots(config, active).into_iter().any(|root| {
        std::fs::canonicalize(root).is_ok_and(|root| target != root && target.starts_with(&root))
    })
}

impl MutationService {
    pub fn new(db: db::Db, session: SessionHandle, uploads: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            db,
            session,
            uploads,
        })
    }

    fn config(&self) -> config::Settings {
        self.session.settings_watch().borrow().clone()
    }

    fn active(&self) -> config::Source {
        self.session.sources().active.clone()
    }

    fn source(&self) -> server::source::ActiveSource {
        Arc::from(server::source::active(
            self.db.clone(),
            &self.session.sources(),
        ))
    }

    async fn track(&self, key: &str) -> Result<reader::Track, ApiError> {
        self.db
            .tracks_by_keys(&self.active(), &[key.to_string()])
            .await
            .map_err(db_error)?
            .into_iter()
            .next()
            .ok_or_else(|| ApiError::not_found("track not found"))
    }

    /// The file behind a track, once it is established that we may write it.
    fn editable_path(
        config: &config::Settings,
        active: &config::Source,
        track: &reader::Track,
    ) -> Result<PathBuf, ApiError> {
        let path = track
            .id
            .local_path()
            .ok_or_else(|| ApiError::unsupported("only local files have tags to edit"))?;
        if !inside_a_root(config, active, path) {
            return Err(ApiError::invalid_input(
                "that file is outside the configured library roots",
            ));
        }
        Ok(path.to_path_buf())
    }

    /// The tags an edit can change that the library keeps no copy of, read from the file.
    pub async fn track_tags(&self, key: &str) -> Result<api::TrackTags, ApiError> {
        let track = self.track(key).await?;
        let path = Self::editable_path(&self.config(), &self.active(), &track)?;
        let tags = tokio::task::spawn_blocking(move || reader::read_tags(&path))
            .await
            .map_err(|error| ApiError::internal(format!("tag reader task failed: {error}")))?
            .map_err(ApiError::internal)?;
        Ok(api::TrackTags {
            album_artist: tags.album_artist,
            track_total: tags.track_total,
            disc_total: tags.disc_total,
            composer: tags.composer,
            publisher: tags.publisher,
            isrc: tags.isrc,
            comment: tags.comment,
            release_date: tags.release_date,
        })
    }

    pub async fn update_track_metadata(
        &self,
        patch: TrackMetadataPatch,
    ) -> Result<api::TrackInfo, ApiError> {
        let config = self.config();
        let active = self.active();
        let track = self.track(&patch.key).await?;
        let path = Self::editable_path(&config, &active, &track)?;

        // Only an untitled file is numbered by its name, so clearing one adds a title.
        let clears_number = patch.clear_track_number || patch.clear_disc_number;
        let title = patch
            .title
            .or_else(|| clears_number.then(|| track.title.clone()));
        let track_number = patch.track_number.filter(|_| !patch.clear_track_number);
        let disc_number = patch.disc_number.filter(|_| !patch.clear_disc_number);
        let cover = match patch.cover {
            ArtworkChange::Keep => reader::CoverChange::Keep,
            ArtworkChange::Remove => reader::CoverChange::Remove,
            ArtworkChange::Set(bytes) => {
                validate_image(&bytes)?;
                reader::CoverChange::Set(bytes)
            }
        };

        let release_date = patch.release_date.as_deref().map(typed_date).transpose()?;
        let numbers = [
            track_number,
            patch.track_total,
            disc_number,
            patch.disc_total,
        ];
        if is_mp4(&path) && numbers.into_iter().flatten().any(|n| n > MP4_NUMBER_MAX) {
            return Err(ApiError::invalid_input(format!(
                "an MP4 file holds track and disc numbers up to {MP4_NUMBER_MAX}"
            )));
        }

        let edits = reader::TrackEdits {
            title,
            artist: patch.artist,
            album: patch.album,
            track_number,
            keep_track_number: !patch.clear_track_number,
            disc_number,
            keep_disc_number: !patch.clear_disc_number,
            cover,
            album_artist: patch.album_artist,
            track_total: patch.track_total,
            clear_track_total: patch.clear_track_total,
            disc_total: patch.disc_total,
            clear_disc_total: patch.clear_disc_total,
            composer: patch.composer,
            publisher: patch.publisher,
            isrc: patch.isrc,
            comment: patch.comment,
            release_date,
            keep_dates: patch.keep_dates,
        };
        let new_cover = !matches!(edits.cover, reader::CoverChange::Keep);
        let written = path.clone();
        tokio::task::spawn_blocking(move || reader::write_tags(&written, &edits))
            .await
            .map_err(|error| ApiError::internal(format!("tag writer task failed: {error}")))?
            .map_err(ApiError::internal)?;

        let (scanned, picture) = tokio::task::spawn_blocking(move || {
            let picture = new_cover.then(|| reader::metadata::embedded_cover_bytes(&path));
            (reader::read_metadata(&path), picture.flatten())
        })
        .await
        .map_err(|error| ApiError::internal(format!("tag reader task failed: {error}")))?;
        let mut scanned =
            scanned.ok_or_else(|| ApiError::internal("the edited file could not be read back"))?;
        let cover = match (new_cover, picture) {
            (false, _) => reader::utils::own_cover(&track),
            (true, Some(bytes)) => Some(self.keep_track_cover(&patch.key, &bytes).await?),
            (true, None) => None,
        };
        scanned.track.cover = cover.clone();
        self.refile(&active, &track, scanned, new_cover).await?;
        if new_cover {
            let previous = reader::utils::own_cover(&track).map(PathBuf::from);
            let kept = cover.map(PathBuf::from).unwrap_or_default();
            // An album the track has left can still show the picture.
            let albums = self.db.albums(&active).await.map_err(db_error)?;
            if albums.iter().all(|album| album.cover_path != previous) {
                self.forget_upload(previous, &kept).await;
            }
        }
        self.session.invalidate(Table::Tracks);
        self.session.invalidate(Table::Albums);

        let stored = self.track(&patch.key).await?;
        let shown = self.db.album_tracks(&active, &stored.album_id).await;
        self.session
            .update_track_metadata(&active, shown.map_err(db_error)?);
        Ok(crate::wire::track_info(&stored, self.session.offline()))
    }

    /// File an edited track where a scan would, moving any other track that lands elsewhere for it.
    async fn refile(
        &self,
        source: &config::Source,
        edited: &reader::Track,
        scanned: reader::ScannedTrack,
        new_cover: bool,
    ) -> Result<(), ApiError> {
        // A scan only files a track against others on albums of the same title.
        let titles = [&edited.album, &scanned.album.title].map(|title| reader::title_key(title));
        let mut library = reader::Library::default();
        for album in self.db.albums(source).await.map_err(db_error)? {
            if titles.contains(&reader::title_key(&album.title)) {
                let tracks = self.db.album_tracks(source, &album.id).await;
                library.tracks.extend(tracks.map_err(db_error)?);
                library.albums.push(album);
            }
        }
        let mut filed: HashMap<reader::TrackId, String> = library
            .tracks
            .iter()
            .map(|track| (track.id.clone(), track.album_id.clone()))
            .collect();
        filed.insert(edited.id.clone(), edited.album_id.clone());

        let mut library = tokio::task::spawn_blocking(move || {
            reader::file_edited_track(&mut library, scanned);
            library
        })
        .await
        .map_err(|error| ApiError::internal(format!("tag reader task failed: {error}")))?;
        for track in &mut library.tracks {
            // The rows show their album's cover, which is not the track's to keep.
            track.cover = reader::utils::own_cover(track);
        }
        self.cover_album(source, &mut library, edited, new_cover)
            .await?;
        for track in &library.tracks {
            let left = filed.get(&track.id).unwrap_or(&track.album_id);
            if track.id != edited.id && *left == track.album_id {
                continue;
            }
            let Some(album) = library.albums.iter().find(|row| row.id == track.album_id) else {
                continue;
            };
            self.db
                .refile_track(source, track, album, left)
                .await
                .map_err(db_error)?;
        }
        // The files left on its old album may agree on another credit without it.
        let old = library.albums.iter().find(|row| row.id == edited.album_id);
        if let Some(album) = old
            && library
                .tracks
                .iter()
                .any(|track| track.album_id == album.id)
        {
            self.db
                .upsert_albums(source, std::slice::from_ref(album))
                .await
                .map_err(db_error)?;
        }
        Ok(())
    }

    /// Give the edited track's album the cover the edit leaves it with.
    async fn cover_album(
        &self,
        source: &config::Source,
        library: &mut reader::Library,
        edited: &reader::Track,
        new_cover: bool,
    ) -> Result<(), ApiError> {
        let Some(track) = library.tracks.iter().find(|track| track.id == edited.id) else {
            return Ok(());
        };
        let Some(row) = library
            .albums
            .iter_mut()
            .find(|row| row.id == track.album_id)
        else {
            return Ok(());
        };
        let own = track.cover.as_deref().map(PathBuf::from);
        let previous = reader::utils::own_cover(edited).map(PathBuf::from);
        if !new_cover {
            // An album the edit made starts with the cover the track had on its old one.
            if row.cover_path.is_none() && own.is_none() {
                row.cover_path = edited.cover.as_deref().map(PathBuf::from);
            }
            return Ok(());
        }

        let mut files: Vec<&Path> = library
            .tracks
            .iter()
            .filter(|other| other.album_id == track.album_id)
            .filter_map(|other| other.id.local_path())
            .collect();
        files.sort_unstable();
        let file = edited.id.local_path();
        // A scan reads an album's cover from its first file.
        let reads_it = files.first().copied() == file;
        let shows_it = previous.is_some() && row.cover_path == previous;
        if row.manual_cover || !(reads_it || shows_it) {
            return Ok(());
        }
        if own.is_some() {
            row.cover_path = own;
            return Ok(());
        }
        let next = files.iter().find(|other| Some(**other) != file);
        let Some(next) = next.copied().or(file).map(Path::to_path_buf) else {
            return Ok(());
        };
        let (id, uploads) = (row.id.clone(), self.uploads.clone());
        row.cover_path = tokio::task::spawn_blocking(move || {
            reader::cover_indexer::resolve_local_cover(&next, &id, &uploads)
        })
        .await
        .map_err(|error| ApiError::internal(format!("cover reader task failed: {error}")))?;
        // Filing an album without a cover keeps the one it had.
        if row.cover_path.is_none() {
            self.db
                .update_album_cover(source, &row.id, None, false)
                .await
                .map_err(db_error)?;
        }
        Ok(())
    }

    pub async fn delete_tracks(&self, keys: &[String], from_disk: bool) -> Result<(), ApiError> {
        let config = self.config();
        let active = self.active();
        if from_disk {
            let tracks = self
                .db
                .tracks_by_keys(&active, keys)
                .await
                .map_err(db_error)?;

            let mut paths = Vec::with_capacity(tracks.len());
            for track in &tracks {
                paths.push(Self::editable_path(&config, &active, track)?);
            }
            tokio::task::spawn_blocking(move || {
                for path in paths {
                    if let Err(error) = std::fs::remove_file(&path)
                        && error.kind() != std::io::ErrorKind::NotFound
                    {
                        return Err(error);
                    }
                }
                Ok::<(), std::io::Error>(())
            })
            .await
            .map_err(|error| ApiError::internal(format!("delete task failed: {error}")))?
            .map_err(|error| ApiError::internal(format!("file delete failed: {error}")))?;
        }
        self.source()
            .delete_tracks(keys)
            .await
            .map_err(source_error)?;
        self.session.invalidate(Table::Tracks);
        Ok(())
    }

    pub async fn delete_album(&self, id: &str, from_disk: bool) -> Result<(), ApiError> {
        if from_disk {
            let keys: Vec<String> = self
                .db
                .album_tracks(&self.active(), id)
                .await
                .map_err(db_error)?
                .iter()
                .map(|track| track.id.key().into_owned())
                .collect();
            self.delete_tracks(&keys, true).await?;
        }
        self.source().delete_album(id).await.map_err(source_error)?;
        self.session.invalidate(Table::Albums);
        self.session.invalidate(Table::Tracks);
        Ok(())
    }

    pub async fn upload_artwork(&self, upload: ArtworkUpload) -> Result<(), ApiError> {
        validate_image(&upload.bytes)?;
        if let ArtworkTarget::Track(key) = &upload.target {
            return self
                .set_track_cover(key, ArtworkChange::Set(upload.bytes))
                .await;
        }
        let extension = match upload.content_type.as_str() {
            "image/jpeg" => "jpg",
            "image/png" => "png",
            "image/webp" => "webp",
            other => {
                return Err(ApiError::invalid_input(format!(
                    "unsupported artwork content type: {other}"
                )));
            }
        };
        let previous = self.current_artwork_path(&upload.target).await?;
        let digest = Sha256::digest(&upload.bytes);
        let path = self
            .keep_upload(&format!("{}.{extension}", hex(&digest)), &upload.bytes)
            .await?;
        let stored = path.to_string_lossy().into_owned();

        let result = match &upload.target {
            ArtworkTarget::Album(id) => self
                .source()
                .update_album_cover(id, Some(&stored), true)
                .await
                .map_err(source_error)
                .map(|_| Table::Albums),
            ArtworkTarget::Artist(artist) => match self.artist_image_key(artist).await {
                Ok((source, key)) => self
                    .db
                    .set_artist_image(&source, &key, "custom", Some(&stored))
                    .await
                    .map_err(db_error)
                    .map(|_| Table::Tracks),
                Err(error) => Err(error),
            },
            ArtworkTarget::Playlist(id) => {
                let playlist = self.playlist(id).await?;
                self.source()
                    .set_playlist_cover(id, &playlist.name, &path, playlist.image_tag.as_deref())
                    .await
                    .map_err(source_error)
                    .map(|_| Table::Playlists)
            }
            ArtworkTarget::Track(_) => unreachable!("handled above"),
            ArtworkTarget::Catalog(_) | ArtworkTarget::Station(_) | ArtworkTarget::Account(_) => {
                Err(ApiError::unsupported(
                    "catalog, station and account artwork is not ours to set",
                ))
            }
        };
        match result {
            Ok(table) => {
                self.session.invalidate(table);
                self.forget_upload(previous, &path).await;
                Ok(())
            }
            Err(error) => {
                let _ = tokio::fs::remove_file(&path).await;
                Err(error)
            }
        }
    }

    /// Write a picture into the upload directory under `name`.
    async fn keep_upload(&self, name: &str, bytes: &[u8]) -> Result<PathBuf, ApiError> {
        let path = self.uploads.join(name);
        tokio::fs::create_dir_all(&self.uploads)
            .await
            .map_err(|error| ApiError::internal(format!("artwork directory failed: {error}")))?;
        tokio::fs::write(&path, bytes)
            .await
            .map_err(|error| ApiError::internal(format!("artwork write failed: {error}")))?;
        Ok(path)
    }

    /// Keep the picture a track's file holds, under a name of its own so a new one is a new cover.
    async fn keep_track_cover(&self, key: &str, bytes: &[u8]) -> Result<String, ApiError> {
        let prefix = reader::utils::track_cover_prefix(key);
        let digest = hex(&Sha256::digest(bytes));
        let extension = reader::utils::detect_image_extension(bytes);
        let name = format!("{prefix}{digest}.{extension}");
        let path = self.keep_upload(&name, bytes).await?;
        Ok(path.to_string_lossy().into_owned())
    }

    pub async fn remove_artwork(&self, target: ArtworkTarget) -> Result<(), ApiError> {
        if let ArtworkTarget::Track(key) = &target {
            return self.set_track_cover(key, ArtworkChange::Remove).await;
        }
        let previous = self.current_artwork_path(&target).await?;
        let table = match &target {
            ArtworkTarget::Album(id) => {
                self.source()
                    .update_album_cover(id, None, false)
                    .await
                    .map_err(source_error)?;
                Table::Albums
            }
            ArtworkTarget::Artist(artist) => {
                let (source, key) = self.artist_image_key(artist).await?;
                self.db
                    .set_artist_image(&source, &key, "custom", None)
                    .await
                    .map_err(db_error)?;
                Table::Tracks
            }
            ArtworkTarget::Playlist(id) => {
                let playlist = self.playlist(id).await?;
                self.db
                    .upsert_playlist_meta(
                        &self.active(),
                        id,
                        &playlist.name,
                        None,
                        playlist.image_tag.as_deref(),
                    )
                    .await
                    .map_err(db_error)?;
                Table::Playlists
            }
            ArtworkTarget::Track(_) => unreachable!("handled above"),
            ArtworkTarget::Catalog(_) | ArtworkTarget::Station(_) | ArtworkTarget::Account(_) => {
                return Err(ApiError::unsupported(
                    "catalog, station and account artwork is not ours to remove",
                ));
            }
        };
        self.session.invalidate(table);
        self.forget_upload(previous, Path::new("")).await;
        Ok(())
    }

    /// A track's cover lives in its tags, so changing it is a tag write.
    async fn set_track_cover(&self, key: &str, cover: ArtworkChange) -> Result<(), ApiError> {
        self.update_track_metadata(TrackMetadataPatch {
            key: key.to_string(),
            cover,
            ..Default::default()
        })
        .await
        .map(|_| ())
    }

    async fn playlist(&self, id: &str) -> Result<reader::models::Playlist, ApiError> {
        self.db
            .load_playlists(&self.active())
            .await
            .map_err(db_error)?
            .playlists
            .into_iter()
            .find(|playlist| playlist.id == id)
            .ok_or_else(|| ApiError::not_found("playlist not found"))
    }

    /// The key this artist's own photo is filed under in `artist_images`, with its source.
    async fn artist_image_key(&self, artist: &str) -> Result<(config::Source, String), ApiError> {
        let source = self.active();
        let row = crate::artist_row::require(&self.db, &source, artist).await?;
        Ok((source, row.key))
    }

    async fn current_artwork_path(
        &self,
        target: &ArtworkTarget,
    ) -> Result<Option<PathBuf>, ApiError> {
        Ok(match target {
            ArtworkTarget::Album(id) => self
                .db
                .album(&self.active(), id)
                .await
                .map_err(db_error)?
                .and_then(|album| album.cover_path)
                // Its first track shows that picture as well.
                .filter(|path| !reader::utils::is_track_cover(path)),
            ArtworkTarget::Artist(artist) => {
                let (source, key) = self.artist_image_key(artist).await?;
                self.db
                    .artist_images()
                    .await
                    .map_err(db_error)?
                    .0
                    .get(&(source.as_str().to_string(), key))
                    .cloned()
            }
            ArtworkTarget::Playlist(id) => self.playlist(id).await?.cover_path,
            _ => None,
        })
    }

    /// Delete a picture this daemon uploaded once nothing points at it.
    /// Anything outside the upload directory belongs to the library and is
    /// left alone.
    async fn forget_upload(&self, previous: Option<PathBuf>, keep: &Path) {
        if let Some(previous) = previous
            && previous.starts_with(&self.uploads)
            && previous != keep
        {
            let _ = tokio::fs::remove_file(previous).await;
        }
    }
}

fn hex(digest: &[u8]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn is_mp4(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        ["m4a", "mp4"]
            .iter()
            .any(|mp4| extension.eq_ignore_ascii_case(mp4))
    })
}

/// A release date to write, blank to clear it.
fn typed_date(raw: &str) -> Result<String, ApiError> {
    if raw.trim().is_empty() {
        return Ok(String::new());
    }
    api::parse_release_date(raw).ok_or_else(|| {
        ApiError::invalid_input("the release date must be YYYY, YYYY-MM or YYYY-MM-DD")
    })
}

/// Decode the image before storing it, with bounds, so a malformed or
/// enormous upload fails here rather than in whatever renders it.
fn validate_image(bytes: &[u8]) -> Result<(), ApiError> {
    if bytes.is_empty() || bytes.len() > MAX_ARTWORK_BYTES {
        return Err(ApiError::invalid_input(
            "artwork must be between 1 byte and 32 MiB",
        ));
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| ApiError::invalid_input(format!("unreadable image: {error}")))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|error| ApiError::invalid_input(format!("undecodable image: {error}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_with_root(root: &Path) -> config::Settings {
        config::Settings {
            library: config::Library {
                local_sources: vec![config::SavedLocalSource::default_library(vec![
                    root.to_path_buf(),
                ])],
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// The guard that makes `from_disk` safe to expose on a socket: a path
    /// outside the library, or reached by walking out of it, is not ours.
    #[test]
    fn only_files_inside_a_configured_root_are_deletable() {
        let dir = tempfile::tempdir().expect("tempdir");
        let library = dir.path().join("library");
        std::fs::create_dir(&library).expect("create library");
        let inside = library.join("song.flac");
        let outside = dir.path().join("elsewhere.flac");
        std::fs::write(&inside, b"in").expect("write inside");
        std::fs::write(&outside, b"out").expect("write outside");
        let config = config_with_root(&library);
        let local = config::Source::default();

        assert!(inside_a_root(&config, &local, &inside));
        assert!(!inside_a_root(&config, &local, &outside));
        assert!(
            !inside_a_root(&config, &local, &library.join("..").join("elsewhere.flac")),
            "a traversal out of the root is still out of the root"
        );
        assert!(
            !inside_a_root(&config, &local, &library),
            "the root is not a track"
        );

        // A server source owns no local files, so nothing is deletable.
        let server = config::Source::Server("s".into());
        assert!(!inside_a_root(&config, &server, &inside));
    }

    #[test]
    fn artwork_must_decode_before_it_is_stored() {
        assert!(validate_image(b"").is_err(), "empty");
        assert!(
            validate_image(b"\x89PNG\r\n\x1a\nnot an image").is_err(),
            "png magic alone is not a picture"
        );
    }
}
