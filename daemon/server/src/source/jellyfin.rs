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
    RadioPage, RadioSeeds, RemoteAlbum, RemotePlayRecord, SourceError, StreamInfo, mirror_added,
    mirror_created,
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

fn image_content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => "image/jpeg",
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

        let artists = self.fetch_artists().await?;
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

        let mut any_ok = false;
        let mut first_err: Option<SourceError> = None;
        let mut record_err = |err: SourceError| -> Result<(), SourceError> {
            if matches!(err, SourceError::Auth) {
                return Err(SourceError::Auth);
            }
            tracing::debug!(%err, "Jellyfin discover shelf failed");
            if first_err.is_none() {
                first_err = Some(err);
            }
            Ok(())
        };

        let mut shelves = Vec::new();
        match latest {
            Ok(albums) => {
                any_ok = true;
                if !albums.is_empty() {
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
            }
            Err(err) => record_err(err)?,
        }
        match frequent {
            Ok(tracks) => {
                any_ok = true;
                if !tracks.is_empty() {
                    shelves.push(DiscoverShelf {
                        title: "Most played".to_string(),
                        strapline: None,
                        more: None,
                        items: tracks
                            .into_iter()
                            .map(|item| {
                                DiscoverItem::Song(
                                    Box::new(library_track(item)),
                                    ItemActions::default(),
                                )
                            })
                            .collect(),
                        layout: ShelfLayout::TrackGrid,
                        continuation: None,
                        search_filter: None,
                    });
                }
            }
            Err(err) => record_err(err)?,
        }
        match recent {
            Ok(albums) => {
                any_ok = true;
                if !albums.is_empty() {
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
            }
            Err(err) => record_err(err)?,
        }
        match random {
            Ok(albums) => {
                any_ok = true;
                if !albums.is_empty() {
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
            }
            Err(err) => record_err(err)?,
        }
        match genres {
            Ok(genres) => {
                any_ok = true;
                if !genres.is_empty() {
                    shelves.push(DiscoverShelf {
                        title: "Genres".to_string(),
                        strapline: None,
                        more: None,
                        items: genres
                            .into_iter()
                            .map(|genre| {
                                let thumbnail = self.item_image(
                                    &genre.id,
                                    genre.primary_image().as_deref(),
                                    512,
                                );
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
            }
            Err(err) => record_err(err)?,
        }

        if !any_ok && let Some(err) = first_err {
            return Err(err);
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

        let mut any_ok = false;
        let mut first_err: Option<SourceError> = None;
        let mut record_err = |err: SourceError| -> Result<(), SourceError> {
            if matches!(err, SourceError::Auth) {
                return Err(SourceError::Auth);
            }
            tracing::debug!(%err, "Jellyfin browse shelf failed");
            if first_err.is_none() {
                first_err = Some(err);
            }
            Ok(())
        };

        let title = match genre {
            Ok(item) => {
                any_ok = true;
                item.name
            }
            Err(err) => {
                record_err(err)?;
                "Genre".to_string()
            }
        };
        let mut shelves = Vec::new();
        match albums {
            Ok(albums) => {
                any_ok = true;
                if !albums.is_empty() {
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
            }
            Err(err) => record_err(err)?,
        }
        match tracks {
            Ok(tracks) => {
                any_ok = true;
                if !tracks.is_empty() {
                    shelves.push(DiscoverShelf {
                        title: "Tracks".to_string(),
                        strapline: None,
                        more: None,
                        items: tracks
                            .into_iter()
                            .map(|item| {
                                DiscoverItem::Song(
                                    Box::new(library_track(item)),
                                    ItemActions::default(),
                                )
                            })
                            .collect(),
                        layout: ShelfLayout::List,
                        continuation: None,
                        search_filter: None,
                    });
                }
            }
            Err(err) => record_err(err)?,
        }

        if !any_ok && let Some(err) = first_err {
            return Err(err);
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
        if let Ok(bytes) = tokio::fs::read(image_path).await {
            let content_type = image_content_type(image_path);
            if let Err(error) = self
                .client
                .set_playlist_image(playlist_id, &bytes, content_type)
                .await
            {
                tracing::warn!(%error, %playlist_id, "playlist image upload failed");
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
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    fn item(json: serde_json::Value) -> Item {
        serde_json::from_value(json).expect("valid Jellyfin item")
    }

    async fn fake_jellyfin(
        routes: HashMap<&'static str, (u16, String)>,
    ) -> (String, Arc<Mutex<Vec<(String, String)>>>) {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let requests = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = vec![0u8; 16 * 1024];
                let read = stream.read(&mut buffer).await.unwrap_or(0);
                let raw = String::from_utf8_lossy(&buffer[..read]).into_owned();
                let mut words = raw.split_whitespace();
                let method = words.next().unwrap_or_default().to_string();
                let target = words.next().unwrap_or_default().to_string();
                requests.lock().unwrap().push((method, target.clone()));
                let path = target.split('?').next().unwrap_or_default();
                let (status, body) = routes.get(path).cloned().unwrap_or((404, String::new()));
                let reply = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        });
        (format!("http://{address}"), seen)
    }

    async fn source_for(url: &str) -> JellyfinSource {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = db::init(&dir.path().join("test.db")).await.expect("db");
        std::mem::forget(dir);
        JellyfinSource::new(
            db,
            Source::Server("jf-1".into()),
            &ServerConn {
                service: MusicService::Jellyfin,
                url: url.to_string(),
                token: "tok".into(),
                user_id: "u1".into(),
                device_id: "dev1".into(),
                apple_music_storefront: String::new(),
                apple_music_language: String::new(),
                account: None,
                folders: Vec::new(),
                plugin_service: None,
            },
        )
    }

    #[test]
    fn a_library_track_prefers_track_artists_and_filed_album() {
        let track = library_track(item(serde_json::json!({
            "Name": "One",
            "Id": "t1",
            "Type": "Audio",
            "AlbumId": "a1",
            "AlbumArtist": "Various Artists",
            "Artists": ["Ada", "Boris"],
            "ArtistItems": [{ "Name": "Ada", "Id": "ar1" }, { "Name": "", "Id": "ar2" }],
            "RunTimeTicks": 1_230_000_000u64,
            "Bitrate": 320_000,
            "ImageTags": { "Primary": "tag1" },
            "UserData": { "PlayCount": 14 }
        })));
        assert_eq!(track.album_id, "jellyfin:a1");
        assert_eq!(track.artist, "Ada, Boris");
        assert_eq!(track.artists, ["Ada", "Boris"]);
        assert_eq!(track.duration, 123);
        assert_eq!(track.bitrate, 320);
        assert_eq!(track.cover.as_deref(), Some("tag1"));
        assert_eq!(track.plays.as_deref(), Some("14"));
        assert_eq!(track.credits, [ArtistCredit::linked("Ada", "ar1")]);
    }

    #[test]
    fn a_library_track_reads_its_quality_off_the_audio_stream() {
        let hi_res = item(serde_json::json!({
            "Name": "One",
            "Id": "t1",
            "Type": "Audio",
            "MediaSources": [{
                "Bitrate": 2_304_000,
                "MediaStreams": [
                    { "Type": "EmbeddedImage", "BitDepth": 8 },
                    { "Type": "Audio", "SampleRate": 96_000, "BitDepth": 24 }
                ]
            }]
        }));
        assert_eq!(hi_res.audio_bit_depth(), Some(24));
        let track = library_track(hi_res);
        assert_eq!(track.khz, 96_000);
        assert_eq!(track.bitrate, 2_304);
        assert_eq!(track.bit_depth, 24);

        let lossy = item(serde_json::json!({
            "Name": "Two",
            "Id": "t2",
            "Type": "Audio",
            "MediaSources": [{ "MediaStreams": [{ "Type": "Audio", "SampleRate": 44_100 }] }]
        }));
        assert_eq!(lossy.audio_bit_depth(), None);
        assert_eq!(lossy.audio_sample_rate(), Some(44_100));
    }

    #[test]
    fn a_track_without_listed_artists_falls_back_to_the_album_artist_only_in_the_library() {
        let json =
            serde_json::json!({ "Name": "One", "Id": "t1", "Type": "Audio", "AlbumArtist": "Ada" });
        assert_eq!(library_track(item(json.clone())).artists, ["Ada"]);
        assert!(playlist_track(item(json)).artists.is_empty());
    }

    #[test]
    fn an_artist_photo_url_is_signed_with_the_token() {
        assert_eq!(
            jellyfin_item_url("https://jf.test", "ar1", Some("t"), Some("tok"), 512, 90),
            "https://jf.test/Items/ar1/Images/Primary?maxWidth=512&quality=90&tag=t&api_key=tok"
        );
    }

    #[tokio::test]
    async fn instant_mix_and_playlist_mutations_hit_jellyfin_endpoints() {
        let (url, seen) = fake_jellyfin(HashMap::from([
            (
                "/Items/t1/InstantMix",
                (
                    200,
                    serde_json::json!({
                        "Items": [
                            { "Id": "t2", "Name": "Next", "AlbumArtist": "Ada" },
                            { "Id": "t3", "Name": "Later", "AlbumArtist": "Boris" }
                        ]
                    })
                    .to_string(),
                ),
            ),
            (
                "/Users/u1/Items/t1",
                (
                    200,
                    serde_json::json!({ "Id": "t1", "Name": "Seed", "AlbumArtist": "Ada" })
                        .to_string(),
                ),
            ),
            ("/Items/pl-1", (204, String::new())),
            ("/Playlists/pl-1", (204, String::new())),
            ("/Playlists/pl-1/Items", (204, String::new())),
        ]))
        .await;
        let source = source_for(&url).await;

        let mix = source.start_radio("t1").await.expect("instant mix");
        let keys: Vec<_> = mix
            .tracks
            .iter()
            .map(|track| track.id.key().into_owned())
            .collect();
        assert_eq!(keys, ["t1", "t2", "t3"]);

        source
            .edit_playlist(
                "pl-1",
                &PlaylistDetails {
                    name: Some("Renamed".into()),
                    description: Some("Notes".into()),
                    privacy: Some(Privacy::Public),
                },
            )
            .await
            .expect("edit playlist");

        let added = source
            .add_to_playlist("pl-1", &["t1".into(), "t2".into()])
            .await
            .expect("batch add");
        assert_eq!(added, ["t1", "t2"]);

        source
            .delete_remote_playlist("pl-1")
            .await
            .expect("delete playlist");

        let requests = seen.lock().unwrap().clone();
        assert!(
            requests
                .iter()
                .any(|(m, p)| m == "POST" && p.starts_with("/Playlists/pl-1/Items?Ids=t1%2Ct2"))
        );
        assert!(
            requests
                .iter()
                .any(|(m, p)| m == "POST" && p == "/Playlists/pl-1")
        );
        assert!(
            requests
                .iter()
                .any(|(m, p)| m == "DELETE" && p == "/Items/pl-1")
        );
    }

    #[tokio::test]
    async fn diagnose_and_avatar_read_server_info_and_user_profile() {
        let (url, _) = fake_jellyfin(HashMap::from([
            (
                "/System/Info/Public",
                (
                    200,
                    serde_json::json!({ "ServerName": "Home Media", "Version": "10.10.3" })
                        .to_string(),
                ),
            ),
            (
                "/Users/Me",
                (
                    200,
                    serde_json::json!({
                        "Id": "u1",
                        "Name": "Ada",
                        "PrimaryImageTag": "img-9"
                    })
                    .to_string(),
                ),
            ),
        ]))
        .await;
        let source = source_for(&url).await;

        let checks = source.diagnose().await;
        assert_eq!(checks.len(), 2);
        assert_eq!(checks[0].detail, "Home Media (10.10.3)");
        assert_eq!(checks[1].detail, "signed in as Ada");

        let avatar = source.account_avatar().await.expect("avatar");
        assert_eq!(
            avatar.as_deref(),
            Some(
                format!(
                    "{url}/Users/u1/Images/Primary?maxWidth=256&quality=90&tag=img-9&api_key=tok"
                )
                .as_str()
            )
        );
    }

    #[tokio::test]
    async fn sync_extracts_play_history_and_push_play_marks_item_played() {
        let (url, seen) = fake_jellyfin(HashMap::from([
            (
                "/Users/u1/Views",
                (
                    200,
                    serde_json::json!({
                        "Items": [{ "Id": "lib-1", "Name": "Music", "CollectionType": "music" }]
                    })
                    .to_string(),
                ),
            ),
            (
                "/Users/u1/Items",
                (
                    200,
                    serde_json::json!({
                        "Items": [{
                            "Id": "tr-1",
                            "Name": "Track One",
                            "Album": "Album One",
                            "AlbumId": "al-1",
                            "Artists": ["Ada"],
                            "RunTimeTicks": 1_800_000_000u64,
                            "UserData": {
                                "PlayCount": 7,
                                "LastPlayedDate": "2025-03-14T15:09:26.0000000Z"
                            }
                        }]
                    })
                    .to_string(),
                ),
            ),
            (
                "/Artists",
                (200, serde_json::json!({ "Items": [] }).to_string()),
            ),
            ("/Users/u1/PlayedItems/tr-1", (200, "{}".to_string())),
        ]))
        .await;
        let source = source_for(&url).await;

        let snapshot = source.fetch_library().await.expect("library");
        assert_eq!(snapshot.play_history.len(), 1);
        assert_eq!(snapshot.play_history[0].track_key, "tr-1");
        assert_eq!(snapshot.play_history[0].count, 7);
        assert_eq!(snapshot.play_history[0].last_played_at, Some(1_741_964_966));

        let pushed = source
            .push_play("tr-1", Some(1_741_964_966))
            .await
            .expect("push play");
        assert!(pushed);

        let requests = seen.lock().unwrap().clone();
        assert!(requests.iter().any(|(method, target)| {
            method == "POST"
                && target == "/Users/u1/PlayedItems/tr-1?datePlayed=2025-03-14T15%3A09%3A26Z"
        }));
    }

    #[tokio::test]
    async fn discover_and_browse_surface_auth_and_total_failures() {
        let (auth_url, _) = fake_jellyfin(HashMap::from([
            ("/Users/u1/Items/Latest", (401, String::new())),
            ("/Users/u1/Items", (401, String::new())),
            ("/MusicGenres", (401, String::new())),
            ("/Users/u1/Items/g1", (401, String::new())),
        ]))
        .await;
        let auth_source = source_for(&auth_url).await;
        assert!(matches!(
            auth_source.discover_home().await,
            Err(SourceError::Auth)
        ));
        assert!(matches!(
            auth_source.browse_page("jf:genre:g1", None).await,
            Err(SourceError::Auth)
        ));

        let (err_url, _) = fake_jellyfin(HashMap::from([
            ("/Users/u1/Items/Latest", (500, String::new())),
            ("/Users/u1/Items", (500, String::new())),
            ("/MusicGenres", (500, String::new())),
            ("/Users/u1/Items/g1", (500, String::new())),
        ]))
        .await;
        let err_source = source_for(&err_url).await;
        assert!(err_source.discover_home().await.is_err());
        assert!(err_source.browse_page("jf:genre:g1", None).await.is_err());

        // Partial non-auth failure still degrades gracefully when at least one shelf succeeds.
        let (partial_url, _) = fake_jellyfin(HashMap::from([
            (
                "/Users/u1/Items/Latest",
                (
                    200,
                    serde_json::json!([{ "Id": "al-1", "Name": "Recent Album" }]).to_string(),
                ),
            ),
            ("/Users/u1/Items", (500, String::new())),
            ("/MusicGenres", (500, String::new())),
        ]))
        .await;
        let partial_source = source_for(&partial_url).await;
        let home = partial_source.discover_home().await.expect("partial ok");
        assert_eq!(home.shelves.len(), 1);
        assert_eq!(home.shelves[0].title, "Recently added");
    }
}
