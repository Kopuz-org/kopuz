//! Playlists and folders.
//!
//! Every mutation goes through the active source, so a server playlist is
//! pushed to the server and a local one is only written locally -- the caller
//! never branches on which it holds. Each one invalidates the tables it
//! touched, which is how a frontend learns to re-read.
//!
//! The per-service identity of a playlist entry differs (a video id, an entry
//! id, a position), so the source trait takes the whole track for a removal or
//! a reorder. Resolving a key to that track is this service's job, not a
//! caller's.

use std::sync::Arc;
use std::sync::{Mutex, PoisonError};

use api::{
    ApiError, PlaylistCatalog, PlaylistEdit, PlaylistFolderInfo, PlaylistInfo, PlaylistPrivacy,
    PlaylistReorder, Table,
};

use crate::session::SessionHandle;
use crate::sources::source_error;

pub struct PlaylistService {
    db: db::Db,
    session: SessionHandle,
    favorites: std::sync::OnceLock<Arc<crate::FavoritesService>>,
    recovery: crate::sources::SessionRepair,
}

fn db_error(error: db::DbError) -> ApiError {
    ApiError::internal(format!("database error: {error}"))
}

fn require_name(name: &str) -> Result<(), ApiError> {
    match name.trim() {
        "" => Err(ApiError::invalid_input("a playlist needs a name")),
        _ => Ok(()),
    }
}

impl PlaylistService {
    pub fn new(db: db::Db, session: SessionHandle) -> Arc<Self> {
        Arc::new(Self {
            db,
            session,
            favorites: std::sync::OnceLock::new(),
            recovery: crate::sources::SessionRepair::new(),
        })
    }

    pub fn attach_sources(&self, sources: &Arc<crate::SourceService>) {
        let _ = self.recovery.set(Arc::downgrade(sources));
    }

    /// Late-bound like the artwork service's siblings; without it a sync skips the favorites pull.
    pub fn attach_favorites(&self, favorites: Arc<crate::FavoritesService>) {
        let _ = self.favorites.set(favorites);
    }

    fn active(&self) -> config::Source {
        self.session.sources().active.clone()
    }

    fn active_source(&self) -> server::source::ActiveSource {
        Arc::from(server::source::active(
            self.db.clone(),
            &self.session.sources(),
        ))
    }

    pub async fn catalog(&self) -> Result<PlaylistCatalog, ApiError> {
        let sources = self.session.sources();
        let store = self
            .db
            .load_playlists(&sources.active)
            .await
            .map_err(db_error)?;

        let first_keys: Vec<String> = store
            .playlists
            .iter()
            .filter_map(|playlist| playlist.tracks.first().cloned())
            .collect();
        let first_tracks: std::collections::HashMap<String, reader::Track> = self
            .db
            .tracks_by_keys(&sources.active, &first_keys)
            .await
            .map_err(db_error)?
            .into_iter()
            .map(|track| (track.id.key().into_owned(), track))
            .collect();
        Ok(PlaylistCatalog {
            playlists: store
                .playlists
                .into_iter()
                .map(|playlist| PlaylistInfo {
                    artwork: crate::artwork::playlist_ref(
                        &playlist,
                        sources.server.as_ref(),
                        playlist
                            .tracks
                            .first()
                            .and_then(|key| first_tracks.get(key)),
                    ),
                    id: playlist.id,
                    name: playlist.name,
                    track_keys: playlist.tracks,
                })
                .collect(),
            folders: store
                .folders
                .into_iter()
                .map(|folder| PlaylistFolderInfo {
                    id: folder.id,
                    name: folder.name,
                    playlist_ids: folder.playlist_ids,
                })
                .collect(),
        })
    }

    /// The track behind one entry of a playlist, which the source needs to
    /// identify that entry on its own terms.
    async fn entry_track(
        &self,
        playlist_id: &str,
        index: usize,
    ) -> Result<reader::Track, ApiError> {
        let source = self.active();
        let entry = self
            .entries(playlist_id)
            .await?
            .into_iter()
            .nth(index)
            .ok_or_else(|| ApiError::not_found("no such playlist entry"))?;
        let mut track = self
            .db
            .tracks_by_keys(&source, std::slice::from_ref(&entry.key))
            .await
            .map_err(db_error)?
            .into_iter()
            .next()
            .ok_or_else(|| ApiError::not_found("the playlist entry names an unknown track"))?;
        track.playlist_item_id = entry.item_id;
        Ok(track)
    }

