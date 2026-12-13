//! Apple Music implementation of the unified media-source facade.

use async_trait::async_trait;
use config::Source;
use db::Db;

use super::{
    AlbumType, ArtistView, AuthOutcome, Capabilities, FavoritesSync, LibraryActions,
    LibrarySnapshot, MediaSource, PlaylistMeta, PlaylistOps, RadioPage, RadioSeeds, SourceError,
    StreamInfo,
};

pub(super) struct AppleMusicSource {
    db: Db,
    source: Source,
    client: crate::applemusic::AppleMusicApi,
}

impl AppleMusicSource {
    /// Mirror a playlist Apple just changed as it now lists it, entry ids
    /// included, so a song added here can be removed again. Without that list
    /// the bare `refs` are mirrored instead. The change already happened on
    /// Apple's side, so a cache that fails to follow is only logged.
    async fn mirror_playlist(&self, playlist_id: &str, created: Option<&str>, refs: &[String]) {
        let listed: Result<(), SourceError> = async {
            if let Some(name) = created {
                self.db
                    .upsert_playlist_meta(&self.source, playlist_id, name, None, None)
                    .await?;
            }
            let tracks = self.fetch_playlist_entries(playlist_id).await?;
            self.upsert_tracks(&tracks).await?;
            let entries: Vec<reader::PlaylistEntry> = tracks
                .iter()
                .map(reader::PlaylistEntry::from_track)
                .filter(|entry| !entry.key.is_empty())
                .collect();
            self.set_playlist_tracks(playlist_id, &entries).await
        }
        .await;
        let Err(error) = listed else {
            return;
        };
        tracing::warn!(%error, "apple music: re-reading a changed playlist failed; mirroring the request");
        let mirrored = match created {
            Some(name) => {
                super::mirror_created(&self.db, &self.source, playlist_id, name, refs).await
            }
            None => super::mirror_added(&self.db, &self.source, playlist_id, refs).await,
        };
        if let Err(error) = mirrored {
            tracing::warn!(%error, "apple music: the playlist cache did not follow a change");
        }
    }

    pub(super) fn new(db: Db, source: Source, client: crate::applemusic::AppleMusicApi) -> Self {
        Self { db, source, client }
    }

    async fn station_page(&self, station: &str, page: u32) -> Result<RadioPage, SourceError> {
        const QUEUE_TARGET: usize = 30;
        let songs = self
            .client
            .station_queue(station, QUEUE_TARGET)
            .await
            .map_err(SourceError::Backend)?;
        Ok(RadioPage {
            tracks: songs
                .iter()
                .map(crate::applemusic::track_from_song_data)
                .collect(),
            more: Some(format!("{station}{STATION_PAGE_SEPARATOR}{page}")),
            basis: None,
        })
    }
}

