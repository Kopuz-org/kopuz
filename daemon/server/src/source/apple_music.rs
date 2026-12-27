//! Apple Music implementation of the unified media-source facade.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use config::Source;
use db::Db;

use crate::applemusic::{
    album_from_library, album_to_discover_item, album_to_remote_album, apple_music_id,
    artist_banner_url, artist_to_discover_item, artist_to_yt_artist, artist_view_to_browse_page,
    artwork_url, best_artist_match, catalog_playlist_to_page, decode_artist_view, is_catalog_id,
    is_catalog_playlist_id, is_library_album_id, is_library_artist_id, playlist_to_discover_item,
    raw_album_id, resolve_library_artist_ids, track_from_library_song, track_from_playlist_entry,
    track_from_song_data, types,
};
use crate::ytmusic::discover::{BrowsePage, DiscoverItem, ItemActions, YtArtist};

use super::{
    AlbumType, ArtistLookup, ArtistView, AuthOutcome, Capabilities, FavoritesSync, LibraryActions,
    LibrarySnapshot, MediaSource, PlaylistMeta, PlaylistOps, PlaylistPage, RadioPage, RadioSeeds,
    RemoteAlbum, SourceError, StreamInfo,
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
            tracks: songs.iter().map(track_from_song_data).collect(),
            more: Some(format!("{station}{STATION_PAGE_SEPARATOR}{page}")),
            basis: None,
        })
    }

    async fn resolve_artist_catalog_id(&self, id: &str) -> Result<Option<String>, SourceError> {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        if is_catalog_id(trimmed) {
            return Ok(Some(trimmed.to_string()));
        }
        if is_library_artist_id(trimmed) {
            let resolved = self
                .client
                .resolve_library_artist_catalog(trimmed)
                .await
                .map_err(map_artist_fetch_error)?;
            if resolved.catalog_id.is_some() {
                return Ok(resolved.catalog_id);
            }
            if let Some(name) = resolved.name.as_deref() {
                return self.resolve_artist_id(name).await;
            }
            return Ok(None);
        }
        self.resolve_artist_id(trimmed).await
    }
}

fn map_artist_fetch_error(error: crate::applemusic::api::ArtistFetchError) -> SourceError {
    match error {
        crate::applemusic::api::ArtistFetchError::NotFound(msg) => SourceError::NotFound(msg),
        crate::applemusic::api::ArtistFetchError::Auth(_) => SourceError::Auth,
        crate::applemusic::api::ArtistFetchError::Backend(msg) => SourceError::Backend(msg),
    }
}

