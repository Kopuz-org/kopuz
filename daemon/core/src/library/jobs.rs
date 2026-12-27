//! The library's long-running jobs: the local filesystem scan and the
//! remote library pull, both cooperative with the job runner.

use super::*;

const CHUNK_INVALIDATE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);

struct ThrottledInvalidation<'a> {
    service: &'a LibraryService,
    table: Table,
    last: std::time::Instant,
    dirty: bool,
}

impl<'a> ThrottledInvalidation<'a> {
    fn new(service: &'a LibraryService, table: Table) -> Self {
        Self {
            service,
            table,
            last: std::time::Instant::now(),
            dirty: false,
        }
    }

    fn mark(&mut self) {
        if self.last.elapsed() >= CHUNK_INVALIDATE_INTERVAL {
            self.service.invalidate(self.table);
            self.last = std::time::Instant::now();
            self.dirty = false;
        } else {
            self.dirty = true;
        }
    }

    fn flush(&mut self) {
        if self.dirty {
            self.service.invalidate(self.table);
            self.last = std::time::Instant::now();
            self.dirty = false;
        }
    }
}

impl Drop for ThrottledInvalidation<'_> {
    fn drop(&mut self) {
        self.flush();
    }
}

/// When each scanned file landed on this machine, as unix seconds: its birth
/// time, falling back to the mtime on filesystems that do not record one. Birth
/// time is the closer match for what "recently added" means to someone looking
/// at their music folder, since a copy can carry the mtime it was published
/// with but never an older birth time. Only the DB's first stamp for a track
/// sticks, so a later tag rewrite bumping the mtime cannot resurface old music.
async fn added_at_stamps_async(tracks: &[reader::Track]) -> Vec<(String, i64)> {
    let entries: Vec<(String, PathBuf)> = tracks
        .iter()
        .filter_map(|track| {
            Some((
                track.id.key().into_owned(),
                track.id.local_path()?.to_path_buf(),
            ))
        })
        .collect();
    tokio::task::spawn_blocking(move || {
        entries
            .into_iter()
            .filter_map(|(key, path)| {
                let meta = std::fs::metadata(&path).ok()?;
                let stamped = meta.created().or_else(|_| meta.modified()).ok()?;
                let secs = stamped
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()?
                    .as_secs();
                Some((key, secs as i64))
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

impl LibraryService {
    pub fn spawn_scan(
        self: &Arc<Self>,
        runner: &JobRunner,
        trigger: Trigger,
    ) -> Result<JobRef, ApiError> {
        let service = self.clone();
        runner.start_as(JobKind::Scan, trigger, move |ctx| async move {
            let config = service.current_config();
            service.run_scan(&ctx, &config).await
        })
    }

    pub fn spawn_remote_sync(
        self: &Arc<Self>,
        runner: &JobRunner,
        trigger: Trigger,
    ) -> Result<JobRef, ApiError> {
        let service = self.clone();
        runner.start_as(JobKind::LibrarySync, trigger, move |ctx| async move {
            let sources = service.current_sources();
            let result = service.run_remote_sync(&ctx, &sources).await;
            if result.is_ok() && !ctx.cancelled() {
                crate::auto_sync::mark_synced(&service.db, JobKind::LibrarySync, &sources.active)
                    .await;
                let sweeper = service.clone();
                tokio::spawn(async move { sweeper.sweep_artist_photos(true).await });
            }
            result
        })
    }

    /// Local filesystem scan: DB-seeded working set, per-root scan,
    /// retain-by-root, chunked upserts, prune, local artist images with
    /// self-heal, then cover indexing and (when enabled) network cover
    /// fetching. The job runner keeps it single-flight; cancellation is
    /// checked between phases and chunks.
    pub async fn run_scan(&self, ctx: &JobCtx, config: &config::Settings) -> Result<(), ApiError> {
        let db_error = |error: db::DbError| ApiError::internal(format!("database error: {error}"));
        let mut all_scan_errors: Vec<String> = Vec::new();
        for (source, configured_dirs) in Self::scan_roots(config) {
            if ctx.cancelled() {
                return Ok(());
            }
            let dirs_to_check = configured_dirs.clone();
            let scannable_dirs: Vec<PathBuf> = tokio::task::spawn_blocking(move || {
                dirs_to_check
                    .into_iter()
                    .filter(|dir| dir.exists())
                    .collect()
            })
            .await
            .unwrap_or_default();

            if configured_dirs.is_empty() {
                self.db
                    .prune_source(&source, &[], &[])
                    .await
                    .map_err(db_error)?;
                self.invalidate(Table::Tracks);
                self.invalidate(Table::Albums);
                continue;
            }

            ctx.progress("seeding", None, None, None);
            let mut seed_tracks: Vec<Track> = Vec::new();
            let mut seen_keys = HashSet::new();
            for dir in &configured_dirs {
                let mut prefix = dir.to_string_lossy().into_owned();
                if !prefix.ends_with(std::path::MAIN_SEPARATOR) {
                    prefix.push(std::path::MAIN_SEPARATOR);
                }
                let found = self
                    .db
                    .folder_tracks(&source, &prefix)
                    .await
                    .map_err(db_error)?;
                for track in found {
                    if seen_keys.insert(track.id.key().into_owned()) {
                        seed_tracks.push(track);
                    }
                }
            }
            let track_cover_overrides = self
                .db
                .track_cover_overrides(&source)
                .await
                .unwrap_or_default();
            for track in &mut seed_tracks {
                // Keep only explicit per-track cover overrides, never inherited album covers,
                // so skipping read_metadata for unchanged files does not persist stale album art.
                let key = track.id.key();
                track.cover = track_cover_overrides.get(key.as_ref()).cloned();
            }
            let seed_albums = self.db.albums(&source).await.map_err(db_error)?;
            let known_stamps = self.db.local_file_stamps(&source).await.unwrap_or_default();
            let mut library = reader::Library {
                root_paths: configured_dirs.clone(),
                tracks: seed_tracks,
                albums: seed_albums,
                ..Default::default()
            };

            let progress_ctx = ctx.clone();
            let progress: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |file: String| {
                progress_ctx.progress_throttled("scanning", None, None, Some(file));
            });
            let mut succeeded_dirs: Vec<PathBuf> = Vec::new();
            let mut incomplete_dirs: Vec<PathBuf> = Vec::new();
            let mut all_fresh_stamps: Vec<(String, i64, i64)> = Vec::new();
            let mut scan_errors: Vec<String> = Vec::new();
            for dir in &scannable_dirs {
                if ctx.cancelled() {
                    return Ok(());
                }
                match reader::scan_directory_with_stamps(
                    dir.clone(),
                    self.cover_cache.clone(),
                    &mut library,
                    &known_stamps,
                    progress.clone(),
                )
                .await
                {
                    Ok(report) => {
                        succeeded_dirs.push(dir.clone());
                        incomplete_dirs.extend(report.incomplete_dirs);
                        all_fresh_stamps.extend(report.stamps);
                    }
                    Err(error) => {
                        tracing::warn!(dir = %dir.display(), %error, "library directory scan failed; preserving existing rows for this root");
                        scan_errors.push(format!("{}: {error}", dir.display()));
                    }
                }
            }

            // Offload bulk file-existence checks to the blocking pool, and only check
            // roots whose scan actually succeeded so an IO error cannot trigger pruning.
            let check_paths: Vec<PathBuf> = library
                .tracks
                .iter()
                .filter_map(|track| {
                    let path = track.id.local_path()?;
                    succeeded_dirs
                        .iter()
                        .any(|dir| path.starts_with(dir))
                        .then(|| path.to_path_buf())
                })
                .collect();
            let existing_paths: HashSet<PathBuf> = tokio::task::spawn_blocking(move || {
                check_paths
                    .into_iter()
                    .filter(|path| path.exists())
                    .collect()
            })
            .await
            .unwrap_or_default();

            library.tracks.retain(|track| {
                let in_configured_root = configured_dirs.iter().any(|dir| {
                    track
                        .id
                        .local_path()
                        .is_some_and(|path| path.starts_with(dir))
                });
                let in_succeeded_root = succeeded_dirs.iter().any(|dir| {
                    track
                        .id
                        .local_path()
                        .is_some_and(|path| path.starts_with(dir))
                });
                in_configured_root
                    && (!in_succeeded_root
                        || track
                            .id
                            .local_path()
                            .is_some_and(|path| existing_paths.contains(path)))
            });
            let valid_album_ids: HashSet<_> = library
                .tracks
                .iter()
                .map(|track| track.album_id.clone())
                .collect();
            library
                .albums
                .retain(|album| valid_album_ids.contains(&album.id));

            // Upsert albums BEFORE tracks (matching run_remote_sync) so ensure_album
            // sees derived = 0 and avoids O(T^2) per-track album-artist recomputation.
            for chunk in library.albums.chunks(100) {
                if ctx.cancelled() {
                    return Ok(());
                }
                self.db
                    .upsert_albums(&source, chunk)
                    .await
                    .map_err(db_error)?;
            }
            self.invalidate(Table::Albums);

            let total = library.tracks.len() as u64;
            let mut done = 0u64;
            let mut tracks_dirty = ThrottledInvalidation::new(self, Table::Tracks);
            for chunk in library.tracks.chunks(100) {
                if ctx.cancelled() {
                    return Ok(());
                }
                self.db
                    .upsert_tracks(&source, chunk)
                    .await
                    .map_err(db_error)?;

                let stamps = added_at_stamps_async(chunk).await;
                if let Err(error) = self.db.stamp_added_at(&source, &stamps).await {
                    tracing::warn!(%error, "could not stamp when tracks were added");
                }
                done += chunk.len() as u64;
                ctx.progress("persisting", Some(done), Some(total), None);
                tracks_dirty.mark();
            }
            drop(tracks_dirty);
            // Finalize album-artist links now that track credits exist, so composite album
            // bylines link to their first shared track credit on the very first scan.
            if !ctx.cancelled() {
                for chunk in library.albums.chunks(100) {
                    self.db
                        .finalize_album_artists(&source, chunk)
                        .await
                        .map_err(db_error)?;
                }
            }
            if let Err(error) = self
                .db
                .set_local_file_stamps(&source, &all_fresh_stamps)
                .await
            {
                tracing::warn!(%error, "could not save local file stamps");
            }
            let keep_keys: Vec<String> = library
                .tracks
                .iter()
                .map(|track| track.id.key().into_owned())
                .collect();
            let keep_albums: Vec<String> = library
                .albums
                .iter()
                .map(|album| album.id.clone())
                .collect();
            self.db
                .prune_source(&source, &keep_keys, &keep_albums)
                .await
                .map_err(db_error)?;

            let unlinked = self
                .db
                .unlinked_artist_keys(&source)
                .await
                .map_err(db_error)?;
            let existing_local: HashMap<String, PathBuf> = self
                .db
                .artist_images()
                .await
                .map(|(_, photos)| {
                    photos
                        .into_iter()
                        .filter_map(|((photo_source, key), photo)| {
                            if let reader::ArtistImageRef::Local(path) = photo
                                && photo_source == source.as_str()
                            {
                                Some((key, path))
                            } else {
                                None
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            let mut assigned_local: HashMap<String, PathBuf> = HashMap::new();
            for (name, image) in &library.local_artist_images {
                let Some(key) = unlinked.get(name) else {
                    continue;
                };
                if !reader::utils::is_artist_image_file(image)
                    && existing_local.get(key).is_some_and(|stored| {
                        reader::utils::is_artist_image_file(stored)
                            && (!succeeded_dirs.iter().any(|dir| stored.starts_with(dir))
                                || incomplete_dirs.iter().any(|dir| stored.starts_with(dir)))
                    })
                {
                    continue;
                }
                assigned_local.insert(key.clone(), image.clone());
                let path = image.to_string_lossy().into_owned();
                let _ = self
                    .db
                    .set_artist_image(&source, key, "local", Some(&path))
                    .await;
            }
            if !existing_local.is_empty() {
                let configured_roots = configured_dirs.clone();
                let scanned_roots = succeeded_dirs.clone();
                let skipped_dirs = incomplete_dirs.clone();
                let gone_keys: Vec<String> = tokio::task::spawn_blocking(move || {
                    existing_local
                        .into_iter()
                        .filter(|(key, path)| {
                            if assigned_local.contains_key(key) {
                                return false;
                            }
                            let in_scanned = scanned_roots.iter().any(|dir| path.starts_with(dir));
                            let in_configured =
                                configured_roots.iter().any(|dir| path.starts_with(dir));
                            (!in_configured && !path.exists())
                                || (in_scanned
                                    && !skipped_dirs.iter().any(|dir| path.starts_with(dir))
                                    && (!path.exists()
                                        || !reader::utils::is_artist_image_file(path)))
                        })
                        .map(|(key, _)| key)
                        .collect()
                })
                .await
                .unwrap_or_default();
                for key in gone_keys {
                    let _ = self.db.set_artist_image(&source, &key, "local", None).await;
                }
            }
            self.invalidate(Table::Tracks);
            self.invalidate(Table::Albums);

            ctx.progress("indexing covers", None, None, None);
            let missing_local = reader::missing_cover_ids_async(&library).await;
            let previous_track_covers: HashMap<String, Option<String>> = library
                .tracks
                .iter()
                .map(|track| (track.id.key().into_owned(), track.cover.clone()))
                .collect();
            let _ = reader::index_local_covers_in_roots(
                &mut library,
                self.cover_cache.clone(),
                Some(succeeded_dirs.clone()),
                progress.clone(),
            )
            .await;
            self.persist_resolved_covers(
                ctx,
                &source,
                &library.albums,
                &library.tracks,
                &missing_local,
            )
            .await;
            let db_updated_tracks: Vec<Track> = library
                .tracks
                .iter()
                .filter(|track| {
                    previous_track_covers.get(track.id.key().as_ref()) != Some(&track.cover)
                })
                .cloned()
                .collect();
            if !db_updated_tracks.is_empty() && !ctx.cancelled() {
                for chunk in db_updated_tracks.chunks(100) {
                    if ctx.cancelled() {
                        break;
                    }
                    if let Err(error) = self.db.upsert_tracks(&source, chunk).await {
                        tracing::warn!(%error, "track cover persist failed");
                    }
                }
                self.invalidate(Table::Tracks);
            }
            if !ctx.cancelled()
                && let Some(session) = self.session.get()
            {
                let album_covers: HashMap<&str, String> = library
                    .albums
                    .iter()
                    .filter_map(|album| {
                        album
                            .cover_path
                            .as_ref()
                            .map(|path| (album.id.as_str(), path.to_string_lossy().into_owned()))
                    })
                    .collect();
                let session_tracks: Vec<Track> = library
                    .tracks
                    .iter()
                    .filter(|track| {
                        let key = track.id.key();
                        previous_track_covers.get(key.as_ref()) != Some(&track.cover)
                            || track_cover_overrides.get(key.as_ref()) != track.cover.as_ref()
                    })
                    .cloned()
                    .map(|mut track| {
                        if track.cover.is_none() {
                            track.cover = album_covers.get(track.album_id.as_str()).cloned();
                        }
                        track
                    })
                    .collect();
                if !session_tracks.is_empty() {
                    session.update_track_metadata(&source, session_tracks);
                }
            }

            if config.library.auto_fetch_covers && !ctx.cancelled() {
                ctx.progress("fetching covers", None, None, None);
                let fetcher = reader::cover_fetcher::CoverFetcher::new(
                    self.cover_cache.clone(),
                    progress.clone(),
                );
                let missing_before = reader::missing_cover_ids_async(&library).await;
                let _ = fetcher.fetch_missing_covers(&mut library).await;
                self.persist_resolved_covers(
                    ctx,
                    &source,
                    &library.albums,
                    &library.tracks,
                    &missing_before,
                )
                .await;
            }
            if !scan_errors.is_empty() {
                all_scan_errors.extend(scan_errors);
            }
        }
        if !all_scan_errors.is_empty() {
            return Err(ApiError::internal(format!(
                "scan failed for {}",
                all_scan_errors.join("; ")
            )));
        }
        Ok(())
    }

    async fn persist_resolved_covers(
        &self,
        ctx: &JobCtx,
        source: &config::Source,
        albums: &[reader::Album],
        tracks: &[Track],
        missing_ids: &HashSet<String>,
    ) {
        let mut changed = Vec::new();
        for album in albums {
            if ctx.cancelled() {
                break;
            }
            if !missing_ids.contains(&album.id) {
                continue;
            }
            let Some(cover) = album.cover_path.as_ref() else {
                continue;
            };
            let path = cover.to_string_lossy().into_owned();
            match self
                .db
                .update_album_cover_if_not_manual(source, &album.id, &path)
                .await
            {
                Ok(true) => changed.push(album.clone()),
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(album_id = %album.id, %error, "cover persist failed");
                }
            }
        }
        if !changed.is_empty() {
            if let Some(session) = self.session.get() {
                let preserved_tracks: HashSet<String> = tracks
                    .iter()
                    .filter(|track| track.cover.is_some())
                    .map(|track| track.id.key().into_owned())
                    .collect();
                session.update_album_covers_preserving(source, &changed, preserved_tracks);
            }
            self.invalidate(Table::Albums);

            self.invalidate(Table::Tracks);
        }
    }

    /// Refresh the remote library, preserving manual covers and pruning removed rows.
    pub async fn run_remote_sync(
        &self,
        ctx: &JobCtx,
        sources: &server::sources::Sources,
    ) -> Result<(), ApiError> {
        let source: server::source::ActiveSource =
            Arc::from(server::source::active(self.db.clone(), sources));
        if !source.capabilities().sync {
            return Err(ApiError::unsupported(
                "the active source has no library sync",
            ));
        }
        let src = source.source().clone();
        let existing_albums = self
            .db
            .albums(&src)
            .await
            .map_err(|error| ApiError::internal(format!("database error: {error}")))?;
        let existing_albums_by_id: HashMap<String, &reader::Album> = existing_albums
            .iter()
            .map(|album| (normalize_album_id(&album.id), album))
            .collect();
        let merge_cover = |mut album: reader::Album| -> reader::Album {
            if let Some(old) = existing_albums_by_id.get(&normalize_album_id(&album.id)) {
                if album.cover_path.is_none() || old.manual_cover {
                    album.cover_path = old.cover_path.clone();
                }
                if old.manual_cover {
                    album.manual_cover = true;
                }
            }
            album
        };

        ctx.progress("fetching library", None, None, None);
        let progress_ctx = ctx.clone();
        // A rating set while the library is read and stored is newer than this snapshot.
        let fetched_at = utils::unix_now();
        // The server's play counts hold the plays up to this read, and no later one.
        let local_plays = self.db.local_play_counts(&src).await.map_err(db_error)?;
        let photo_epoch = self
            .artist_photo_epoch
            .load(std::sync::atomic::Ordering::Acquire);
        let mut snapshot = source
            .fetch_library_with_progress(Arc::new(move |file| {
                progress_ctx.progress_throttled("scanning", None, None, Some(file));
            }))
            .await
            .map_err(crate::sources::source_error)?;

        let merged_albums: Vec<reader::Album> =
            snapshot.albums.into_iter().map(merge_cover).collect();
        let total = (merged_albums.len() + snapshot.tracks.len()) as u64;
        let mut done = 0u64;
        let mut albums_dirty = ThrottledInvalidation::new(self, Table::Albums);
        for chunk in merged_albums.chunks(100) {
            if ctx.cancelled() {
                return Ok(());
            }
            source
                .upsert_albums(chunk)
                .await
                .map_err(crate::sources::source_error)?;
            done += chunk.len() as u64;
            ctx.progress("persisting", Some(done), Some(total), None);
            albums_dirty.mark();
        }
        drop(albums_dirty);
        let mut tracks_dirty = ThrottledInvalidation::new(self, Table::Tracks);
        for chunk in snapshot.tracks.chunks(100) {
            if ctx.cancelled() {
                return Ok(());
            }
            source
                .upsert_tracks(chunk)
                .await
                .map_err(crate::sources::source_error)?;
            done += chunk.len() as u64;
            ctx.progress("persisting", Some(done), Some(total), None);
            tracks_dirty.mark();
        }
        drop(tracks_dirty);
        self.db
            .replace_server_track_stats(&src, &snapshot.track_stats, fetched_at, &local_plays)
            .await
            .map_err(db_error)?;
        self.invalidate(Table::Recents);
        let is_jellyfin = sources.service_for(&src) == Some(config::MusicService::Jellyfin);
        let linked = self.db.linked_artist_keys(&src).await.map_err(db_error)?;
        let mut artists_changed = false;
        {
            let _guard = self.artist_photo_sync.lock().await;
            let clear_missing = is_jellyfin
                && self
                    .artist_photo_epoch
                    .load(std::sync::atomic::Ordering::Acquire)
                    == photo_epoch;
            for (artist, url) in &snapshot.artists {
                let Some(key) = super::artist_art::credit_key(artist, &linked) else {
                    continue;
                };
                match url {
                    Some(url) if !server::artist_photo::is_placeholder_url(url) => {
                        artists_changed |= source
                            .set_artist_image(&key, "server", Some(url))
                            .await
                            .is_ok();
                    }
                    _ if clear_missing => {
                        artists_changed |=
                            source.set_artist_image(&key, "server", None).await.is_ok();
                        artists_changed |= source.set_artist_image(&key, "web", None).await.is_ok();
                    }
                    _ => {}
                }
            }
            if artists_changed {
                self.artist_photo_epoch
                    .fetch_add(1, std::sync::atomic::Ordering::Release);
            }
        }
        match source.name_listed_artists(&snapshot.artists).await {
            Ok(0) => {
                if artists_changed {
                    self.invalidate(Table::Artists);
                }
            }
            Ok(_) => self.invalidate(Table::Artists),
            Err(error) => {
                if artists_changed {
                    self.invalidate(Table::Artists);
                }
                tracing::warn!(%error, "could not name the listed artists");
            }
        }
        let keep_keys: Vec<String> = snapshot
            .tracks
            .iter()
            .map(|track| track.id.key().into_owned())
            .collect();
        let keep_albums: Vec<String> = merged_albums.iter().map(|album| album.id.clone()).collect();
        source
            .prune(&keep_keys, &keep_albums)
            .await
            .map_err(crate::error::source_error)?;
        self.invalidate(Table::Tracks);
        self.invalidate(Table::Albums);
        if ctx.cancelled() {
            return Ok(());
        }
        self.reconcile_play_history(ctx, &source, &src, &snapshot.play_history, &keep_keys)
            .await;
        if ctx.cancelled() {
            return Ok(());
        }
        ctx.progress("indexing covers", None, None, None);
        let progress_ctx = ctx.clone();
        let covers = source
            .fetch_missing_covers(
                &merged_albums,
                &snapshot.tracks,
                Arc::new(move |album| {
                    progress_ctx.progress_throttled("indexing covers", None, None, Some(album));
                }),
            )
            .await
            .map_err(crate::sources::source_error)?;
        if !covers.is_empty() && !ctx.cancelled() {
            source
                .upsert_albums(&covers)
                .await
                .map_err(crate::sources::source_error)?;
            if let Some(session) = self.session.get() {
                session.update_album_covers(&src, &covers);
            }
            let covers: HashMap<_, _> = covers
                .iter()
                .filter_map(|album| {
                    album
                        .cover_path
                        .as_ref()
                        .map(|path| (&album.id, path.to_string_lossy().into_owned()))
                })
                .collect();
            let tracks: Vec<_> = snapshot
                .tracks
                .iter_mut()
                .filter_map(|track| {
                    let cover = covers.get(&track.album_id)?;
                    track.cover = Some(cover.clone());
                    Some(track.clone())
                })
                .collect();
            for chunk in tracks.chunks(100) {
                source
                    .upsert_tracks(chunk)
                    .await
                    .map_err(crate::sources::source_error)?;
            }
            self.invalidate(Table::Albums);
            self.invalidate(Table::Tracks);
        }
        Ok(())
    }

    /// Blend remote play counts and timestamps into the local listening logs,
    /// and push local plays that the remote server has not recorded yet.
    async fn reconcile_play_history(
        &self,
        ctx: &JobCtx,
        source: &server::source::ActiveSource,
        src: &config::Source,
        remote: &[server::source::RemotePlayRecord],
        keep_keys: &[String],
    ) {
        const MAX_PUSH_PER_TRACK: u64 = 5;
        const MAX_PUSH_PER_SYNC: usize = 50;

        let local_before = self.db.play_history(src).await.unwrap_or_default();

        if !remote.is_empty() {
            let records: Vec<db::PlayRecord> = remote
                .iter()
                .map(|r| db::PlayRecord {
                    track_key: r.track_key.clone(),
                    count: r.count,
                    last_played_at: r.last_played_at,
                })
                .collect();
            match self.db.merge_remote_play_history(src, &records).await {
                Ok(changed) if changed > 0 => {
                    self.invalidate(Table::Recents);
                    self.invalidate(Table::Tracks);
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, "could not merge remote play history");
                }
            }
        }

        if local_before.is_empty() {
            return;
        }
        let remote_counts: HashMap<&str, u64> = remote
            .iter()
            .map(|r| (r.track_key.as_str(), r.count))
            .collect();
        let present: HashSet<&str> = keep_keys.iter().map(String::as_str).collect();
        let mut pushed = 0usize;

        'outer: for record in &local_before {
            if ctx.cancelled() || pushed >= MAX_PUSH_PER_SYNC {
                break;
            }
            if !present.contains(record.track_key.as_str()) {
                continue;
            }
            let remote_count = remote_counts
                .get(record.track_key.as_str())
                .copied()
                .unwrap_or(0);
            if record.count <= remote_count {
                continue;
            }
            let delta = (record.count - remote_count).min(MAX_PUSH_PER_TRACK);
            for _ in 0..delta {
                if ctx.cancelled() || pushed >= MAX_PUSH_PER_SYNC {
                    break 'outer;
                }
                match source
                    .push_play(&record.track_key, record.last_played_at)
                    .await
                {
                    Ok(true) => pushed += 1,
                    Ok(false) => break 'outer,
                    Err(error) => {
                        tracing::debug!(
                            %error,
                            track = %record.track_key,
                            "could not push local listen to remote server"
                        );
                        if matches!(
                            error,
                            server::source::SourceError::Auth
                                | server::source::SourceError::Connectivity
                        ) {
                            break 'outer;
                        }
                        break;
                    }
                }
            }
        }
    }
}