    async fn entries(&self, playlist_id: &str) -> Result<Vec<reader::PlaylistEntry>, ApiError> {
        self.db
            .playlist_entries(&self.active(), playlist_id)
            .await
            .map_err(db_error)
    }

    pub async fn create(&self, name: &str, keys: &[String]) -> Result<String, ApiError> {
        require_name(name)?;
        let id = self
            .active_source()
            .create_playlist(name, keys)
            .await
            .map_err(source_error)?;
        self.session.invalidate(Table::Playlists);
        Ok(id)
    }

    /// A playlist of the M3U entries the library has, in the file's order.
    pub async fn import(
        &self,
        name: &str,
        m3u: &str,
        base_dir: Option<&str>,
    ) -> Result<api::PlaylistImport, ApiError> {
        let entries = crate::m3u::parse(m3u);
        if entries.is_empty() {
            return Err(ApiError::invalid_input("the playlist file lists no songs"));
        }
        let library = self.library_for_matching().await?;
        let matched = crate::m3u::match_entries(&entries, base_dir, &library, |_| false);
        let missing: Vec<String> = entries
            .iter()
            .zip(&matched)
            .filter(|(_, key)| key.is_none())
            .map(|(entry, _)| entry.location.clone())
            .collect();
        let keys: Vec<String> = matched.into_iter().flatten().collect();
        if keys.is_empty() {
            return Err(ApiError::not_found(
                "none of the playlist's songs are in the library",
            ));
        }
        let matched = u32::try_from(keys.len()).unwrap_or(u32::MAX);
        let id = self.create(name, &keys).await?;
        Ok(api::PlaylistImport {
            id,
            matched,
            missing,
        })
    }

    /// Each M3U entry as the file wrote it, and the key it plays as: the library's, or the path of a file
    /// that is there. Nothing is saved.
    pub async fn locate(
        &self,
        m3u: &str,
        base_dir: Option<String>,
    ) -> Result<(Vec<String>, Vec<Option<String>>), ApiError> {
        let entries = crate::m3u::parse(m3u);
        if entries.is_empty() {
            return Err(ApiError::invalid_input("the playlist file lists no songs"));
        }
        let library = self.library_for_matching().await?;
        tokio::task::spawn_blocking(move || {
            let on_disk = |path: &str| std::path::Path::new(path).is_file();
            let keys = crate::m3u::match_entries(&entries, base_dir.as_deref(), &library, on_disk);
            let names = entries.into_iter().map(|entry| entry.location).collect();
            (names, keys)
        })
        .await
        .map_err(|error| ApiError::internal(format!("could not match the playlist: {error}")))
    }

    async fn library_for_matching(&self) -> Result<Vec<crate::m3u::LibraryTrack>, ApiError> {
        const PAGE: u32 = 2_000;
        let filter = db::TrackFilter::new(self.active());
        let mut library = Vec::new();
        let mut offset = 0;
        loop {
            let page = self
                .db
                .tracks_page(
                    &filter,
                    db::Page {
                        offset,
                        limit: PAGE,
                    },
                )
                .await
                .map_err(db_error)?;
            let fetched = page.len();
            library.extend(page.into_iter().map(|track| crate::m3u::LibraryTrack {
                key: track.id.key().into_owned(),
                title: track.title,
                artist: track.artist,
            }));
            if fetched < PAGE as usize {
                return Ok(library);
            }
            offset += PAGE;
        }
    }