fn link_search_results(
    tracks: &mut [reader::Track],
    albums: &mut [reader::Album],
    artists: &[types::ArtistSearchData],
) {
    if artists.is_empty() {
        return;
    }
    let mut by_name: HashMap<String, Option<&str>> = HashMap::new();
    for artist in artists
        .iter()
        .filter(|a| is_catalog_id(&a.id) && !a.attributes.name.trim().is_empty())
    {
        let key = artist.attributes.name.trim().to_lowercase();
        match by_name.entry(key) {
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(Some(artist.id.as_str()));
            }
            std::collections::hash_map::Entry::Occupied(mut slot) => {
                if *slot.get() != Some(artist.id.as_str()) {
                    slot.insert(None);
                }
            }
        }
    }
    if by_name.is_empty() {
        return;
    }
    for track in tracks {
        for credit in &mut track.credits {
            if credit.id.is_none()
                && let Some(&Some(cid)) = by_name.get(&credit.name.trim().to_lowercase())
            {
                credit.id = Some(cid.to_string());
                credit.key = Some(cid.to_string());
            }
        }
    }
    for album in albums {
        if album.artist_id.is_none()
            && let Some(&Some(cid)) = by_name.get(&album.artist.trim().to_lowercase())
        {
            album.artist_id = Some(cid.to_string());
            album.artist_key = Some(cid.to_string());
        }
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
            artist_view: ArtistView::Remote,
            albums: AlbumType::Standard,
            favorites_sync: FavoritesSync::Instant,
            account_avatar: false,
            stream_quality: false,
            explicit_flags: true,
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

    fn web_url(&self, track: &reader::Track) -> Option<String> {
        let key = track.id.key();
        is_catalog_id(&key).then(|| {
            format!(
                "https://music.apple.com/{}/song/{key}",
                self.client.storefront()
            )
        })
    }

    fn album_web_url(&self, browse_id: &str) -> Option<String> {
        let id = raw_album_id(browse_id);
        is_catalog_id(id).then(|| {
            format!(
                "https://music.apple.com/{}/album/{id}",
                self.client.storefront()
            )
        })
    }

    fn artist_web_url(&self, artist_id: &str) -> Option<String> {
        is_catalog_id(artist_id).then(|| {
            format!(
                "https://music.apple.com/{}/artist/{artist_id}",
                self.client.storefront()
            )
        })
    }

    fn playlist_web_url(&self, playlist_id: &str) -> Option<String> {
        is_catalog_playlist_id(playlist_id).then(|| {
            format!(
                "https://music.apple.com/{}/playlist/{playlist_id}",
                self.client.storefront()
            )
        })
    }

    async fn resolve_artist_id(&self, name: &str) -> Result<Option<String>, SourceError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let resp = self
            .client
            .search(trimmed, "artists", 10, 0)
            .await
            .map_err(SourceError::Backend)?;
        let candidates = resp
            .results
            .artists
            .map(|list| list.data)
            .unwrap_or_default();
        Ok(best_artist_match(trimmed, &candidates))
    }

    async fn fetch_artist(&self, channel_id: &str) -> Result<YtArtist, SourceError> {
        let catalog_id = self
            .resolve_artist_catalog_id(channel_id)
            .await?
            .ok_or_else(|| {
                SourceError::NotFound(format!(
                    "artist '{channel_id}' not found in Apple Music catalog"
                ))
            })?;
        let artist = self
            .client
            .get_artist(&catalog_id)
            .await
            .map_err(map_artist_fetch_error)?;
        Ok(artist_to_yt_artist(&artist))
    }

    async fn fetch_artist_image(
        &self,
        artist: &reader::ArtistCredit,
    ) -> Result<ArtistLookup, SourceError> {
        let Some(id) = artist
            .id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok(ArtistLookup::default());
        };
        let catalog_id = if is_catalog_id(id) {
            id.to_string()
        } else if is_library_artist_id(id) {
            let resolved = self
                .client
                .resolve_library_artist_catalog(id)
                .await
                .map_err(map_artist_fetch_error)?;
            if let Some(artwork) = resolved.artwork.as_ref().filter(|a| !a.url.is_empty()) {
                return Ok(ArtistLookup {
                    image: Some(artwork_url(&artwork.url, 600)),
                    name: resolved.name,
                });
            }
            match resolved.catalog_id {
                Some(cid) => cid,
                None => return Ok(ArtistLookup::default()),
            }
        } else {
            return Ok(ArtistLookup::default());
        };

        let summary = self
            .client
            .get_artist_summary(&catalog_id)
            .await
            .map_err(SourceError::Backend)?;
        Ok(ArtistLookup {
            image: artist_banner_url(&summary.attributes),
            name: (!summary.attributes.name.is_empty()).then_some(summary.attributes.name),
        })
    }

    async fn browse_page(
        &self,
        id: &str,
        continuation: Option<&str>,
    ) -> Result<BrowsePage, SourceError> {
        let Some((artist_id, view)) = decode_artist_view(id) else {
            return Err(SourceError::InvalidInput(format!(
                "unknown Apple Music catalog page: {id}"
            )));
        };
        let is_cont = continuation.is_some();
        match view {
            "top-songs" => {
                let page = self
                    .client
                    .get_artist_view_page::<types::TrackData>(artist_id, view, continuation)
                    .await
                    .map_err(SourceError::Backend)?;
                let items = page
                    .data
                    .iter()
                    .map(|song| {
                        DiscoverItem::Song(
                            Box::new(track_from_song_data(song)),
                            ItemActions::default(),
                        )
                    })
                    .collect();
                Ok(artist_view_to_browse_page(
                    view,
                    &page.attributes.title,
                    items,
                    page.next,
                    is_cont,
                ))
            }
            "featured-playlists" => {
                let page = self
                    .client
                    .get_artist_view_page::<types::PlaylistData>(artist_id, view, continuation)
                    .await
                    .map_err(SourceError::Backend)?;
                let items = page.data.iter().map(playlist_to_discover_item).collect();
                Ok(artist_view_to_browse_page(
                    view,
                    &page.attributes.title,
                    items,
                    page.next,
                    is_cont,
                ))
            }
            "similar-artists" => {
                let page = self
                    .client
                    .get_artist_view_page::<types::ArtistSearchData>(artist_id, view, continuation)
                    .await
                    .map_err(SourceError::Backend)?;
                let items = page.data.iter().map(artist_to_discover_item).collect();
                Ok(artist_view_to_browse_page(
                    view,
                    &page.attributes.title,
                    items,
                    page.next,
                    is_cont,
                ))
            }
            "latest-release" | "featured-albums" | "full-albums" | "singles" | "live-albums"
            | "compilation-albums" | "appears-on-albums" => {
                let page = self
                    .client
                    .get_artist_view_page::<types::AlbumData>(artist_id, view, continuation)
                    .await
                    .map_err(SourceError::Backend)?;
                let items = page.data.iter().map(album_to_discover_item).collect();
                Ok(artist_view_to_browse_page(
                    view,
                    &page.attributes.title,
                    items,
                    page.next,
                    is_cont,
                ))
            }
            _ => Err(SourceError::InvalidInput(format!(
                "unsupported Apple Music artist view: {view}"
            ))),
        }
    }

    async fn fetch_album(&self, browse_id: &str) -> Result<RemoteAlbum, SourceError> {
        let raw = raw_album_id(browse_id);
        let catalog_id = if is_catalog_id(raw) {
            raw.to_string()
        } else if is_library_album_id(raw) {
            self.client
                .resolve_library_album_catalog_id(raw)
                .await
                .map_err(SourceError::Backend)?
                .ok_or_else(|| {
                    SourceError::InvalidInput(format!(
                        "album '{browse_id}' has no Apple Music catalog entry"
                    ))
                })?
        } else {
            return Err(SourceError::InvalidInput(format!(
                "not an Apple Music album id: {browse_id}"
            )));
        };
        let album = self
            .client
            .get_album(&catalog_id)
            .await
            .map_err(SourceError::Backend)?;
        Ok(album_to_remote_album(&album))
    }

    async fn fetch_album_by_ref(&self, id: &str) -> Result<Option<RemoteAlbum>, SourceError> {
        let raw = raw_album_id(id);
        if is_catalog_id(raw) {
            let album = self.fetch_album(raw).await?;
            return Ok((!album.tracks.is_empty()).then_some(album));
        }
        if is_library_album_id(raw) {
            let Some(catalog_id) = self
                .client
                .resolve_library_album_catalog_id(raw)
                .await
                .map_err(SourceError::Backend)?
            else {
                return Ok(None);
            };
            let album = self.fetch_album(&catalog_id).await?;
            return Ok((!album.tracks.is_empty()).then_some(album));
        }
        Ok(None)
    }

    async fn fetch_album_tracks(&self, browse_id: &str) -> Result<Vec<reader::Track>, SourceError> {
        self.fetch_album(browse_id).await.map(|album| album.tracks)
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
            .search(query, "songs,albums,artists", 25, 0)
            .await
            .map_err(SourceError::Backend)?;

        let mut tracks: Vec<reader::Track> = resp
            .results
            .songs
            .map(|s| s.data.iter().map(track_from_song_data).collect())
            .unwrap_or_default();

        let mut albums: Vec<reader::Album> = resp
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
                        cover_path: (!a.attributes.artwork.url.is_empty()).then(|| {
                            std::path::PathBuf::from(format!(
                                "applemusic:{}:{}",
                                a.id,
                                artwork_url(&a.attributes.artwork.url, 600)
                            ))
                        }),
                        manual_cover: false,
                        artist_id: a.relationships.artists.data.first().map(|r| r.id.clone()),
                        artist_key: a.relationships.artists.data.first().map(|r| r.id.clone()),
                    })
                    .collect()
            })
            .unwrap_or_default();

        if let Some(artists) = resp.results.artists {
            link_search_results(&mut tracks, &mut albums, &artists.data);
        }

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
            albums.push(album_from_library(la));
        }

        let library_songs = self
            .client
            .get_library_songs()
            .await
            .map_err(SourceError::Backend)?;
        for ls in &library_songs {
            tracks.push(track_from_library_song(ls));
        }

        let library_artists = match self.client.get_library_artists().await {
            Ok(list) => list,
            Err(error) => {
                tracing::warn!(%error, "apple music: library artists fetch failed; continuing without catalog artist map");
                Vec::new()
            }
        };
        let artists = resolve_library_artist_ids(&mut albums, &mut tracks, &library_artists);

        Ok(LibrarySnapshot {
            albums,
            tracks,
            artists,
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
            .map(|id| apple_music_id(&id).key().into_owned())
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
                image_tag: p
                    .attributes
                    .artwork
                    .map(|a| reader::CoverRef::encode_url(&artwork_url(&a.url, 300))),
            })
            .collect())
    }

    async fn fetch_playlist_entries(
        &self,
        playlist_id: &str,
    ) -> Result<Vec<reader::Track>, SourceError> {
        if is_catalog_playlist_id(playlist_id) {
            let mut tracks = Vec::new();
            let mut cursor = None;
            let mut seen = HashSet::new();
            loop {
                let page = self
                    .client
                    .get_catalog_playlist_page(playlist_id, cursor.as_deref())
                    .await
                    .map_err(SourceError::Backend)?;
                tracks.extend(page.tracks.iter().map(track_from_song_data));
                match page.next {
                    Some(next) if seen.insert(next.clone()) => cursor = Some(next),
                    _ => break,
                }
            }
            return Ok(tracks);
        }
        let songs = self
            .client
            .get_library_playlist_tracks(playlist_id)
            .await
            .map_err(SourceError::Backend)?;
        Ok(songs.iter().map(track_from_playlist_entry).collect())
    }

    async fn fetch_playlist_entries_page(
        &self,
        playlist_id: &str,
        cursor: Option<String>,
    ) -> Result<PlaylistPage, SourceError> {
        if is_catalog_playlist_id(playlist_id) {
            let page = self
                .client
                .get_catalog_playlist_page(playlist_id, cursor.as_deref())
                .await
                .map_err(SourceError::Backend)?;
            return Ok(catalog_playlist_to_page(page));
        }
        Ok(PlaylistPage {
            tracks: self.fetch_playlist_entries(playlist_id).await?,
            next: None,
            header: None,
        })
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
}

