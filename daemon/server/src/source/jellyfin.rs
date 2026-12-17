//! Native Jellyfin [`MediaSource`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use config::{MusicService, Source, StreamQuality};
use db::Db;
use reader::{Album, ArtistCredit, CoverRef, PlaylistEntry, Track, TrackId};

use crate::cover::jellyfin_item_url;
use crate::jellyfin::{AlbumItem, Item, JellyfinClient};
use crate::server_ops::ServerConn;
use crate::ytmusic::discover::{
    BrowsePage, DiscoverHome, DiscoverItem, DiscoverShelf, ItemActions, PageHeader, Privacy,
    ShelfLayout, YtArtist,
};

use super::{
    AlbumType, ArtistView, AuthOutcome, Capabilities, Check, CheckStep, FavoritesSync,
    LibraryActions, LibrarySnapshot, MediaSource, PlaylistDetails, PlaylistMeta, PlaylistOps,
    RadioPage, RadioSeeds, RemoteAlbum, RemotePlayRecord, SourceError, StreamInfo,
    image_content_type, mirror_added, mirror_created,
};

/// Items per page while syncing.
const PAGE: usize = 500;

/// How many songs an Instant Mix asks Jellyfin for.
const INSTANT_MIX_LIMIT: usize = 50;

/// How many items a Discover shelf asks Jellyfin for.
const DISCOVER_SHELF_LIMIT: usize = 20;

const GENRE_PAGE_PREFIX: &str = "jf:genre:";

const CAPABILITIES: Capabilities = Capabilities {
    edit_tags: false,
    delete_from_disk: false,
    scan_folders: false,
    folders: false,
    browse_folders: false,
    external_devices: true,
    browser_playback: false,
    accounts: false,
    sync: true,
    downloads: true,
    uploads: false,
    storage_quota: false,
    discover: true,
    dont_recommend: false,
    music_videos: false,
    radio: RadioSeeds::ALL,
    play_queue: false,
    playlists: PlaylistOps::Reorder,
    artist_view: ArtistView::Library,
    albums: AlbumType::Standard,
    favorites_sync: FavoritesSync::Instant,
    account_avatar: true,
    stream_quality: true,
    explicit_flags: false,
    watch_history: false,
    complete_play_history: false,
    ratings: false,
    artist_info: false,
    radio_stations: false,
    sonic_path: false,
    library_actions: LibraryActions {
        playlist_details: true,
        ..LibraryActions::NONE
    },
};

pub(super) struct JellyfinSource {
    db: Db,
    source: Source,
    client: JellyfinClient,
}

impl JellyfinSource {
    pub(super) fn new(db: Db, source: Source, conn: &ServerConn) -> Self {
        Self {
            db,
            source,
            client: JellyfinClient::new(
                &conn.url,
                Some(&conn.token),
                &conn.device_id,
                Some(&conn.user_id),
            ),
        }
    }

    fn item_image(&self, item_id: &str, tag: Option<&str>, max_width: u32) -> Option<String> {
        let tag = tag?;
        Some(jellyfin_item_url(
            self.client.base_url(),
            item_id,
            Some(tag),
            self.client.token(),
            max_width,
            90,
        ))
    }

    fn album_tile(&self, album: AlbumItem) -> DiscoverItem {
        let subtitle = match (album.display_artist(), album.production_year) {
            (artist, Some(year)) if !artist.is_empty() => format!("{artist} • {year}"),
            (artist, _) => artist,
        };
        let thumbnail = self.item_image(&album.id, album.primary_image().as_deref(), 512);
        DiscoverItem::Album {
            browse_id: format!("jellyfin:{}", album.id),
            title: album.name,
            subtitle,
            thumbnail,
            actions: ItemActions::default(),
            explicit: false,
        }
    }