    pub async fn rename(&self, id: &str, name: &str) -> Result<(), ApiError> {
        require_name(name)?;
        let source = self.active_source();
        if source.capabilities().library_actions.playlist_details {
            let details = server::source::PlaylistDetails {
                name: Some(name.to_string()),
                ..Default::default()
            };
            source
                .edit_playlist(id, &details)
                .await
                .map_err(source_error)?;
        }
        source
            .upsert_playlist_meta(id, name, None, None)
            .await
            .map_err(source_error)?;
        self.session.invalidate(Table::Playlists);
        Ok(())
    }

    /// Push edited details to the remote when supported, then mirror any rename locally.
    pub async fn edit(&self, id: &str, edit: PlaylistEdit) -> Result<(), ApiError> {
        use server::ytmusic::discover::Privacy;
        edit.name.as_deref().map_or(Ok(()), require_name)?;
        if edit.description.is_some() || edit.privacy.is_some() {
            let source = self.active_source();
            if !source.capabilities().library_actions.playlist_details {
                return Err(ApiError::unsupported("playlist details"));
            }
            let details = server::source::PlaylistDetails {
                name: edit.name.clone(),
                description: edit.description,
                privacy: edit.privacy.map(|privacy| match privacy {
                    PlaylistPrivacy::Private => Privacy::Private,
                    PlaylistPrivacy::Unlisted => Privacy::Unlisted,
                    PlaylistPrivacy::Public => Privacy::Public,
                }),
            };
            source
                .edit_playlist(id, &details)
                .await
                .map_err(source_error)?;
            if let Some(name) = edit.name {
                source
                    .upsert_playlist_meta(id, &name, None, None)
                    .await
                    .map_err(source_error)?;
            }
            self.session.invalidate(Table::Playlists);
            return Ok(());
        }
        match edit.name {
            Some(name) => self.rename(id, &name).await,
            None => {
                self.session.invalidate(Table::Playlists);
                Ok(())
            }
        }
    }

    pub async fn delete(&self, id: &str) -> Result<(), ApiError> {
        use server::source::{Refusal, SourceError};
        let source = self.active_source();
        // Only an expired sign-in or a server that forbids it stops the delete:
        // an unreachable source or a playlist the remote no longer has would
        // otherwise leave a row nobody can remove.
        match source.delete_remote_playlist(id).await {
            Ok(()) => {}
            Err(error @ (SourceError::Auth | SourceError::Refused(Refusal::NotAllowed, _))) => {
                return Err(source_error(error));
            }
            Err(error) => {
                tracing::warn!(%error, playlist = id, "remote playlist delete failed; deleting locally");
            }
        }
        source.delete_playlist(id).await.map_err(source_error)?;
        self.session.invalidate(Table::Playlists);

        self.session.invalidate(Table::Folders);
        Ok(())
    }

    /// `state` outlives a retry, so one that resumes after a recovered session
    /// adds no track twice. A switch to another source while the session was
    /// recovered ends the add: the rest is not the new source's to take.
    pub async fn add_tracks(
        &self,
        id: &str,
        keys: &[String],
        state: &Mutex<TrackAdd>,
    ) -> Result<(), ApiError> {
        let source = self.active_source();
        let mut add = std::mem::take(&mut *state.lock().unwrap_or_else(PoisonError::into_inner));
        if add
            .source
            .as_ref()
            .is_some_and(|started| started != source.source())
        {
            return Err(ApiError::new(
                api::ErrorCode::Conflict,
                "the source changed before every track was added",
            ));
        }
        add.source = Some(source.source().clone());
        let result = source
            .add_to_playlist_from(id, keys, &mut add.progress)
            .await;
        *state.lock().unwrap_or_else(PoisonError::into_inner) = add;
        self.session.invalidate(Table::Playlists);
        result.map(|_| ()).map_err(source_error)
    }

    pub async fn remove_track(&self, id: &str, index: u32) -> Result<(), ApiError> {
        let index = index as usize;
        let track = self.entry_track(id, index).await?;
        self.active_source()
            .remove_from_playlist(id, &track, index)
            .await
            .map_err(source_error)?;
        self.session.invalidate(Table::Playlists);
        Ok(())
    }