/// A station is a generator: asking it again plays on. The page number only
/// keeps each cursor distinct from the one before it, since the daemon ends a
/// radio whose source hands back a cursor it already used.
const STATION_PAGE_SEPARATOR: char = '#';

#[cfg(test)]
mod tests {
    use super::*;
    use crate::applemusic::AppleMusicApi;

    async fn test_source() -> (AppleMusicSource, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = db::init(&dir.path().join("kopuz.db")).await.expect("db");
        let client = AppleMusicApi::new(None, "us", "en-US");
        (
            AppleMusicSource::new(db, Source::Server("am".to_string()), client),
            dir,
        )
    }

    #[tokio::test]
    async fn capabilities_enable_remote_artist_view_and_explicit_flags() {
        let (src, _dir) = test_source().await;
        let caps = src.capabilities();
        assert_eq!(caps.artist_view, ArtistView::Remote);
        assert_eq!(caps.albums, AlbumType::Standard);
        assert!(caps.explicit_flags);
    }

    #[tokio::test]
    async fn web_urls_format_catalog_ids_and_skip_library_ids() {
        let (src, _dir) = test_source().await;
        assert_eq!(
            src.artist_web_url("657515").as_deref(),
            Some("https://music.apple.com/us/artist/657515")
        );
        assert_eq!(src.artist_web_url("r.LIB123"), None);

        assert_eq!(
            src.album_web_url("applemusic:1097861387").as_deref(),
            Some("https://music.apple.com/us/album/1097861387")
        );
        assert_eq!(
            src.album_web_url("1097861387").as_deref(),
            Some("https://music.apple.com/us/album/1097861387")
        );
        assert_eq!(src.album_web_url("applemusic:l.LIB999"), None);

        assert_eq!(
            src.playlist_web_url("pl.f4d106fed2bd41149aaacabb233eb5eb")
                .as_deref(),
            Some("https://music.apple.com/us/playlist/pl.f4d106fed2bd41149aaacabb233eb5eb")
        );
        assert_eq!(src.playlist_web_url("p.LIBPL"), None);

        let catalog_song = track_from_song_data(
            &serde_json::from_value(serde_json::json!({
                "id": "1097862062",
                "type": "songs",
                "attributes": { "name": "Creep", "artistName": "Radiohead" }
            }))
            .expect("song"),
        );
        assert_eq!(
            src.web_url(&catalog_song).as_deref(),
            Some("https://music.apple.com/us/song/1097862062")
        );
    }