    fn artist_tile(&self, artist: Item) -> DiscoverItem {
        let thumbnail = self.item_image(&artist.id, artist.primary_image().as_deref(), 512);
        DiscoverItem::Artist {
            channel_id: artist.id,
            name: artist.name,
            subtitle: None,
            thumbnail,
            actions: ItemActions::default(),
        }
    }
}

fn raw_item_id(stored: &str) -> &str {
    stored
        .strip_prefix("jellyfin:")
        .and_then(|rest| rest.split(':').next())
        .filter(|id| !id.is_empty())
        .unwrap_or(stored)
}

/// A track as a library listing reads it. The cover is the bare image tag,
/// which the cover resolver expands against the item itself.
fn library_track(item: Item) -> Track {
    crate::jellyfin::item_to_track(item)
}

/// A playlist entry keeps only the artists it lists itself.
fn playlist_track(item: Item) -> Track {
    let artists = item.artists.clone().unwrap_or_default();
    Track {
        artists,
        ..library_track(item)
    }
}

#[async_trait]
impl MediaSource for JellyfinSource {
    fn source(&self) -> &Source {
        &self.source
    }

    fn db(&self) -> &Db {
        &self.db
    }

    fn capabilities(&self) -> Capabilities {
        CAPABILITIES
    }

    async fn validate(&self) -> AuthOutcome {
        match self.client.ping().await {
            Ok(()) => AuthOutcome::Valid,
            Err(SourceError::Auth) => AuthOutcome::Expired,
            Err(_) => AuthOutcome::Unreachable,
        }
    }

    async fn diagnose(&self) -> Vec<Check> {
        let reach = self.client.public_info().await.map(|info| {
            match (info.server_name.is_empty(), info.version.is_empty()) {
                (false, false) => format!("{} ({})", info.server_name, info.version),
                (false, true) => info.server_name,
                (true, false) => format!("Jellyfin {}", info.version),
                (true, true) => "reachable".to_string(),
            }
        });
        let reached = reach.is_ok();
        let mut checks = vec![Check::of(
            CheckStep::Reach,
            reach.map_err(|error| error.to_string()),
            |detail| detail,
        )];
        if !reached {
            checks.push(Check::skipped(
                CheckStep::Session,
                "server could not be reached",
            ));
            return checks;
        }
        let session = self.client.current_user().await.map(|user| {
            if user.name.is_empty() {
                "signed in".to_string()
            } else {
                format!("signed in as {}", user.name)
            }
        });
        checks.push(Check::of(
            CheckStep::Session,
            session.map_err(|error| error.to_string()),
            |detail| detail,
        ));
        checks
    }

    async fn keepalive(&self) -> Result<(), SourceError> {
        self.client.ping().await
    }

    async fn account_avatar(&self) -> Result<Option<String>, SourceError> {
        let user = self.client.current_user().await?;
        Ok(user
            .primary_image_tag
            .as_deref()
            .filter(|tag| !tag.is_empty())
            .map(|tag| self.client.user_avatar_url(&user.id, tag)))
    }

    async fn fetch_library(&self) -> Result<LibrarySnapshot, SourceError> {
        self.fetch_library_with_progress(Arc::new(|_| {})).await
    }