    pub async fn reorder(&self, id: &str, reorder: PlaylistReorder) -> Result<(), ApiError> {
        let (from, to) = (reorder.from as usize, reorder.to as usize);
        let mut keys = self.entries(id).await?;
        if from >= keys.len() || to >= keys.len() {
            return Err(ApiError::invalid_input("playlist position out of range"));
        }
        let track = self.entry_track(id, from).await?;
        let moved = keys.remove(from);
        keys.insert(to, moved);
        self.active_source()
            .reorder_playlist(id, &keys, &track, to)
            .await
            .map_err(source_error)?;
        self.session.invalidate(Table::Playlists);
        Ok(())
    }

    /// Pull one playlist's contents again, a page at a time.
    ///
    /// Each page is written and announced before the next is fetched, so a
    /// long playlist fills in as it arrives rather than appearing all at once
    /// at the end -- and it does so for every frontend watching, not just the
    /// one that asked. Every visit pulls fresh contents so changes made
    /// elsewhere show up at once.
    ///
    /// Gated on `sync`, not on the playlist ops. A local playlist has no
    /// remote to pull from: the default entry fetch answers with an empty
    /// page, and the closing sweep then takes the rows that *are* its
    /// contents. Local advertises `Reorder`, so gating on the ops let it in.
    pub async fn refresh(&self, id: &str) -> Result<(), ApiError> {
        let source = self.active_source();
        if !source.capabilities().sync {
            return Ok(());
        }

        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or_default();
        let mut cursor: Option<String> = None;
        let mut position: i64 = 0;
        let mut cursors = std::collections::HashSet::new();

        loop {
            let page = source
                .fetch_playlist_entries_page(id, cursor.clone())
                .await
                .map_err(source_error)?;
            let next = page.next.clone();
            let page_refs: Vec<reader::PlaylistEntry> = page
                .tracks
                .iter()
                .map(reader::PlaylistEntry::from_track)
                .filter(|entry| !entry.key.is_empty())
                .collect();
            for chunk in page.tracks.chunks(100) {
                source.upsert_tracks(chunk).await.map_err(source_error)?;
            }
            source
                .upsert_playlist_tracks_page(id, &page_refs, position, epoch)
                .await
                .map_err(source_error)?;
            position += page_refs.len() as i64;
            self.session.invalidate(Table::Tracks);
            self.session.invalidate(Table::Playlists);
            match next {
                Some(next) => {
                    if !cursors.insert(next.clone()) {
                        return Err(ApiError::internal("playlist pagination repeated a cursor"));
                    }
                    cursor = Some(next);
                }
                None => break,
            }
        }

        source
            .sweep_playlist_tracks(id, epoch)
            .await
            .map_err(source_error)?;
        self.session.invalidate(Table::Playlists);
        self.session.invalidate(Table::Tracks);
        Ok(())
    }

    pub async fn create_folder(&self, name: &str) -> Result<String, ApiError> {
        let id = uuid::Uuid::new_v4().to_string();
        self.active_source()
            .create_folder(&id, name)
            .await
            .map_err(source_error)?;
        self.session.invalidate(Table::Folders);
        Ok(id)
    }

    pub async fn rename_folder(&self, id: &str, name: &str) -> Result<(), ApiError> {
        self.active_source()
            .rename_folder(id, name)
            .await
            .map_err(source_error)?;
        self.session.invalidate(Table::Folders);
        Ok(())
    }

    pub async fn delete_folder(&self, id: &str) -> Result<(), ApiError> {
        self.active_source()
            .delete_folder(id)
            .await
            .map_err(source_error)?;
        self.session.invalidate(Table::Folders);
        Ok(())
    }

    pub async fn move_playlist(
        &self,
        playlist_id: &str,
        folder_id: Option<&str>,
    ) -> Result<(), ApiError> {
        self.active_source()
            .set_playlist_folder(playlist_id, folder_id)
            .await
            .map_err(source_error)?;
        self.session.invalidate(Table::Folders);
        Ok(())
    }
}