#[async_trait]
impl MediaSource for AppleMusicSource {
    fn source(&self) -> &Source {
        &self.source
    }
    fn db(&self) -> &Db {
        &self.db
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            edit_tags: false,
            delete_from_disk: false,
            scan_folders: false,
            folders: false,
            browse_folders: false,
            external_devices: false,
            browser_playback: false,
            accounts: false,
            sync: true,
            downloads: true,
            uploads: false,
            storage_quota: false,
            discover: false,
            dont_recommend: false,
            music_videos: false,
            radio: RadioSeeds::ALL,
            play_queue: false,
            playlists: PlaylistOps::AddRemove,
            artist_view: ArtistView::Library,
            albums: AlbumType::Standard,
            favorites_sync: FavoritesSync::Instant,
            account_avatar: false,
            stream_quality: false,
            explicit_flags: false,
            watch_history: false,
            complete_play_history: false,
            ratings: false,
            artist_info: false,
            radio_stations: false,
            sonic_path: false,
            library_actions: LibraryActions::NONE,
        }
    }

    /// Apple's stations are song-seeded, so the seed has to be a song Apple
    /// sells: an uploaded library track has no catalog entry and therefore no
    /// station. `resolve_catalog_id` hands back the library id unchanged in
    /// that case, which is what the numeric check catches.
    async fn start_radio(&self, seed_ref: &str) -> Result<RadioPage, SourceError> {
        if seed_ref.trim().is_empty() {
            return Err(SourceError::InvalidInput("track has no id".into()));
        }
        let catalog_id = self
            .client
            .resolve_catalog_id(seed_ref)
            .await
            .map_err(SourceError::Backend)?;
        if !catalog_id.chars().all(|c| c.is_ascii_digit()) {
            return Err(SourceError::InvalidInput(
                "this track isn't in the Apple Music catalog, so it can't seed a station".into(),
            ));
        }

        let station = self
            .client
            .song_station_id(&catalog_id)
            .await
            .map_err(SourceError::Backend)?
            .ok_or_else(|| SourceError::Backend("this track has no station".to_string()))?;

        self.station_page(&station, 1).await
    }

    /// The playlist equivalent of [`start_radio`], and what Apple's own client
    /// calls autoplay: a station built from what the playlist contains, rather
    /// than from one song.
    async fn start_playlist_radio(&self, playlist_ref: &str) -> Result<RadioPage, SourceError> {
        /// Apple's own client sends ten. More than one matters: a playlist that
        /// opens with uploads would be refused on those alone, while a later
        /// catalog track still gives it something to work from.
        const SEEDS: usize = 10;

        if playlist_ref.trim().is_empty() {
            return Err(SourceError::InvalidInput("playlist has no id".into()));
        }

        let tracks = self
            .client
            .get_library_playlist_tracks(playlist_ref)
            .await
            .map_err(SourceError::Backend)?;

        let seeds: Vec<String> = tracks.iter().take(SEEDS).map(|t| t.id.clone()).collect();
        if seeds.is_empty() {
            return Err(SourceError::InvalidInput(
                "an empty playlist can't start a station".into(),
            ));
        }

        let station = self
            .client
            .playlist_station_id(playlist_ref, &seeds)
            .await
            .map_err(SourceError::Backend)?;

        self.station_page(&station, 1).await
    }

    async fn more_radio(&self, cursor: &str) -> Result<RadioPage, SourceError> {
        let (station, page) = cursor
            .rsplit_once(STATION_PAGE_SEPARATOR)
            .and_then(|(station, page)| Some((station, page.parse::<u32>().ok()?)))
            .ok_or_else(|| SourceError::InvalidInput("not an Apple Music station cursor".into()))?;
        self.station_page(station, page + 1).await
    }

    async fn download_track(
        &self,
        item_id: &str,
        progress: Option<crate::stream::stream_buffer::BufferProgressCallback>,
    ) -> Result<Vec<u8>, SourceError> {
        let token = self
            .client
            .media_user_token()
            .ok_or_else(|| SourceError::InvalidInput("no Apple Music user token".into()))?;
        crate::applemusic::stream::download_decrypted(
            item_id,
            token,
            self.client.storefront(),
            self.client.language(),
            progress,
        )
        .await
        .map_err(SourceError::Backend)
    }

    async fn resolve_stream(
        &self,
        _item_id: &str,
        _: config::StreamQuality,
    ) -> Result<StreamInfo, SourceError> {
        let token = self.client.media_user_token().unwrap_or("");
        let encoded_token =
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, token.as_bytes());

        Ok(StreamInfo {
            guard: None,
            url: format!(
                "__AM_FMP4:{_item_id}:{}:{}:{encoded_token}",
                self.client.storefront(),
                self.client.language()
            ),
            format: None,
            user_agent: None,
            duration_secs: None,
            bitrate: Some(256_000),
            content_length: None,
            loudness_db: None,
        })
    }

    async fn validate(&self) -> AuthOutcome {
        match self.client.validate().await {
            Ok(()) => AuthOutcome::Valid,
            Err(e) => {
                tracing::warn!("am.source.validate: {e}");
                if e.contains("expired") || e.contains("401") {
                    AuthOutcome::Expired
                } else {
                    AuthOutcome::Unreachable
                }
            }
        }
    }

    async fn search(
        &self,
        query: &str,
    ) -> Result<(Vec<reader::Track>, Vec<reader::Album>), SourceError> {
        if query.trim().is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let resp = self
            .client
            .search(query, "songs,albums", 25, 0)
            .await
            .map_err(SourceError::Backend)?;

        let tracks: Vec<reader::Track> = resp
            .results
            .songs
            .map(|s| {
                s.data
                    .iter()
                    .map(crate::applemusic::track_from_song_data)
                    .collect()
            })
            .unwrap_or_default();

        let albums: Vec<reader::Album> = resp
            .results
            .albums
            .map(|a| {
                a.data
                    .iter()
                    .map(|a| reader::Album {
                        id: format!("applemusic:{}", a.id),
                        title: a.attributes.name.clone(),
                        artist: a.attributes.artist_name.clone(),
                        genre: a.attributes.genreNames.join(", "),
                        year: a
                            .attributes
                            .releaseDate
                            .split('-')
                            .next()
                            .and_then(|y| y.parse().ok())
                            .unwrap_or(0),
                        cover_path: Some(std::path::PathBuf::from(format!(
                            "applemusic:{}:{}",
                            a.id,
                            crate::applemusic::artwork_url(&a.attributes.artwork.url, 600)
                        ))),
                        manual_cover: false,
                        artist_id: a.relationships.artists.data.first().map(|r| r.id.clone()),
                        artist_key: a.relationships.artists.data.first().map(|r| r.id.clone()),
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok((tracks, albums))
    }

    async fn fetch_library(&self) -> Result<LibrarySnapshot, SourceError> {
        let mut albums = Vec::new();
        let mut tracks = Vec::new();

        let library_albums = self
            .client
            .get_library_albums()
            .await
            .map_err(SourceError::Backend)?;
        for la in &library_albums {
            albums.push(crate::applemusic::album_from_library(la));
        }

        let library_songs = self
            .client
            .get_library_songs()
            .await
            .map_err(SourceError::Backend)?;
        for ls in &library_songs {
            tracks.push(crate::applemusic::track_from_library_song(ls));
        }

        Ok(LibrarySnapshot {
            albums,
            tracks,
            artists: Vec::new(),
            track_stats: Vec::new(),
            play_history: Vec::new(),
        })
    }

    async fn fetch_favorites(&self) -> Result<Vec<String>, SourceError> {
        let ids = self
            .client
            .get_favorites()
            .await
            .map_err(SourceError::Backend)?;
        Ok(ids
            .into_iter()
            .map(|id| crate::applemusic::apple_music_id(&id).key().into_owned())
            .collect())
    }

    async fn push_favorite(&self, item_id: &str, on: bool) -> Result<(), SourceError> {
        self.client
            .set_favorite(item_id, on)
            .await
            .map_err(SourceError::Backend)
    }

    async fn fetch_playlists(&self) -> Result<Vec<PlaylistMeta>, SourceError> {
        let playlists = self
            .client
            .get_library_playlists()
            .await
            .map_err(SourceError::Backend)?;
        Ok(playlists
            .into_iter()
            .map(|p| PlaylistMeta {
                id: p.id,
                name: p.attributes.name,
                image_tag: p.attributes.artwork.map(|a| {
                    reader::CoverRef::encode_url(&crate::applemusic::artwork_url(&a.url, 300))
                }),
            })
            .collect())
    }

    async fn fetch_playlist_entries(
        &self,
        playlist_id: &str,
    ) -> Result<Vec<reader::Track>, SourceError> {
        let songs = self
            .client
            .get_library_playlist_tracks(playlist_id)
            .await
            .map_err(SourceError::Backend)?;
        Ok(songs
            .iter()
            .map(crate::applemusic::track_from_playlist_entry)
            .collect())
    }

    async fn add_to_playlist(
        &self,
        playlist_id: &str,
        item_refs: &[String],
    ) -> Result<Vec<String>, SourceError> {
        self.client
            .add_to_playlist(playlist_id, item_refs)
            .await
            .map_err(SourceError::Backend)?;
        self.mirror_playlist(playlist_id, None, item_refs).await;
        Ok(item_refs.to_vec())
    }

    async fn create_playlist(
        &self,
        name: &str,
        item_refs: &[String],
    ) -> Result<String, SourceError> {
        let id = self
            .client
            .create_playlist(name, item_refs)
            .await
            .map_err(SourceError::Backend)?;
        self.mirror_playlist(&id, Some(name), item_refs).await;
        Ok(id)
    }

    async fn remove_from_playlist(
        &self,
        playlist_id: &str,
        track: &reader::Track,
        position: usize,
    ) -> Result<(), SourceError> {
        let entry_id = track
            .playlist_item_id
            .as_deref()
            .ok_or_else(|| SourceError::InvalidInput("track has no playlist-entry id".into()))?;
        self.client
            .remove_from_playlist(playlist_id, entry_id)
            .await
            .map_err(SourceError::Backend)?;
        self.remove_playlist_entry(playlist_id, position).await
    }

    async fn remote_listens(&self) -> Result<Vec<super::RemoteListen>, SourceError> {
        let items = self
            .client
            .get_recent_played_tracks()
            .await
            .map_err(SourceError::Backend)?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        // Apple Music's recent/played/tracks omits per-play timestamps; anchor
        // to the UTC day without per-index drift and mark approximate so
        // repeated polls across hours/days never duplicate plays.
        let anchor = now - (now % 86_400) + 12 * 3600;
        let mut out = Vec::new();
        for item in &items {
            let id = item["id"].as_str().unwrap_or_default();
            let attrs = &item["attributes"];
            let title = attrs["name"].as_str().unwrap_or_default();
            if id.is_empty() || title.is_empty() {
                continue;
            }
            let artist = attrs["artistName"].as_str().unwrap_or_default().to_string();
            let album = attrs["albumName"].as_str().unwrap_or_default().to_string();
            let duration_ms = attrs["durationInMillis"].as_u64().unwrap_or(0);
            out.push(super::RemoteListen {
                track_key: id.to_string(),
                title: title.to_string(),
                artist,
                artist_key: None,
                album,
                album_id: String::new(),
                duration_ms,
                played_at: anchor,
                approximate_time: true,
            });
        }
        Ok(out)
    }
}

/// A station is a generator: asking it again plays on. The page number only
/// keeps each cursor distinct from the one before it, since the daemon ends a
/// radio whose source hands back a cursor it already used.
const STATION_PAGE_SEPARATOR: char = '#';
