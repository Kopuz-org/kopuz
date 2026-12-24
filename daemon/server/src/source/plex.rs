//! Plex Media Server `MediaSource` implementation.

use async_trait::async_trait;
use config::Source;
use db::Db;

use crate::plex::{PlexClient, part_id};
use crate::server_ops::ServerConn;

use super::{
    AlbumType, ArtistView, AuthOutcome, Capabilities, FavoritesSync, LibraryActions,
    LibrarySnapshot, MediaSource, PlaylistOps, RadioSeeds, SourceError, StreamInfo,
};

pub(super) struct PlexSource {
    db: Db,
    source: Source,
    client: PlexClient,
}

impl PlexSource {
    pub(super) fn new(db: Db, source: Source, conn: &ServerConn) -> Self {
        Self {
            db,
            source,
            client: PlexClient::new(&conn.url, &conn.token),
        }
    }
}

const CAPABILITIES: Capabilities = Capabilities {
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
    radio: RadioSeeds::NONE,
    play_queue: false,
    playlists: PlaylistOps::None,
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
};

#[async_trait]
impl MediaSource for PlexSource {
    fn source(&self) -> &Source {
        &self.source
    }
    fn db(&self) -> &Db {
        &self.db
    }
    fn capabilities(&self) -> Capabilities {
        CAPABILITIES
    }

    async fn fetch_library(&self) -> Result<LibrarySnapshot, SourceError> {
        let library = self.client.library().await?;
        // Tracks used to be stored under their media part, which a changed file renames.
        self.db
            .rekey_tracks(&self.source, &|key| {
                library.ids_by_part.get(part_id(key)?).cloned()
            })
            .await?;
        Ok(LibrarySnapshot {
            albums: library.albums,
            tracks: library.tracks,
            artists: library.artists,
            track_stats: Vec::new(),
            play_history: Vec::new(),
        })
    }

    async fn search(
        &self,
        query: &str,
    ) -> Result<(Vec<reader::Track>, Vec<reader::Album>), SourceError> {
        self.client.search(query).await
    }

    async fn fetch_favorites(&self) -> Result<Vec<String>, SourceError> {
        // Keep local favorites intact until Plex server-side rating sync is enabled.
        self.db
            .favorites(self.source.as_str())
            .await
            .map_err(SourceError::from)
    }

    async fn push_favorite(&self, _item_id: &str, _on: bool) -> Result<(), SourceError> {
        Ok(())
    }

    async fn resolve_stream(
        &self,
        item_id: &str,
        _: config::StreamQuality,
    ) -> Result<StreamInfo, SourceError> {
        Ok(StreamInfo {
            guard: None,
            url: self.client.track_stream_url(item_id).await?,
            format: None,
            user_agent: None,
            duration_secs: None,
            bitrate: None,
            content_length: None,
            loudness_db: None,
        })
    }

    async fn validate(&self) -> AuthOutcome {
        match self.client.ping().await {
            Ok(_) => AuthOutcome::Valid,
            Err(SourceError::Auth) => AuthOutcome::Expired,
            Err(_) => AuthOutcome::Unreachable,
        }
    }

    async fn add_to_playlist(
        &self,
        _playlist_id: &str,
        _item_refs: &[String],
    ) -> Result<Vec<String>, SourceError> {
        Err(SourceError::unsupported("plex playlists"))
    }

    async fn create_playlist(
        &self,
        _name: &str,
        _item_refs: &[String],
    ) -> Result<String, SourceError> {
        Err(SourceError::unsupported("plex playlists"))
    }

    async fn remove_from_playlist(
        &self,
        _playlist_id: &str,
        _track: &reader::Track,
        _position: usize,
    ) -> Result<(), SourceError> {
        Err(SourceError::unsupported("plex playlists"))
    }
}