impl PlaylistService {
    /// Pull the server's playlists and their contents.
    ///
    /// Publish the listing before fetching entries; drop absent playlists
    /// after the full sync succeeds.
    pub fn spawn_sync(
        self: &Arc<Self>,
        runner: &crate::jobs::JobRunner,
        trigger: crate::jobs::Trigger,
    ) -> Result<api::JobRef, ApiError> {
        let service = self.clone();
        runner.start_as(api::JobKind::PlaylistSync, trigger, move |ctx| async move {
            let mut synced = None;
            let result = crate::sources::recovering_through(&service.recovery, || {
                let source = service.active_source();
                synced = Some(source.source().clone());
                let (service, ctx) = (&service, &ctx);
                async move { service.sync(ctx, &source).await }
            })
            .await;
            if let (Ok(()), Some(source_id)) = (&result, synced)
                && !ctx.cancelled()
            {
                crate::auto_sync::mark_synced(&service.db, api::JobKind::PlaylistSync, &source_id)
                    .await;
            }
            result
        })
    }

    async fn sync(
        &self,
        ctx: &crate::jobs::JobCtx,
        source: &server::source::ActiveSource,
    ) -> Result<(), ApiError> {
        if !source.capabilities().sync {
            return Err(ApiError::unsupported(
                "the active source has no playlist sync",
            ));
        }
        // A server's liked-songs playlist is built from its favorites, so those come first; nobody asked for them, so the pull keeps its staleness gate.
        if let Some(favorites) = self.favorites.get()
            && let Err(error) = favorites
                .sync(
                    server::sync::SyncReason::Interval,
                    crate::favorites::Import::UnlessRecent,
                    Some(ctx),
                )
                .await
        {
            tracing::warn!(%error, "favorites pull before the playlist sync failed");
        }
        let existing = self
            .db
            .load_playlists(&self.active())
            .await
            .map_err(db_error)?
            .playlists;

        ctx.progress("fetching playlists", None, None, None);
        let metas = source.fetch_playlists().await.map_err(source_error)?;
        let total = metas.len() as u64;

        for meta in &metas {
            let existing_cover = existing
                .iter()
                .find(|playlist| playlist.id == meta.id)
                .and_then(|playlist| playlist.cover_path.clone())
                .map(|path| path.to_string_lossy().into_owned());
            source
                .upsert_playlist_meta(
                    &meta.id,
                    &meta.name,
                    existing_cover.as_deref(),
                    meta.image_tag.as_deref(),
                )
                .await
                .map_err(source_error)?;
        }
        self.session.invalidate(Table::Playlists);

        let mut seen: std::collections::HashSet<reader::TrackId> = std::collections::HashSet::new();
        for (index, meta) in metas.iter().enumerate() {
            if ctx.cancelled() {
                return Ok(());
            }
            ctx.progress(
                "fetching playlists",
                Some(index as u64 + 1),
                Some(total),
                None,
            );
            sync_entries(source.as_ref(), &meta.id, &mut seen).await?;
            self.session.invalidate(Table::Playlists);
            self.session.invalidate(Table::Tracks);
        }

        if ctx.cancelled() {
            return Ok(());
        }
        for stale in existing
            .iter()
            .filter(|playlist| !metas.iter().any(|meta| meta.id == playlist.id))
        {
            source
                .delete_playlist(&stale.id)
                .await
                .map_err(source_error)?;
        }
        self.session.invalidate(Table::Tracks);
        self.session.invalidate(Table::Playlists);
        Ok(())
    }
}

async fn sync_entries(
    source: &dyn server::source::MediaSource,
    id: &str,
    seen: &mut std::collections::HashSet<reader::TrackId>,
) -> Result<(), ApiError> {
    let entries = source
        .fetch_playlist_entries(id)
        .await
        .map_err(source_error)?;
    let track_keys: Vec<reader::PlaylistEntry> = entries
        .iter()
        .map(reader::PlaylistEntry::from_track)
        .filter(|entry| !entry.key.is_empty())
        .collect();

    let fresh: Vec<reader::Track> = entries
        .into_iter()
        .filter(|track| seen.insert(track.id.clone()))
        .collect();
    for chunk in fresh.chunks(100) {
        source.upsert_tracks(chunk).await.map_err(source_error)?;
    }
    source
        .set_playlist_tracks(id, &track_keys)
        .await
        .map_err(source_error)?;
    Ok(())
}