    #[tokio::test]
    async fn browse_page_and_album_by_ref_validate_ids_before_network() {
        let (src, _dir) = test_source().await;
        assert!(matches!(
            src.browse_page("unknown:page", None).await,
            Err(SourceError::InvalidInput(_))
        ));
        assert!(matches!(
            src.browse_page("am:artist-view:657515:not-a-view", None)
                .await,
            Err(SourceError::InvalidInput(_))
        ));
        assert_eq!(src.fetch_album_by_ref("invalid-ref").await.unwrap(), None);
        assert_eq!(
            src.fetch_artist_image(&reader::ArtistCredit::unlinked("Radiohead"))
                .await
                .unwrap(),
            ArtistLookup::default()
        );
    }

    #[test]
    fn search_results_link_unlinked_artist_credits_and_albums_from_artist_hits() {
        let song: types::TrackData = serde_json::from_value(serde_json::json!({
            "id": "1097862062",
            "type": "songs",
            "attributes": { "name": "Creep", "artistName": "Radiohead" }
        }))
        .expect("song");
        let artists: Vec<types::ArtistSearchData> = serde_json::from_value(serde_json::json!([
            { "id": "657515", "attributes": { "name": "Radiohead" } }
        ]))
        .expect("artists");

        let mut tracks = vec![track_from_song_data(&song)];
        let mut albums = vec![reader::Album {
            id: "applemusic:1097861387".to_string(),
            title: "OK Computer".to_string(),
            artist: "Radiohead".to_string(),
            genre: String::new(),
            year: 1997,
            cover_path: None,
            manual_cover: false,
            artist_id: None,
            artist_key: None,
        }];

        link_search_results(&mut tracks, &mut albums, &artists);
        assert_eq!(tracks[0].credits[0].id.as_deref(), Some("657515"));
        assert_eq!(tracks[0].credits[0].key.as_deref(), Some("657515"));
        assert_eq!(albums[0].artist_id.as_deref(), Some("657515"));
        assert_eq!(albums[0].artist_key.as_deref(), Some("657515"));
    }