    async fn fetch_library_with_progress(
        &self,
        on_progress: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<LibrarySnapshot, SourceError> {
        let mut albums = Vec::new();
        let mut tracks = Vec::new();
        let mut play_history = Vec::new();

        for library in self.client.get_music_libraries().await? {
            let mut start = 0;
            loop {
                if !library.name.is_empty() {
                    on_progress(format!("{} (albums: {})", library.name, albums.len()));
                }
                let page = self
                    .client
                    .get_albums_paginated(&library.id, start, PAGE)
                    .await?;
                if page.is_empty() {
                    break;
                }
                let count = page.len();
                for album in page {
                    let image_tag = album.primary_image();
                    let artist_id = album
                        .album_artists
                        .as_ref()
                        .and_then(|artists| artists.first())
                        .map(|artist| artist.id.clone());
                    let cover = CoverRef::stored_item_ref(
                        MusicService::Jellyfin,
                        &album.id,
                        image_tag.as_deref(),
                    );
                    albums.push(Album {
                        id: format!("jellyfin:{}", album.id),
                        title: album.name,
                        artist: album
                            .album_artist
                            .or_else(|| album.artists.as_ref().map(|x| x.join(", ")))
                            .unwrap_or_default(),
                        genre: album
                            .genres
                            .as_ref()
                            .map(|g| g.join(", "))
                            .unwrap_or_default(),
                        year: album
                            .production_year
                            .map(|y| u16::try_from(y).unwrap_or(u16::MAX))
                            .unwrap_or(0),
                        cover_path: Some(PathBuf::from(cover)),
                        manual_cover: false,
                        artist_key: artist_id.clone(),
                        artist_id,
                    });
                }
                start += count;
                if count < PAGE {
                    break;
                }
            }

            let mut start = 0;
            loop {
                if !library.name.is_empty() {
                    on_progress(format!("{} (tracks: {})", library.name, tracks.len()));
                }
                let items = self
                    .client
                    .get_music_library_items_paginated(&library.id, start, PAGE)
                    .await?;
                if items.is_empty() {
                    break;
                }
                let count = items.len();
                for item in items {
                    if let Some(user_data) = item.user_data.as_ref()
                        && let Some(play_count) = user_data.play_count
                        && play_count > 0
                    {
                        play_history.push(RemotePlayRecord {
                            track_key: item.id.clone(),
                            count: play_count,
                            last_played_at: user_data
                                .last_played_date
                                .as_deref()
                                .and_then(crate::subsonic::stats::unix_secs),
                        });
                    }
                    tracks.push(library_track(item));
                }
                start += count;
                if count < PAGE {
                    break;
                }
            }
        }

        let artists = match self.fetch_artists().await {
            Ok(artists) => artists,
            Err(error) => {
                tracing::warn!(%error, "could not fetch artists during Jellyfin library sync");
                Vec::new()
            }
        };
        Ok(LibrarySnapshot {
            albums,
            tracks,
            artists,
            track_stats: Vec::new(),
            play_history,
        })
    }

    async fn fetch_artists(&self) -> Result<Vec<(ArtistCredit, Option<String>)>, SourceError> {
        Ok(self
            .client
            .get_artists()
            .await?
            .into_iter()
            .map(|artist| {
                let photo = artist.primary_image().map(|tag| {
                    jellyfin_item_url(
                        self.client.base_url(),
                        &artist.id,
                        Some(&tag),
                        self.client.token(),
                        512,
                        90,
                    )
                });
                (ArtistCredit::linked(&artist.name, &artist.id), photo)
            })
            .collect())
    }

    async fn fetch_track(&self, item_id: &str) -> Result<Option<Track>, SourceError> {
        let item = self.client.get_item(raw_item_id(item_id)).await?;
        Ok(Some(library_track(item)))
    }

    async fn fetch_album_tracks(&self, browse_id: &str) -> Result<Vec<Track>, SourceError> {
        Ok(self
            .client
            .get_album_tracks(raw_item_id(browse_id))
            .await?
            .into_iter()
            .map(library_track)
            .collect())
    }

    async fn fetch_album(&self, browse_id: &str) -> Result<RemoteAlbum, SourceError> {
        let raw_id = raw_item_id(browse_id);
        let (album_item, tracks) = tokio::try_join!(
            self.client.get_item(raw_id),
            self.client.get_album_tracks(raw_id)
        )?;
        let artist = album_item
            .album_artist
            .clone()
            .or_else(|| album_item.artists.as_ref().map(|x| x.join(", ")));
        let artist_id = album_item
            .album_artists
            .as_ref()
            .and_then(|list| list.first())
            .map(|artist| artist.id.clone());
        let thumbnail = self.item_image(&album_item.id, album_item.primary_image().as_deref(), 800);
        Ok(RemoteAlbum {
            browse_id: format!("jellyfin:{}", album_item.id),
            title: album_item.name,
            artist,
            artist_id,
            year: album_item.production_year.map(|year| year.to_string()),
            kind: None,
            description: album_item.overview,
            thumbnail,
            audio_playlist_id: None,
            tracks: tracks.into_iter().map(library_track).collect(),
            actions: ItemActions::default(),
        })
    }

    async fn fetch_album_by_ref(&self, id: &str) -> Result<Option<RemoteAlbum>, SourceError> {
        let album = self.fetch_album(id).await?;
        Ok((!album.tracks.is_empty()).then_some(album))
    }

    async fn fetch_artist(&self, channel_id: &str) -> Result<YtArtist, SourceError> {
        let raw_id = raw_item_id(channel_id);
        let (artist, albums, top_tracks, similar) = tokio::join!(
            self.client.get_item(raw_id),
            self.client.get_artist_albums(raw_id),
            self.client.get_artist_top_tracks(raw_id, 10),
            self.client.get_similar_artists(raw_id, 12),
        );
        let artist = artist?;
        let mut sections = Vec::new();
        if let Ok(tracks) = top_tracks
            && !tracks.is_empty()
        {
            sections.push(DiscoverShelf {
                title: "Top tracks".to_string(),
                strapline: None,
                more: None,
                items: tracks
                    .into_iter()
                    .map(|item| {
                        DiscoverItem::Song(Box::new(library_track(item)), ItemActions::default())
                    })
                    .collect(),
                layout: ShelfLayout::List,
                continuation: None,
                search_filter: None,
            });
        }
        if let Ok(albums) = albums
            && !albums.is_empty()
        {
            sections.push(DiscoverShelf {
                title: "Albums".to_string(),
                strapline: None,
                more: None,
                items: albums.into_iter().map(|a| self.album_tile(a)).collect(),
                layout: ShelfLayout::Carousel,
                continuation: None,
                search_filter: None,
            });
        }
        if let Ok(similar) = similar
            && !similar.is_empty()
        {
            sections.push(DiscoverShelf {
                title: "Similar artists".to_string(),
                strapline: None,
                more: None,
                items: similar.into_iter().map(|a| self.artist_tile(a)).collect(),
                layout: ShelfLayout::Carousel,
                continuation: None,
                search_filter: None,
            });
        }

        let banner_thumbnail = self.item_image(&artist.id, artist.primary_image().as_deref(), 1024);
        Ok(YtArtist {
            channel_id: artist.id,
            name: artist.name,
            subscribers: None,
            monthly_listeners: None,
            description: artist.overview,
            banner_thumbnail,
            shuffle_ref: None,
            mix_ref: None,
            sections,
            actions: ItemActions::default(),
        })
    }

    async fn discover_home(&self) -> Result<DiscoverHome, SourceError> {
        let (latest, frequent, recent, random, genres) = tokio::join!(
            self.client.get_latest_albums(DISCOVER_SHELF_LIMIT),
            self.client
                .get_tracks_sorted("PlayCount", "Descending", DISCOVER_SHELF_LIMIT),
            self.client
                .get_albums_sorted("DatePlayed", "Descending", DISCOVER_SHELF_LIMIT),
            self.client
                .get_albums_sorted("Random", "Ascending", DISCOVER_SHELF_LIMIT),
            self.client.get_music_genres(24),
        );

        let mut shelves = Vec::new();
        if let Ok(albums) = latest
            && !albums.is_empty()
        {
            shelves.push(DiscoverShelf {
                title: "Recently added".to_string(),
                strapline: None,
                more: None,
                items: albums.into_iter().map(|a| self.album_tile(a)).collect(),
                layout: ShelfLayout::Carousel,
                continuation: None,
                search_filter: None,
            });
        }
        if let Ok(tracks) = frequent
            && !tracks.is_empty()
        {
            shelves.push(DiscoverShelf {
                title: "Most played".to_string(),
                strapline: None,
                more: None,
                items: tracks
                    .into_iter()
                    .map(|item| {
                        DiscoverItem::Song(Box::new(library_track(item)), ItemActions::default())
                    })
                    .collect(),
                layout: ShelfLayout::TrackGrid,
                continuation: None,
                search_filter: None,
            });
        }
        if let Ok(albums) = recent
            && !albums.is_empty()
        {
            shelves.push(DiscoverShelf {
                title: "Recently played".to_string(),
                strapline: None,
                more: None,
                items: albums.into_iter().map(|a| self.album_tile(a)).collect(),
                layout: ShelfLayout::Carousel,
                continuation: None,
                search_filter: None,
            });
        }
        if let Ok(albums) = random
            && !albums.is_empty()
        {
            shelves.push(DiscoverShelf {
                title: "Rediscover".to_string(),
                strapline: None,
                more: None,
                items: albums.into_iter().map(|a| self.album_tile(a)).collect(),
                layout: ShelfLayout::Carousel,
                continuation: None,
                search_filter: None,
            });
        }
        if let Ok(genres) = genres
            && !genres.is_empty()
        {
            shelves.push(DiscoverShelf {
                title: "Genres".to_string(),
                strapline: None,
                more: None,
                items: genres
                    .into_iter()
                    .map(|genre| {
                        let thumbnail =
                            self.item_image(&genre.id, genre.primary_image().as_deref(), 512);
                        DiscoverItem::Mood {
                            browse_id: format!("{GENRE_PAGE_PREFIX}{}", genre.id),
                            title: genre.name,
                            thumbnail,
                            accent: None,
                        }
                    })
                    .collect(),
                layout: ShelfLayout::Carousel,
                continuation: None,
                search_filter: None,
            });
        }

        Ok(DiscoverHome {
            shelves,
            continuation: None,
        })
    }

    async fn browse_page(
        &self,
        id: &str,
        _continuation: Option<&str>,
    ) -> Result<BrowsePage, SourceError> {
        let Some(genre_id) = id.strip_prefix(GENRE_PAGE_PREFIX) else {
            return Err(SourceError::InvalidInput(format!(
                "unknown Jellyfin catalog page: {id}"
            )));
        };
        let (genre, albums, tracks) = tokio::join!(
            self.client.get_item(genre_id),
            self.client.get_genre_albums(genre_id, 40),
            self.client.get_genre_tracks(genre_id, 40),
        );
        let title = genre
            .map(|item| item.name)
            .unwrap_or_else(|_| "Genre".to_string());
        let mut shelves = Vec::new();
        if let Ok(albums) = albums
            && !albums.is_empty()
        {
            shelves.push(DiscoverShelf {
                title: "Albums".to_string(),
                strapline: None,
                more: None,
                items: albums.into_iter().map(|a| self.album_tile(a)).collect(),
                layout: ShelfLayout::Grid,
                continuation: None,
                search_filter: None,
            });
        }
        if let Ok(tracks) = tracks
            && !tracks.is_empty()
        {
            shelves.push(DiscoverShelf {
                title: "Tracks".to_string(),
                strapline: None,
                more: None,
                items: tracks
                    .into_iter()
                    .map(|item| {
                        DiscoverItem::Song(Box::new(library_track(item)), ItemActions::default())
                    })
                    .collect(),
                layout: ShelfLayout::List,
                continuation: None,
                search_filter: None,
            });
        }
        Ok(BrowsePage {
            header: PageHeader::Title,
            title,
            shelves,
            ..BrowsePage::default()
        })
    }

    async fn related(&self, item_id: &str) -> Result<BrowsePage, SourceError> {
        let items = self
            .client
            .get_similar_items(raw_item_id(item_id), DISCOVER_SHELF_LIMIT)
            .await?;
        let mut shelves = Vec::new();
        if !items.is_empty() {
            shelves.push(DiscoverShelf {
                title: "Similar tracks".to_string(),
                strapline: None,
                more: None,
                items: items
                    .into_iter()
                    .map(|item| {
                        DiscoverItem::Song(Box::new(library_track(item)), ItemActions::default())
                    })
                    .collect(),
                layout: ShelfLayout::List,
                continuation: None,
                search_filter: None,
            });
        }
        Ok(BrowsePage {
            shelves,
            ..BrowsePage::default()
        })
    }

    async fn start_radio(&self, seed_ref: &str) -> Result<RadioPage, SourceError> {
        let raw_id = raw_item_id(seed_ref);
        let items = self
            .client
            .get_instant_mix(raw_id, INSTANT_MIX_LIMIT)
            .await?;
        if items.is_empty() {
            return Ok(RadioPage::last(Vec::new()));
        }
        let mut tracks: Vec<Track> = items.into_iter().map(library_track).collect();
        // Keep the seed first when Jellyfin did not already lead with it.
        if tracks
            .first()
            .is_none_or(|first| first.id.key().as_ref() != raw_id)
            && let Ok(seed) = self.client.get_item(raw_id).await
        {
            tracks.retain(|track| track.id.key().as_ref() != raw_id);
            tracks.insert(0, library_track(seed));
        }
        Ok(RadioPage::last(tracks))
    }

    async fn start_playlist_radio(&self, playlist_ref: &str) -> Result<RadioPage, SourceError> {
        let items = self
            .client
            .get_instant_mix(raw_item_id(playlist_ref), INSTANT_MIX_LIMIT)
            .await?;
        Ok(RadioPage::last(
            items.into_iter().map(library_track).collect(),
        ))
    }

    async fn fetch_playlists(&self) -> Result<Vec<PlaylistMeta>, SourceError> {
        Ok(self
            .client
            .get_playlists()
            .await?
            .into_iter()
            .map(|playlist| PlaylistMeta {
                image_tag: playlist.primary_image(),
                id: playlist.id,
                name: playlist.name,
            })
            .collect())
    }

    async fn fetch_playlist_entries(&self, playlist_id: &str) -> Result<Vec<Track>, SourceError> {
        Ok(self
            .client
            .get_playlist_items(playlist_id)
            .await?
            .into_iter()
            .map(playlist_track)
            .collect())
    }

    async fn add_to_playlist(
        &self,
        playlist_id: &str,
        item_refs: &[String],
    ) -> Result<Vec<String>, SourceError> {
        let added = self.client.add_to_playlist(playlist_id, item_refs).await?;
        mirror_added(&self.db, &self.source, playlist_id, &added).await?;
        Ok(added)
    }

    async fn create_playlist(
        &self,
        name: &str,
        item_refs: &[String],
    ) -> Result<String, SourceError> {
        let id = self.client.create_playlist(name, item_refs).await?;
        mirror_created(&self.db, &self.source, &id, name, item_refs).await?;
        Ok(id)
    }

    async fn edit_playlist(
        &self,
        playlist_id: &str,
        details: &PlaylistDetails,
    ) -> Result<(), SourceError> {
        let is_public = details
            .privacy
            .map(|privacy| matches!(privacy, Privacy::Public));
        self.client
            .update_playlist(
                playlist_id,
                details.name.as_deref(),
                details.description.as_deref(),
                is_public,
            )
            .await
    }

    async fn delete_remote_playlist(&self, playlist_id: &str) -> Result<(), SourceError> {
        self.client.delete_item(playlist_id).await
    }

    async fn remove_from_playlist(
        &self,
        playlist_id: &str,
        track: &Track,
        position: usize,
    ) -> Result<(), SourceError> {
        let entry_id = track
            .playlist_item_id
            .as_deref()
            .ok_or_else(|| SourceError::InvalidInput("track has no playlist-entry id".into()))?;
        self.client
            .remove_from_playlist(playlist_id, entry_id)
            .await?;
        self.remove_playlist_entry(playlist_id, position).await
    }

    async fn reorder_playlist(
        &self,
        playlist_id: &str,
        ordered: &[PlaylistEntry],
        moved: &Track,
        new_index: usize,
    ) -> Result<(), SourceError> {
        let new_index_u32 = u32::try_from(new_index)
            .map_err(|_| SourceError::InvalidInput("playlist position out of range".into()))?;
        let entry_id = moved
            .playlist_item_id
            .as_deref()
            .ok_or_else(|| SourceError::InvalidInput("track has no playlist-entry id".into()))?;
        self.client
            .move_playlist_item(playlist_id, entry_id, new_index_u32)
            .await?;
        self.db
            .set_playlist_tracks(&self.source, playlist_id, ordered)
            .await
            .map_err(SourceError::from)
    }

    async fn set_playlist_cover(
        &self,
        playlist_id: &str,
        name: &str,
        image_path: &Path,
        image_tag: Option<&str>,
    ) -> Result<(), SourceError> {
        match tokio::fs::read(image_path).await {
            Ok(bytes) => {
                let content_type = image_content_type(image_path);
                if let Err(error) = self
                    .client
                    .set_playlist_image(playlist_id, &bytes, content_type)
                    .await
                {
                    tracing::debug!(%error, %playlist_id, "playlist image upload failed");
                }
            }
            Err(error) => {
                tracing::debug!(%error, %playlist_id, "could not read playlist cover");
            }
        }
        let cover = image_path.to_string_lossy();
        self.db
            .upsert_playlist_meta(&self.source, playlist_id, name, Some(&cover), image_tag)
            .await
            .map_err(SourceError::from)
    }

    async fn fetch_favorites(&self) -> Result<Vec<String>, SourceError> {
        Ok(self
            .client
            .get_favorite_items()
            .await?
            .into_iter()
            .map(|item| item.id)
            .collect())
    }

    async fn push_favorite(&self, item_id: &str, on: bool) -> Result<(), SourceError> {
        self.client.set_favorite(item_id, on).await
    }

    async fn resolve_stream(
        &self,
        item_id: &str,
        quality: StreamQuality,
    ) -> Result<StreamInfo, SourceError> {
        Ok(StreamInfo {
            url: self.client.stream_url_for_quality(item_id, quality),
            guard: None,
            format: None,
            user_agent: None,
            duration_secs: None,
            bitrate: None,
            content_length: None,
            loudness_db: None,
        })
    }

    fn web_url(&self, track: &Track) -> Option<String> {
        match &track.id {
            TrackId::Server {
                service: MusicService::Jellyfin,
                item_id,
            } => Some(self.client.web_item_url(item_id)),
            _ => None,
        }
    }

    fn album_web_url(&self, browse_id: &str) -> Option<String> {
        Some(self.client.web_item_url(raw_item_id(browse_id)))
    }

    fn artist_web_url(&self, artist_id: &str) -> Option<String> {
        Some(self.client.web_item_url(raw_item_id(artist_id)))
    }

    fn playlist_web_url(&self, playlist_id: &str) -> Option<String> {
        Some(self.client.web_item_url(raw_item_id(playlist_id)))
    }

    async fn report_playback_start(&self, item_id: &str) -> Result<(), SourceError> {
        self.client.report_playback_start(item_id).await
    }

    async fn report_playback_stopped(
        &self,
        item_id: &str,
        position_ticks: u64,
    ) -> Result<(), SourceError> {
        self.client
            .report_playback_stopped(item_id, position_ticks)
            .await
    }

    async fn report_playback_progress(
        &self,
        item_id: &str,
        position_ticks: u64,
        is_paused: bool,
    ) -> Result<(), SourceError> {
        self.client
            .report_playback_progress(item_id, position_ticks, is_paused)
            .await
    }

    async fn push_play(&self, item_id: &str, played_at: Option<i64>) -> Result<bool, SourceError> {
        self.client
            .mark_played(raw_item_id(item_id), played_at)
            .await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