/// An add of tracks to a playlist, as far as it got and on which source.
#[derive(Debug, Default)]
pub struct TrackAdd {
    source: Option<config::Source>,
    progress: server::source::AddProgress,
}

#[cfg(test)]
mod tests {
    use super::sync_entries;
    use server::source::{AuthOutcome, Capabilities, MediaSource, SourceError, StreamInfo};

    #[derive(Clone, Copy)]
    enum Reply {
        FetchFailure,
        WriteFailure,
        Empty,
    }

    struct Source {
        inner: Box<dyn MediaSource>,
        reply: Reply,
    }

    #[async_trait::async_trait]
    impl MediaSource for Source {
        fn source(&self) -> &config::Source {
            self.inner.source()
        }
        fn db(&self) -> &db::Db {
            self.inner.db()
        }
        fn capabilities(&self) -> Capabilities {
            self.inner.capabilities()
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
            track: &reader::Track,
            position: usize,
        ) -> Result<(), SourceError> {
            self.inner.remove_from_playlist(id, track, position).await
        }
        async fn resolve_stream(
            &self,
            key: &str,
            quality: config::StreamQuality,
        ) -> Result<StreamInfo, SourceError> {
            self.inner.resolve_stream(key, quality).await
        }
        async fn validate(&self) -> AuthOutcome {
            self.inner.validate().await
        }
        async fn fetch_favorites(&self) -> Result<Vec<String>, SourceError> {
            self.inner.fetch_favorites().await
        }
        async fn push_favorite(&self, key: &str, on: bool) -> Result<(), SourceError> {
            self.inner.push_favorite(key, on).await
        }
        async fn fetch_playlist_entries(&self, _: &str) -> Result<Vec<reader::Track>, SourceError> {
            match self.reply {
                Reply::FetchFailure => Err(SourceError::Connectivity),
                Reply::Empty => Ok(Vec::new()),
                Reply::WriteFailure => Ok(vec![
                    serde_json::from_value(serde_json::json!({
                        "id": {"Local": "/new.flac"}, "album_id": "album", "title": "New",
                        "artist": "Artist", "album": "Album", "duration": 60, "khz": 44,
                        "track_number": null, "disc_number": null
                    }))
                    .expect("track"),
                ]),
            }
        }
        async fn upsert_tracks(&self, tracks: &[reader::Track]) -> Result<(), SourceError> {
            match self.reply {
                Reply::WriteFailure => Err(SourceError::Backend("write failed".into())),
                _ => self.inner.upsert_tracks(tracks).await,
            }
        }
    }

    struct NoTracks;

    #[async_trait::async_trait]
    impl crate::session::QueueMaterializer for NoTracks {
        async fn materialize(
            &self,
            _: &api::QueueContext,
        ) -> Result<Vec<reader::Track>, api::ApiError> {
            Ok(Vec::new())
        }
    }

    fn on(source: &config::Source) -> std::sync::Arc<server::sources::Sources> {
        std::sync::Arc::new(server::sources::Sources {
            active: source.clone(),
            ..Default::default()
        })
    }

    #[tokio::test]
    async fn a_resumed_add_continues_on_its_source_and_stops_on_another() {
        use super::{PlaylistService, TrackAdd};
        use server::source::AddProgress;
        use std::sync::Mutex;

        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("playlist.db")).await.expect("db");
        let a = config::Source::LocalLibrary("local:a".into());
        let b = config::Source::LocalLibrary("local:b".into());
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player starts");
        let session = crate::session::SessionHandle::spawn_with_player(
            std::sync::Arc::new(NoTracks),
            player,
            crate::PlaybackServices {
                sources: on(&a),
                ..Default::default()
            },
        );
        let service = PlaylistService::new(database.clone(), session.clone());
        let keys: Vec<String> = ["/1.flac", "/2.flac", "/3.flac"].map(String::from).to_vec();
        let stopped_after_one = || {
            Mutex::new(TrackAdd {
                source: Some(a.clone()),
                progress: AddProgress {
                    done: 1,
                    unmirrored: Vec::new(),
                },
            })
        };
        let entries = |source: config::Source, id: String| {
            let database = database.clone();
            async move {
                database
                    .playlist_entries(&source, &id)
                    .await
                    .expect("entries")
                    .into_iter()
                    .map(|entry| entry.key)
                    .collect::<Vec<_>>()
            }
        };