    #[test]
    fn search_results_reject_ambiguous_namesake_artists_but_keep_duplicate_same_id() {
        let ambiguous_song: types::TrackData = serde_json::from_value(serde_json::json!({
            "id": "1",
            "type": "songs",
            "attributes": { "name": "Track A", "artistName": "Foo" }
        }))
        .expect("song");
        let unique_song: types::TrackData = serde_json::from_value(serde_json::json!({
            "id": "2",
            "type": "songs",
            "attributes": { "name": "Track B", "artistName": "Bar" }
        }))
        .expect("song");
        let artists: Vec<types::ArtistSearchData> = serde_json::from_value(serde_json::json!([
            { "id": "500", "attributes": { "name": "Foo" } },
            { "id": "501", "attributes": { "name": "foo" } },
            { "id": "600", "attributes": { "name": "Bar" } },
            { "id": "600", "attributes": { "name": "bar" } }
        ]))
        .expect("artists");

        let mut tracks = vec![
            track_from_song_data(&ambiguous_song),
            track_from_song_data(&unique_song),
        ];
        let mut albums = vec![
            reader::Album {
                id: "applemusic:a1".to_string(),
                title: "Album A".to_string(),
                artist: "Foo".to_string(),
                genre: String::new(),
                year: 2020,
                cover_path: None,
                manual_cover: false,
                artist_id: None,
                artist_key: None,
            },
            reader::Album {
                id: "applemusic:a2".to_string(),
                title: "Album B".to_string(),
                artist: "Bar".to_string(),
                genre: String::new(),
                year: 2020,
                cover_path: None,
                manual_cover: false,
                artist_id: None,
                artist_key: None,
            },
        ];

        link_search_results(&mut tracks, &mut albums, &artists);
        assert_eq!(tracks[0].credits[0].id, None);
        assert_eq!(albums[0].artist_id, None);
        assert_eq!(tracks[1].credits[0].id.as_deref(), Some("600"));
        assert_eq!(albums[1].artist_id.as_deref(), Some("600"));
    }

    #[test]
    fn artist_fetch_errors_map_404_auth_and_5xx_distinctly() {
        use crate::applemusic::api::ArtistFetchError;

        assert_eq!(
            map_artist_fetch_error(ArtistFetchError::NotFound(
                "get_artist 657515: HTTP 404".to_string()
            )),
            SourceError::NotFound("get_artist 657515: HTTP 404".to_string())
        );
        assert_eq!(
            map_artist_fetch_error(ArtistFetchError::Auth(
                "get_artist 657515: HTTP 401".to_string()
            )),
            SourceError::Auth
        );
        assert_eq!(
            map_artist_fetch_error(ArtistFetchError::Backend(
                "get_artist 657515: HTTP 500".to_string()
            )),
            SourceError::Backend("get_artist 657515: HTTP 500".to_string())
        );
    }
}