        let on_a = service
            .active_source()
            .create_playlist("Mix", &[])
            .await
            .expect("playlist");
        service
            .add_tracks(&on_a, &keys, &stopped_after_one())
            .await
            .expect("resumed on the same source");
        assert_eq!(entries(a.clone(), on_a).await, ["/2.flac", "/3.flac"]);

        session.set_sources(on(&b));
        let on_b = service
            .active_source()
            .create_playlist("Mix", &[])
            .await
            .expect("playlist");
        let error = service
            .add_tracks(&on_b, &keys, &stopped_after_one())
            .await
            .expect_err("another source");
        assert_eq!(error.code, api::ErrorCode::Conflict);
        assert!(entries(b, on_b).await.is_empty());
    }

    /// A Subsonic server that refuses every call with the error `code`.
    async fn refusing(code: u32) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("addr"));
        let body = format!(
            r#"{{"subsonic-response":{{"status":"failed","version":"1.16.1","error":{{"code":{code},"message":"no"}}}}}}"#
        );
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request).await;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        url
    }

    #[tokio::test]
    async fn a_delete_the_server_forbids_keeps_the_playlist() {
        const NOT_ALLOWED: u32 = 50;
        const NOT_FOUND: u32 = 70;
        for (code, kept) in [(NOT_ALLOWED, true), (NOT_FOUND, false)] {
            let dir = tempfile::tempdir().expect("tempdir");
            let database = db::init(&dir.path().join("playlist.db")).await.expect("db");
            let mut server = config::MusicServer::new_with_service(
                "Navidrome".into(),
                refusing(code).await,
                config::MusicService::Subsonic,
            );
            server.access_token = Some("secret".into());
            server.user_id = Some("user".into());
            server.id = Some("srv".into());
            let source = config::Source::Server("srv".into());
            database
                .set_playlist_tracks(&source, "shared", &[reader::PlaylistEntry::of("song")])
                .await
                .expect("playlist");
            let player =
                player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                    .expect("headless player starts");
            let session = crate::session::SessionHandle::spawn_with_player(
                std::sync::Arc::new(NoTracks),
                player,
                crate::PlaybackServices {
                    sources: std::sync::Arc::new(server::sources::Sources {
                        active: source.clone(),
                        server: Some(server),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            );
            let deleted = super::PlaylistService::new(database.clone(), session)
                .delete("shared")
                .await;

            assert_eq!(
                deleted.err().map(|error| error.code),
                kept.then_some(api::ErrorCode::InvalidInput),
                "{code}"
            );
            let left = database.load_playlists(&source).await.expect("playlists");
            assert_eq!(!left.playlists.is_empty(), kept, "{code}");
        }
    }

    #[tokio::test]
    async fn failed_fetch_or_write_preserves_membership_but_successful_empty_clears_it() {
        for reply in [Reply::FetchFailure, Reply::WriteFailure, Reply::Empty] {
            let dir = tempfile::tempdir().expect("tempdir");
            let database = db::init(&dir.path().join("playlist.db")).await.expect("db");
            let source = Source {
                inner: server::source::local(database.clone(), config::Source::default()),
                reply,
            };
            let id = source
                .create_playlist("Saved", &["/old.flac".into()])
                .await
                .expect("playlist");
            let result = sync_entries(&source, &id, &mut Default::default()).await;
            let entries = database
                .playlist_entries(source.source(), &id)
                .await
                .expect("entries");
            match reply {
                Reply::Empty => {
                    assert!(result.is_ok());
                    assert!(entries.is_empty());
                }
                _ => {
                    assert!(result.is_err());
                    assert_eq!(entries.len(), 1);
                    assert_eq!(entries[0].key, "/old.flac");
                }
            }
        }
    }
}
