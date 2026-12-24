//! `GrpcApi`: the wire twin of the daemon's in-process `LocalApi`.
//!
//! Implements [`api::KopuzApi`] over the daemon's gRPC surface, so a Rust
//! frontend can swap between embedding the daemon and attaching to one over
//! the socket without touching its data layer. The contract tests in the
//! daemon crate run the same assertions through both implementations.
//!
//! The transport is a Unix domain socket in the user's runtime dir, or on
//! Windows a named pipe (`proto::pipe`). There are no credentials: the
//! socket's file mode, or the pipe's DACL, is the access control, so the
//! kernel decides who may connect. The path is stable across daemon
//! restarts, so `events()` reattaches to it and reports the gap as
//! [`api::ApiEvent::Resync`]. A daemon started with `--listen` is also
//! reachable over plain HTTP/2 through [`GrpcApi::connect_tcp`], again
//! with no credentials.
//!
//! Playback mutations use typed unary RPCs. `events()` owns a reattaching
//! server-streaming subscription.

pub mod launch;

use std::fmt::Display;
use std::path::{Path, PathBuf};

use api::{
    ApiError, CommandAck, ConfigView, FavoritesView, JobKind, JobRef, JobStatus, Page,
    PlayerCommand, PlayerState, QueueEdit, QueueWindow, SetQueueRequest, TrackFilter, TrackPage,
};
use hyper_util::rt::TokioIo;
use proto::convert;
use proto::kopuz_client::KopuzClient;
use tonic::Request;
use tonic::transport::{Channel, Endpoint, Uri};
use tower::service_fn;

type Client = KopuzClient<Channel>;

pub use proto::default_socket_path;

/// Where a daemon is reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    /// A Unix socket, or on Windows a named pipe.
    Socket(PathBuf),
    /// A `host:port` served with `--listen`.
    Tcp(String),
}

pub struct GrpcApi {
    address: Address,
    client: Client,
}

fn wire_error(status: tonic::Status) -> ApiError {
    proto::status::from_status(&status)
}

#[cfg(unix)]
async fn connect(path: &Path) -> std::io::Result<tokio::net::UnixStream> {
    tokio::net::UnixStream::connect(path).await
}

#[cfg(windows)]
async fn connect(path: &Path) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    proto::pipe::connect(path).await
}

async fn tcp(address: &str) -> std::io::Result<tokio::net::TcpStream> {
    let stream = tokio::net::TcpStream::connect(address).await?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

/// The bare error, such as a missing file, does not say what was dialled.
fn not_running(address: impl Display, error: &std::io::Error) -> std::io::Error {
    std::io::Error::new(
        error.kind(),
        format!("no Kopuz daemon answers at {address} ({error}); start Kopuz or run kopuzd"),
    )
}

impl GrpcApi {
    pub fn address(&self) -> &Address {
        &self.address
    }

    /// The socket path, when this client dials one.
    pub fn path(&self) -> Option<&Path> {
        match &self.address {
            Address::Socket(path) => Some(path),
            Address::Tcp(_) => None,
        }
    }

    /// Dial a daemon's `--listen` address, `host:port`. Lazy like
    /// [`GrpcApi::new`]; an address that is not a valid URI is the one
    /// thing reported here.
    pub fn connect_tcp(address: impl Into<String>) -> Result<Self, ApiError> {
        let address = address.into();
        let channel = Endpoint::from_shared(format!("http://{address}"))
            .map_err(|error| ApiError::invalid_input(format!("{address}: {error}")))?
            .connect_with_connector_lazy(service_fn(|uri: Uri| async move {
                let host = uri.host().unwrap_or_default();
                let address = format!("{host}:{}", uri.port_u16().unwrap_or(80));
                let stream = tcp(&address)
                    .await
                    .map_err(|error| not_running(&address, &error))?;
                Ok::<_, std::io::Error>(TokioIo::new(stream))
            }));
        Ok(Self {
            address: Address::Tcp(address),
            client: KopuzClient::new(channel),
        })
    }

    /// `path` is the daemon's socket. The connector dials it lazily, so
    /// construction never blocks and never fails on a daemon that has not
    /// started yet -- the first call reports that instead.
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, ApiError> {
        let path = path.into();
        let dial = path.clone();

        let channel = Endpoint::from_static("http://kopuz.invalid").connect_with_connector_lazy(
            service_fn(move |_: Uri| {
                let dial = dial.clone();
                async move {
                    let stream = connect(&dial)
                        .await
                        .map_err(|error| not_running(dial.display(), &error))?;
                    Ok::<_, std::io::Error>(TokioIo::new(stream))
                }
            }),
        );
        Ok(Self {
            address: Address::Socket(path),
            client: KopuzClient::new(channel),
        })
    }

    fn client(&self) -> Client {
        self.client.clone()
    }
}

#[async_trait::async_trait]
impl api::PlayerApi for GrpcApi {
    async fn player_state(&self) -> Result<PlayerState, ApiError> {
        let state = self
            .client()
            .get_player_state(Request::new(proto::GetPlayerStateRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::player_state_from_proto(state.get_ref()))
    }

    async fn player_command(&self, command: PlayerCommand) -> Result<CommandAck, ApiError> {
        let response = match command {
            PlayerCommand::Play => {
                self.client()
                    .play(Request::new(proto::PlayRequest {}))
                    .await
            }
            PlayerCommand::Pause => {
                self.client()
                    .pause(Request::new(proto::PauseRequest {}))
                    .await
            }
            PlayerCommand::Toggle => {
                self.client()
                    .toggle(Request::new(proto::ToggleRequest {}))
                    .await
            }
            PlayerCommand::Next => {
                self.client()
                    .next(Request::new(proto::NextRequest {}))
                    .await
            }
            PlayerCommand::Previous => {
                self.client()
                    .previous(Request::new(proto::PreviousRequest {}))
                    .await
            }
            PlayerCommand::Stop => {
                self.client()
                    .stop(Request::new(proto::StopRequest {}))
                    .await
            }
            PlayerCommand::Seek {
                position_ms,
                expected_token,
            } => {
                self.client()
                    .seek(Request::new(proto::Seek {
                        position_ms,
                        expected_token,
                    }))
                    .await
            }
            PlayerCommand::SetVolume { volume } => {
                self.client()
                    .set_volume(Request::new(proto::SetVolume { volume }))
                    .await
            }
            PlayerCommand::SetMuted { muted } => {
                self.client()
                    .set_muted(Request::new(proto::SetMuted { muted }))
                    .await
            }
            PlayerCommand::SetSpeed { speed } => {
                self.client()
                    .set_speed(Request::new(proto::SetSpeed { speed }))
                    .await
            }
            PlayerCommand::SetMode { shuffle, loop_mode } => {
                self.client()
                    .set_mode(Request::new(proto::SetMode {
                        shuffle,
                        r#loop: loop_mode.map(|mode| convert::loop_to_proto(mode) as i32),
                    }))
                    .await
            }
            PlayerCommand::SetVersion { version } => {
                self.client()
                    .set_version(Request::new(proto::SetVersion {
                        version: convert::track_version_to_proto(version) as i32,
                    }))
                    .await
            }
        }
        .map_err(wire_error)?;
        Ok(CommandAck {
            rev: response.get_ref().rev,
            basis: None,
        })
    }

    async fn queue_window(&self, page: Page) -> Result<QueueWindow, ApiError> {
        let window = self
            .client()
            .get_queue(Request::new(convert::page_to_proto(page)))
            .await
            .map_err(wire_error)?;
        Ok(convert::queue_window_from_proto(window.get_ref()))
    }

    async fn queue_snapshot(&self) -> Result<api::QueueSnapshot, ApiError> {
        let snapshot = self
            .client()
            .get_queue_snapshot(Request::new(proto::GetQueueSnapshotRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::queue_snapshot_from_proto(snapshot.get_ref()))
    }

    async fn set_queue(&self, request: SetQueueRequest) -> Result<CommandAck, ApiError> {
        let ack = self
            .client()
            .set_queue(Request::new(convert::set_queue_to_proto(&request)))
            .await
            .map_err(wire_error)?;
        Ok(CommandAck {
            rev: ack.get_ref().rev,
            basis: convert::mix_basis_from_proto(ack.get_ref().basis),
        })
    }

    async fn queue_edit(&self, edit: QueueEdit) -> Result<CommandAck, ApiError> {
        let ack = self
            .client()
            .edit_queue(Request::new(convert::queue_edit_to_proto(&edit)))
            .await
            .map_err(wire_error)?;
        Ok(CommandAck {
            rev: ack.get_ref().rev,
            basis: None,
        })
    }

    async fn external_devices(
        &self,
        source_id: String,
    ) -> Result<Vec<api::ExternalDevice>, ApiError> {
        let list = self
            .client()
            .get_external_devices(Request::new(proto::ExternalDevicesRequest { source_id }))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .devices
            .iter()
            .map(convert::external_device_from_proto)
            .collect())
    }

    async fn select_external_device(
        &self,
        source_id: String,
        device_id: Option<String>,
    ) -> Result<(), ApiError> {
        self.client()
            .select_external_device(Request::new(proto::SelectExternalDeviceRequest {
                source_id,
                device_id,
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn output_devices(&self) -> Result<Vec<api::OutputDevice>, ApiError> {
        let list = self
            .client()
            .get_output_devices(Request::new(proto::GetOutputDevicesRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .devices
            .iter()
            .map(convert::output_device_from_proto)
            .collect())
    }

    async fn open_listen_link(&self, link: String) -> Result<(), ApiError> {
        self.client()
            .open_listen_link(Request::new(proto::OpenListenLinkRequest { link }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn video(&self, request: api::VideoRequest) -> Result<api::VideoChunk, ApiError> {
        let chunk = self
            .client()
            .get_video(Request::new(proto::VideoRequest {
                key: request.key,
                start: request.start,
                length: request.length,
            }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(api::VideoChunk {
            content_type: chunk.content_type,
            start: chunk.start,
            total: chunk.total,
            bytes: chunk.data,
        })
    }
}

#[async_trait::async_trait]
impl api::LibraryApi for GrpcApi {
    async fn tracks(&self, filter: TrackFilter, page: Page) -> Result<TrackPage, ApiError> {
        let tracks = self
            .client()
            .get_tracks(Request::new(proto::TracksRequest {
                filter: Some(convert::track_filter_to_proto(&filter)),
                page: Some(convert::page_to_proto(page)),
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::track_page_from_proto(tracks.get_ref()))
    }

    async fn tracks_by_keys(&self, keys: Vec<String>) -> Result<Vec<api::TrackInfo>, ApiError> {
        let tracks = self
            .client()
            .get_tracks_by_keys(Request::new(proto::TracksByKeysRequest { keys }))
            .await
            .map_err(wire_error)?;
        Ok(tracks
            .get_ref()
            .items
            .iter()
            .map(convert::track_info_from_proto)
            .collect())
    }

    async fn find_files(&self, files: api::FileList) -> Result<api::FoundFiles, ApiError> {
        use proto::find_files_request::Files;
        let files = match files {
            api::FileList::Paths(paths) => Files::Paths(proto::FilePaths { paths }),
            api::FileList::Playlist { m3u, base_dir } => {
                Files::Playlist(proto::PlaylistFile { m3u, base_dir })
            }
        };
        let found = self
            .client()
            .find_files(Request::new(proto::FindFilesRequest { files: Some(files) }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(api::FoundFiles {
            tracks: found
                .tracks
                .iter()
                .map(convert::track_info_from_proto)
                .collect(),
            missing: found.missing,
        })
    }

    async fn albums(&self, query: api::AlbumQuery, page: Page) -> Result<api::AlbumPage, ApiError> {
        let albums = self
            .client()
            .get_albums(Request::new(convert::albums_request_to_proto(&query, page)))
            .await
            .map_err(wire_error)?;
        Ok(convert::album_page_from_proto(albums.get_ref()))
    }

    async fn albums_recently_added(&self, page: Page) -> Result<api::AlbumPage, ApiError> {
        let albums = self
            .client()
            .get_recently_added_albums(Request::new(convert::page_to_proto(page)))
            .await
            .map_err(wire_error)?;
        Ok(convert::album_page_from_proto(albums.get_ref()))
    }

    async fn artist_info(&self, artist: String) -> Result<Option<api::ArtistInfoView>, ApiError> {
        let response = self
            .client()
            .get_artist_info(Request::new(proto::ArtistRequest { key: artist }))
            .await
            .map_err(wire_error)?;
        Ok(response
            .get_ref()
            .about
            .as_ref()
            .map(convert::artist_about_from_proto))
    }

    async fn album(&self, id: String) -> Result<Option<api::AlbumInfo>, ApiError> {
        let album = self
            .client()
            .get_album(Request::new(proto::AlbumRef { id }))
            .await
            .map_err(wire_error)?;
        Ok(album
            .get_ref()
            .album
            .as_ref()
            .map(convert::album_info_from_proto))
    }

    async fn album_tracks(&self, id: String, page: Page) -> Result<api::TrackPage, ApiError> {
        let tracks = self
            .client()
            .get_album_tracks(Request::new(proto::AlbumTracksRequest {
                id,
                page: Some(convert::page_to_proto(page)),
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::track_page_from_proto(tracks.get_ref()))
    }

    async fn artists(
        &self,
        query: api::ArtistQuery,
        page: Page,
    ) -> Result<api::ArtistPage, ApiError> {
        let artists = self
            .client()
            .get_artists(Request::new(convert::artists_request_to_proto(
                &query, page,
            )))
            .await
            .map_err(wire_error)?;
        Ok(convert::artist_page_from_proto(artists.get_ref()))
    }

    async fn album_letters(
        &self,
        query: api::AlbumQuery,
    ) -> Result<Vec<api::LetterOffset>, ApiError> {
        let letters = self
            .client()
            .get_album_letters(Request::new(convert::album_query_to_proto(&query)))
            .await
            .map_err(wire_error)?;
        Ok(convert::letter_index_from_proto(letters.get_ref()))
    }

    async fn artist_letters(
        &self,
        query: api::ArtistQuery,
    ) -> Result<Vec<api::LetterOffset>, ApiError> {
        let letters = self
            .client()
            .get_artist_letters(Request::new(convert::artist_query_to_proto(&query)))
            .await
            .map_err(wire_error)?;
        Ok(convert::letter_index_from_proto(letters.get_ref()))
    }

    async fn artist_tracks(&self, artist: String, page: Page) -> Result<api::TrackPage, ApiError> {
        let tracks = self
            .client()
            .get_artist_tracks(Request::new(convert::artist_tracks_request_to_proto(
                &artist, page,
            )))
            .await
            .map_err(wire_error)?;
        Ok(convert::track_page_from_proto(tracks.get_ref()))
    }

    async fn artist(&self, artist: String) -> Result<api::ArtistDetail, ApiError> {
        let detail = self
            .client()
            .get_artist(Request::new(proto::ArtistRequest {
                key: artist.to_string(),
            }))
            .await
            .map_err(wire_error)?;
        convert::artist_detail_from_proto(detail.get_ref())
            .ok_or_else(|| ApiError::internal("the daemon sent an artist detail naming no artist"))
    }

    async fn artist_sample_tracks(&self, page: Page) -> Result<api::TrackPage, ApiError> {
        let tracks = self
            .client()
            .get_artist_sample_tracks(Request::new(convert::page_to_proto(page)))
            .await
            .map_err(wire_error)?;
        Ok(convert::track_page_from_proto(tracks.get_ref()))
    }

    async fn genres(&self) -> Result<Vec<String>, ApiError> {
        let genres = self
            .client()
            .get_genres(Request::new(proto::GetGenresRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(genres.into_inner().genres)
    }

    async fn top_genre(&self) -> Result<Option<String>, ApiError> {
        let genre = self
            .client()
            .get_top_genre(Request::new(proto::GetTopGenreRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(genre.into_inner().genre)
    }

    async fn genre_tracks(&self, genre: String, page: Page) -> Result<api::TrackPage, ApiError> {
        let tracks = self
            .client()
            .get_genre_tracks(Request::new(proto::GenreTracksRequest {
                genre,
                page: Some(convert::page_to_proto(page)),
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::track_page_from_proto(tracks.get_ref()))
    }

    async fn recent_tracks(&self, page: Page) -> Result<api::TrackPage, ApiError> {
        let tracks = self
            .client()
            .get_recent_tracks(Request::new(convert::page_to_proto(page)))
            .await
            .map_err(wire_error)?;
        Ok(convert::track_page_from_proto(tracks.get_ref()))
    }

    async fn search(&self, request: api::SearchRequest) -> Result<api::SearchResults, ApiError> {
        let results = self
            .client()
            .search(Request::new(convert::search_request_to_proto(&request)))
            .await
            .map_err(wire_error)?;
        Ok(convert::search_results_from_proto(results.get_ref()))
    }

    async fn search_suggestions(
        &self,
        query: String,
    ) -> Result<Vec<api::SearchSuggestion>, ApiError> {
        let suggestions = self
            .client()
            .get_search_suggestions(Request::new(proto::SearchSuggestionsRequest { query }))
            .await
            .map_err(wire_error)?;
        Ok(suggestions
            .get_ref()
            .suggestions
            .iter()
            .map(convert::search_suggestion_from_proto)
            .collect())
    }

    async fn sponsor_segments(&self, key: String) -> Result<Vec<api::SponsorSegment>, ApiError> {
        let reply = self
            .client()
            .get_sponsor_segments(Request::new(proto::TrackRef { key }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(reply
            .items
            .into_iter()
            .map(|s| api::SponsorSegment {
                start_ms: s.start_ms,
                end_ms: s.end_ms,
            })
            .collect())
    }

    async fn track_web_url(&self, key: String) -> Result<Option<String>, ApiError> {
        let url = self
            .client()
            .get_track_web_url(Request::new(proto::TrackWebUrlRequest { key }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(url.url)
    }

    async fn album_web_url(&self, id: String) -> Result<Option<String>, ApiError> {
        let url = self
            .client()
            .get_album_web_url(Request::new(proto::AlbumWebUrlRequest { id }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(url.url)
    }

    async fn share_link(&self, kind: api::CatalogItemKind, id: String) -> Result<String, ApiError> {
        let link = self
            .client()
            .get_share_link(Request::new(proto::ShareLinkRequest {
                kind: convert::catalog_item_kind_to_proto(kind) as i32,
                id,
            }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(link.url)
    }

    async fn catalog(&self, continuation: Option<String>) -> Result<api::CatalogPage, ApiError> {
        let page = self
            .client()
            .get_catalog(Request::new(proto::CatalogRequest { continuation }))
            .await
            .map_err(wire_error)?;
        Ok(convert::catalog_page_from_proto(page.get_ref()))
    }

    async fn catalog_detail(
        &self,
        request: api::CatalogDetailRequest,
    ) -> Result<api::CatalogDetail, ApiError> {
        let detail = self
            .client()
            .get_catalog_detail(Request::new(convert::catalog_detail_request_to_proto(
                &request,
            )))
            .await
            .map_err(wire_error)?;
        Ok(convert::catalog_detail_from_proto(detail.get_ref()))
    }

    async fn for_you(&self) -> Result<api::ForYou, ApiError> {
        let mix = self
            .client()
            .get_for_you(Request::new(proto::GetForYouRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::for_you_from_proto(mix.get_ref()))
    }

    async fn refresh_for_you(&self) -> Result<api::ForYou, ApiError> {
        let mix = self
            .client()
            .refresh_for_you(Request::new(proto::RefreshForYouRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::for_you_from_proto(mix.get_ref()))
    }

    async fn discover_rows(&self) -> Result<api::DiscoverRows, ApiError> {
        let rows = self
            .client()
            .get_discover_rows(Request::new(proto::GetDiscoverRowsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::discover_rows_from_proto(rows.get_ref()))
    }

    async fn refresh_discover_rows(&self) -> Result<api::DiscoverRows, ApiError> {
        let rows = self
            .client()
            .refresh_discover_rows(Request::new(proto::RefreshDiscoverRowsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::discover_rows_from_proto(rows.get_ref()))
    }

    async fn radio_stations(&self) -> Result<Vec<api::RadioStationInfo>, ApiError> {
        let list = self
            .client()
            .get_radio_stations(Request::new(proto::GetRadioStationsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .stations
            .iter()
            .map(convert::radio_station_from_proto)
            .collect())
    }

    async fn search_radio(
        &self,
        query: String,
        limit: u32,
    ) -> Result<Vec<api::RadioStationInfo>, ApiError> {
        let list = self
            .client()
            .search_radio(Request::new(proto::SearchRadioRequest { query, limit }))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .stations
            .iter()
            .map(convert::radio_station_from_proto)
            .collect())
    }

    async fn pin_radio_station(&self, id: String, pinned: bool) -> Result<(), ApiError> {
        self.client()
            .pin_radio_station(Request::new(proto::PinRadioStationRequest { id, pinned }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn validate_radio_registry(&self, url: String) -> Result<u32, ApiError> {
        let info = self
            .client()
            .validate_radio_registry(Request::new(proto::ValidateRadioRegistryRequest { url }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(info.stations)
    }

    async fn track_tags(&self, key: String) -> Result<api::TrackTags, ApiError> {
        let tags = self
            .client()
            .get_track_tags(Request::new(proto::TrackRef { key }))
            .await
            .map_err(wire_error)?;
        Ok(convert::track_tags_from_proto(tags.into_inner()))
    }

    async fn update_track_metadata(
        &self,
        patch: api::TrackMetadataPatch,
    ) -> Result<api::TrackInfo, ApiError> {
        let track = self
            .client()
            .update_track_metadata(Request::new(convert::track_patch_to_proto(&patch)))
            .await
            .map_err(wire_error)?;
        Ok(convert::track_info_from_proto(track.get_ref()))
    }

    async fn delete_tracks(&self, keys: Vec<String>, from_disk: bool) -> Result<(), ApiError> {
        self.client()
            .delete_tracks(Request::new(proto::DeleteTracksRequest { keys, from_disk }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn delete_album(&self, id: String, from_disk: bool) -> Result<(), ApiError> {
        self.client()
            .delete_album(Request::new(proto::DeleteAlbumRequest { id, from_disk }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn upload_artwork(&self, upload: api::ArtworkUpload) -> Result<(), ApiError> {
        self.client()
            .upload_artwork(Request::new(convert::artwork_upload_to_proto(&upload)))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn remove_artwork(&self, target: api::ArtworkTarget) -> Result<(), ApiError> {
        self.client()
            .remove_artwork(Request::new(convert::artwork_target_to_proto(&target)))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn refresh_artist_artwork(
        &self,
        artists: Vec<String>,
        force: bool,
    ) -> Result<(), ApiError> {
        self.client()
            .refresh_artist_artwork(Request::new(convert::refresh_artists_to_proto(
                &artists, force,
            )))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn favorites(&self) -> Result<FavoritesView, ApiError> {
        let favorites = self
            .client()
            .get_favorites(Request::new(proto::GetFavoritesRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::favorites_from_proto(favorites.get_ref()))
    }

    async fn set_favorite(&self, key: String, favorite: bool) -> Result<(), ApiError> {
        self.client()
            .set_favorite(Request::new(proto::FavoriteRequest { key, favorite }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn set_star_rating(&self, key: String, stars: u8) -> Result<(), ApiError> {
        self.client()
            .set_star_rating(Request::new(proto::StarRatingRequest {
                key,
                stars: u32::from(stars),
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn dont_recommend(&self, key: String) -> Result<(), ApiError> {
        self.client()
            .dont_recommend(Request::new(proto::DontRecommendRequest { key }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn rate(&self, item_ref: String, rating: api::Rating) -> Result<(), ApiError> {
        self.client()
            .rate(Request::new(proto::RateRequest {
                item_ref,
                rating: convert::rating_to_proto(rating) as i32,
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn follow(&self, artist_ref: String, follow: bool) -> Result<(), ApiError> {
        self.client()
            .follow(Request::new(proto::FollowRequest { artist_ref, follow }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn save(&self, item_ref: String, saved: bool) -> Result<(), ApiError> {
        self.client()
            .save(Request::new(proto::SaveRequest { item_ref, saved }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn remove_from_history(&self, token: String) -> Result<(), ApiError> {
        self.client()
            .remove_from_history(Request::new(proto::RemoveFromHistoryRequest { token }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn folder_tracks(&self, prefix: String, page: Page) -> Result<api::TrackPage, ApiError> {
        let tracks = self
            .client()
            .get_folder_tracks(Request::new(proto::FolderRequest {
                prefix,
                page: Some(convert::page_to_proto(page)),
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::track_page_from_proto(tracks.get_ref()))
    }

    async fn lyrics(&self, key: String) -> Result<api::LyricsView, ApiError> {
        let lyrics = self
            .client()
            .get_lyrics(Request::new(proto::TrackRef { key }))
            .await
            .map_err(wire_error)?;
        Ok(convert::lyrics_from_proto(lyrics.get_ref()))
    }

    async fn similar_artists(&self, name: String) -> Result<Vec<api::SimilarArtist>, ApiError> {
        let answer = self
            .client()
            .get_similar_artists(Request::new(proto::SimilarArtistsRequest { name }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(answer
            .artists
            .into_iter()
            .map(|artist| api::SimilarArtist {
                name: artist.name,
                key: artist.key,
            })
            .collect())
    }

    async fn listening_stats(&self, days: Option<u32>) -> Result<api::ListeningStats, ApiError> {
        let stats = self
            .client()
            .get_listening_stats(Request::new(proto::ListeningStatsRequest { days }))
            .await
            .map_err(wire_error)?
            .into_inner();
        let ranked = |ranked: proto::Ranked| api::Ranked {
            name: ranked.name,
            detail: ranked.detail,
            plays: ranked.plays,
        };
        Ok(api::ListeningStats {
            plays: stats.plays,
            seconds: stats.seconds,
            tracks: stats
                .tracks
                .into_iter()
                .map(|track| api::RankedTrack {
                    key: track.key,
                    title: track.title,
                    artist: track.artist,
                    plays: track.plays,
                })
                .collect(),
            artists: stats.artists.into_iter().map(ranked).collect(),
            albums: stats.albums.into_iter().map(ranked).collect(),
            days: stats
                .days
                .into_iter()
                .map(|day| api::DayPlays {
                    day: day.day,
                    plays: day.plays,
                })
                .collect(),
        })
    }

    async fn stats(&self) -> Result<api::StatsView, ApiError> {
        let stats = self
            .client()
            .get_stats(Request::new(proto::GetStatsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::stats_from_proto(stats.get_ref()))
    }
}

#[async_trait::async_trait]
impl api::ArtworkApi for GrpcApi {
    async fn artwork(&self, request: api::ArtworkRequest) -> Result<api::ArtworkData, ApiError> {
        let mut stream = self
            .client()
            .get_artwork(Request::new(convert::artwork_request_to_proto(&request)))
            .await
            .map_err(wire_error)?
            .into_inner();
        let mut data = api::ArtworkData::default();

        while let Some(chunk) = stream.message().await.map_err(wire_error)? {
            if !chunk.content_type.is_empty() {
                data.content_type = chunk.content_type;
            }
            data.bytes.extend_from_slice(&chunk.data);
        }
        Ok(data)
    }

    async fn artwork_settings(&self) -> Result<Vec<api::FieldSpec>, ApiError> {
        let settings = self
            .client()
            .get_artwork_settings(Request::new(proto::GetArtworkSettingsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(settings
            .get_ref()
            .fields
            .iter()
            .map(convert::field_spec_from_proto)
            .collect())
    }

    async fn set_artwork_settings(
        &self,
        values: Vec<api::FieldValue>,
    ) -> Result<Vec<api::FieldSpec>, ApiError> {
        let settings = self
            .client()
            .set_artwork_settings(Request::new(proto::SetArtworkSettingsRequest {
                values: values.iter().map(convert::field_value_to_proto).collect(),
            }))
            .await
            .map_err(wire_error)?;
        Ok(settings
            .get_ref()
            .fields
            .iter()
            .map(convert::field_spec_from_proto)
            .collect())
    }
}

#[async_trait::async_trait]
impl api::ConfigApi for GrpcApi {
    async fn config(&self) -> Result<ConfigView, ApiError> {
        let view = self
            .client()
            .get_config(Request::new(proto::GetConfigRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::config_view_from_proto(view.get_ref()))
    }

    async fn edit_config(
        &self,
        edits: Vec<config::SettingsEdit>,
    ) -> Result<api::EditReport, ApiError> {
        let report = self
            .client()
            .edit_config(Request::new(proto::EditConfigRequest {
                edits: edits.iter().map(convert::config_edit_to_proto).collect(),
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::edit_report_from_proto(report.get_ref()))
    }

    async fn preview_equalizer(
        &self,
        equalizer: config::EqualizerSettings,
    ) -> Result<(), ApiError> {
        self.client()
            .preview_equalizer(Request::new(convert::equalizer_to_proto(&equalizer)))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn preview_replay_gain(
        &self,
        replay_gain: config::ReplayGainSettings,
    ) -> Result<(), ApiError> {
        self.client()
            .preview_replay_gain(Request::new(convert::replay_gain_to_proto(replay_gain)))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn daemon_status(&self) -> Result<api::DaemonStatus, ApiError> {
        let status = self
            .client()
            .get_status(Request::new(proto::GetStatusRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::daemon_status_from_proto(status.get_ref()))
    }

    async fn update_status(&self) -> Result<api::UpdateStatus, ApiError> {
        let status = self
            .client()
            .get_update_status(Request::new(proto::GetUpdateStatusRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::update_status_from_proto(status.get_ref()))
    }

    async fn check_for_update(&self) -> Result<api::UpdateStatus, ApiError> {
        let status = self
            .client()
            .check_for_update(Request::new(proto::CheckForUpdateRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::update_status_from_proto(status.get_ref()))
    }

    async fn install_update(&self, app_pid: Option<u32>) -> Result<(), ApiError> {
        self.client()
            .install_update(Request::new(proto::InstallUpdateRequest { app_pid }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }
}

#[async_trait::async_trait]
impl api::PluginApi for GrpcApi {
    async fn plugins(&self) -> Result<api::PluginCatalog, ApiError> {
        let catalog = self
            .client()
            .get_plugins(Request::new(proto::GetPluginsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::plugin_catalog_from_proto(catalog.get_ref()))
    }

    async fn install_plugin(
        &self,
        id: String,
        network: Vec<String>,
    ) -> Result<api::PluginInfo, ApiError> {
        let info = self
            .client()
            .install_plugin(Request::new(proto::InstallPluginRequest { id, network }))
            .await
            .map_err(wire_error)?;
        Ok(convert::plugin_info_from_proto(info.get_ref()))
    }

    async fn uninstall_plugin(&self, id: String) -> Result<(), ApiError> {
        self.client()
            .uninstall_plugin(Request::new(proto::PluginId { id }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn plugin_actions(&self) -> Result<Vec<api::PluginAction>, ApiError> {
        let list = self
            .client()
            .get_plugin_actions(Request::new(proto::GetPluginActionsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::plugin_actions_from_proto(list.get_ref()))
    }

    async fn run_plugin_action(
        &self,
        plugin: String,
        id: String,
        target: api::ActionTarget,
        input: Option<String>,
    ) -> Result<Option<String>, ApiError> {
        let answer = self
            .client()
            .run_plugin_action(Request::new(convert::run_plugin_action_to_proto(
                plugin, id, target, input,
            )))
            .await
            .map_err(wire_error)?;
        Ok(answer.into_inner().message)
    }

    async fn plugin_panels(&self) -> Result<Vec<api::PluginPanel>, ApiError> {
        let list = self
            .client()
            .get_plugin_panels(Request::new(proto::GetPluginPanelsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::plugin_panels_from_proto(list.get_ref()))
    }

    async fn community_themes(&self) -> Result<api::ThemeCatalog, ApiError> {
        let catalog = self
            .client()
            .get_community_themes(Request::new(proto::GetCommunityThemesRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::theme_catalog_from_proto(catalog.get_ref()))
    }

    async fn submit_community_theme(
        &self,
        submission: api::ThemeSubmission,
    ) -> Result<api::CommunityTheme, ApiError> {
        let theme = self
            .client()
            .submit_community_theme(Request::new(convert::theme_submission_to_proto(
                &submission,
            )))
            .await
            .map_err(wire_error)?;
        Ok(convert::community_theme_from_proto(theme.get_ref()))
    }

    async fn render_plugin_panel(
        &self,
        plugin: String,
        id: String,
        target: api::PanelTarget,
    ) -> Result<Vec<api::PanelBlock>, ApiError> {
        let blocks = self
            .client()
            .render_plugin_panel(Request::new(convert::render_plugin_panel_to_proto(
                plugin, id, target,
            )))
            .await
            .map_err(wire_error)?;
        Ok(convert::panel_blocks_from_proto(blocks.get_ref()))
    }
}

#[async_trait::async_trait]
impl api::PrefsApi for GrpcApi {
    async fn frontend_prefs(&self, frontend: String) -> Result<Vec<api::FrontendPref>, ApiError> {
        let list = self
            .client()
            .get_frontend_prefs(Request::new(proto::GetFrontendPrefsRequest { frontend }))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .prefs
            .iter()
            .map(convert::frontend_pref_from_proto)
            .collect())
    }

    async fn set_frontend_prefs(
        &self,
        frontend: String,
        entries: Vec<api::PrefEntry>,
    ) -> Result<(), ApiError> {
        self.client()
            .set_frontend_prefs(Request::new(proto::SetFrontendPrefsRequest {
                frontend,
                entries: entries.iter().map(convert::pref_entry_to_proto).collect(),
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }
}

#[async_trait::async_trait]
impl api::JobApi for GrpcApi {
    async fn start_job(&self, kind: JobKind) -> Result<JobRef, ApiError> {
        let job = self
            .client()
            .start_job(Request::new(proto::StartJobRequest {
                kind: convert::job_kind_to_proto(kind) as i32,
            }))
            .await
            .map_err(wire_error)?;
        Ok(JobRef {
            job_id: job.get_ref().job_id.clone(),
        })
    }

    async fn download(&self, keys: Vec<String>) -> Result<JobRef, ApiError> {
        let job = self
            .client()
            .start_downloads(Request::new(proto::DownloadRequest { keys }))
            .await
            .map_err(wire_error)?;
        Ok(JobRef {
            job_id: job.get_ref().job_id.clone(),
        })
    }

    async fn rip_audio(&self, keys: Vec<String>, output_dir: String) -> Result<JobRef, ApiError> {
        let job = self
            .client()
            .rip_audio(Request::new(proto::RipAudioRequest { keys, output_dir }))
            .await
            .map_err(wire_error)?;
        Ok(JobRef {
            job_id: job.get_ref().job_id.clone(),
        })
    }

    async fn downloads(&self) -> Result<Vec<String>, ApiError> {
        let list = self
            .client()
            .get_downloads(Request::new(proto::GetDownloadsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(list.get_ref().keys.clone())
    }

    async fn remove_download(&self, key: String) -> Result<(), ApiError> {
        self.client()
            .remove_download(Request::new(proto::TrackRef { key }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn download_statuses(&self) -> Result<Vec<api::DownloadItemStatus>, ApiError> {
        let list = self
            .client()
            .get_download_statuses(Request::new(proto::GetDownloadStatusesRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .items
            .iter()
            .map(convert::download_status_from_proto)
            .collect())
    }

    async fn offline_cache_status(&self) -> Result<api::OfflineCacheStatus, ApiError> {
        let status = self
            .client()
            .get_offline_cache_status(Request::new(proto::GetOfflineCacheStatusRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::offline_cache_status_from_proto(status.get_ref()))
    }

    async fn clear_offline_cache(&self) -> Result<(), ApiError> {
        self.client()
            .clear_offline_cache(Request::new(proto::ClearOfflineCacheRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn download_url(&self, url: String, format: String) -> Result<JobRef, ApiError> {
        let job = self
            .client()
            .download_url(Request::new(proto::DownloadUrlRequest { url, format }))
            .await
            .map_err(wire_error)?;
        Ok(JobRef {
            job_id: job.get_ref().job_id.clone(),
        })
    }

    async fn search_downloads(
        &self,
        query: String,
    ) -> Result<Vec<api::DownloadCandidate>, ApiError> {
        let found = self
            .client()
            .search_downloads(Request::new(proto::SearchDownloadsRequest { query }))
            .await
            .map_err(wire_error)?;
        Ok(found
            .get_ref()
            .candidates
            .iter()
            .map(convert::download_candidate_from_proto)
            .collect())
    }

    async fn download_formats(&self) -> Result<Vec<api::ChoiceOption>, ApiError> {
        let formats = self
            .client()
            .get_download_formats(Request::new(proto::GetDownloadFormatsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(formats
            .get_ref()
            .formats
            .iter()
            .map(convert::choice_option_from_proto)
            .collect())
    }

    async fn downloader_settings(&self) -> Result<Vec<api::FieldSpec>, ApiError> {
        let settings = self
            .client()
            .get_downloader_settings(Request::new(proto::GetDownloaderSettingsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(settings
            .get_ref()
            .fields
            .iter()
            .map(convert::field_spec_from_proto)
            .collect())
    }

    async fn set_downloader_settings(
        &self,
        values: Vec<api::FieldValue>,
    ) -> Result<Vec<api::FieldSpec>, ApiError> {
        let settings = self
            .client()
            .set_downloader_settings(Request::new(proto::SetDownloaderSettingsRequest {
                values: values.iter().map(convert::field_value_to_proto).collect(),
            }))
            .await
            .map_err(wire_error)?;
        Ok(settings
            .get_ref()
            .fields
            .iter()
            .map(convert::field_spec_from_proto)
            .collect())
    }

    async fn downloader_history(&self) -> Result<Vec<api::DownloadHistoryEntry>, ApiError> {
        let history = self
            .client()
            .get_downloader_history(Request::new(proto::GetDownloaderHistoryRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(history
            .get_ref()
            .entries
            .iter()
            .map(convert::download_history_entry_from_proto)
            .collect())
    }

    async fn clear_downloader_history(&self) -> Result<(), ApiError> {
        self.client()
            .clear_downloader_history(Request::new(proto::ClearDownloaderHistoryRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn jobs(&self) -> Result<Vec<JobStatus>, ApiError> {
        let jobs = self
            .client()
            .get_jobs(Request::new(proto::GetJobsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(jobs
            .get_ref()
            .jobs
            .iter()
            .map(convert::job_status_from_proto)
            .collect())
    }

    async fn cancel_job(&self, id: String) -> Result<(), ApiError> {
        self.client()
            .cancel_job(Request::new(proto::JobId { id }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }
}

impl api::EventApi for GrpcApi {
    /// Holds a server-streaming subscription, reconnecting with the last seen
    /// sequence after drops. Unknown event kinds are skipped, matching the
    /// protocol's forward-compatibility rule; a gap past the daemon's replay
    /// ring surfaces as `ApiEvent::Resync`.
    fn events(&self) -> api::EventStream {
        use futures_util::StreamExt;
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let client = self.client.clone();
        tokio::spawn(run_event_loop(client, tx));
        futures_util::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|event| (event, rx))
        })
        .boxed()
    }
}

async fn run_event_loop(client: Client, tx: tokio::sync::mpsc::UnboundedSender<api::ApiEvent>) {
    let mut attached = false;
    loop {
        if attached && tx.send(api::ApiEvent::Resync).is_err() {
            return;
        }
        match stream_once(client.clone(), &tx).await {
            Ok(()) => return,

            Err(error) if error.code == api::ErrorCode::DaemonGone => {
                tracing::info!(%error, "the daemon is gone; ending the event stream");
                return;
            }
            Err(error) => tracing::debug!(%error, "daemon event stream ended; reattaching"),
        }
        attached = true;
        if tx.is_closed() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
}

async fn stream_once(
    mut client: Client,
    tx: &tokio::sync::mpsc::UnboundedSender<api::ApiEvent>,
) -> Result<(), ApiError> {
    let mut inbound = client
        .subscribe(Request::new(proto::SubscribeRequest {}))
        .await
        .map_err(wire_error)?
        .into_inner();
    loop {
        let message = tokio::select! {
            message = inbound.message() => message,
            () = tx.closed() => return Ok(()),
        };
        match message {
            Ok(Some(proto::EventEnvelope { event })) => {
                if let Some(event) = event.and_then(|event| convert::event_from_proto(&event))
                    && tx.send(event).is_err()
                {
                    return Ok(());
                }
            }
            Ok(None) => return Err(ApiError::internal("event stream ended")),
            Err(status) => return Err(wire_error(status)),
        }
    }
}

#[async_trait::async_trait]
impl api::PlaylistApi for GrpcApi {
    async fn playlists(&self) -> Result<api::PlaylistCatalog, ApiError> {
        let catalog = self
            .client()
            .get_playlists(Request::new(proto::GetPlaylistsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::playlist_catalog_from_proto(catalog.get_ref()))
    }

    async fn create_playlist(&self, name: String, keys: Vec<String>) -> Result<String, ApiError> {
        let id = self
            .client()
            .create_playlist(Request::new(proto::CreatePlaylistRequest { name, keys }))
            .await
            .map_err(wire_error)?;
        Ok(id.into_inner().id)
    }

    async fn import_external_playlist(
        &self,
        source: api::ExternalPlaylist,
    ) -> Result<api::PlaylistImport, ApiError> {
        use proto::import_external_playlist_request::Source;
        let source = match source {
            api::ExternalPlaylist::Link(link) => Source::Link(link),
            api::ExternalPlaylist::Csv { name, text } => {
                Source::Csv(proto::CsvPlaylist { name, text })
            }
        };
        let import = self
            .client()
            .import_external_playlist(Request::new(proto::ImportExternalPlaylistRequest {
                source: Some(source),
            }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(api::PlaylistImport {
            id: import.id,
            matched: import.matched,
            missing: import.missing,
        })
    }

    async fn import_playlist(
        &self,
        name: String,
        m3u: String,
        base_dir: Option<String>,
    ) -> Result<api::PlaylistImport, ApiError> {
        let import = self
            .client()
            .import_playlist(Request::new(proto::ImportPlaylistRequest {
                name,
                m3u,
                base_dir,
            }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(api::PlaylistImport {
            id: import.id,
            matched: import.matched,
            missing: import.missing,
        })
    }

    async fn rename_playlist(&self, id: String, name: String) -> Result<(), ApiError> {
        self.client()
            .rename_playlist(Request::new(proto::RenamePlaylistRequest {
                id,
                name,
                description: None,
                privacy: None,
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn edit_playlist(&self, id: String, edit: api::PlaylistEdit) -> Result<(), ApiError> {
        if edit.name.is_none() && edit.description.is_none() && edit.privacy.is_none() {
            return Ok(());
        }
        self.client()
            .rename_playlist(Request::new(proto::RenamePlaylistRequest {
                id,
                name: edit.name.unwrap_or_default(),
                description: edit.description,
                privacy: edit
                    .privacy
                    .map(|privacy| convert::playlist_privacy_to_proto(privacy) as i32),
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn delete_playlist(&self, id: String) -> Result<(), ApiError> {
        self.client()
            .delete_playlist(Request::new(proto::PlaylistId { id }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn add_playlist_tracks(&self, id: String, keys: Vec<String>) -> Result<(), ApiError> {
        self.client()
            .add_playlist_tracks(Request::new(proto::AddPlaylistTracksRequest { id, keys }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn remove_playlist_track(&self, id: String, index: u32) -> Result<(), ApiError> {
        self.client()
            .remove_playlist_track(Request::new(proto::RemovePlaylistTrackRequest {
                id,
                index,
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn reorder_playlist(
        &self,
        id: String,
        reorder: api::PlaylistReorder,
    ) -> Result<(), ApiError> {
        self.client()
            .reorder_playlist(Request::new(proto::ReorderPlaylistRequest {
                id,
                from: reorder.from,
                to: reorder.to,
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn refresh_playlist(&self, id: String) -> Result<(), ApiError> {
        self.client()
            .refresh_playlist(Request::new(proto::PlaylistId { id }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn create_playlist_folder(&self, name: String) -> Result<String, ApiError> {
        let id = self
            .client()
            .create_playlist_folder(Request::new(proto::CreatePlaylistFolderRequest { name }))
            .await
            .map_err(wire_error)?;
        Ok(id.into_inner().id)
    }

    async fn rename_playlist_folder(&self, id: String, name: String) -> Result<(), ApiError> {
        self.client()
            .rename_playlist_folder(Request::new(proto::RenamePlaylistFolderRequest {
                id,
                name,
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn delete_playlist_folder(&self, id: String) -> Result<(), ApiError> {
        self.client()
            .delete_playlist_folder(Request::new(proto::PlaylistFolderId { id }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn move_playlist(
        &self,
        playlist_id: String,
        folder_id: Option<String>,
    ) -> Result<(), ApiError> {
        self.client()
            .move_playlist(Request::new(proto::MovePlaylistRequest {
                playlist_id,
                folder_id,
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }
}

/// An upload's content in the pieces the daemon takes it in.
fn upload_chunks(content: Vec<u8>) -> impl Iterator<Item = Vec<u8>> {
    let mut bytes = content.into_iter();
    std::iter::from_fn(move || {
        let chunk: Vec<u8> = bytes.by_ref().take(256 * 1024).collect();
        (!chunk.is_empty()).then_some(chunk)
    })
}

/// An album's files as upload messages: each one named, then its content.
struct AlbumChunks {
    files: std::vec::IntoIter<api::UploadFile>,
    content: std::vec::IntoIter<u8>,
}

impl Iterator for AlbumChunks {
    type Item = proto::AlbumUploadChunk;

    fn next(&mut self) -> Option<Self::Item> {
        let content: Vec<u8> = self.content.by_ref().take(256 * 1024).collect();
        if !content.is_empty() {
            return Some(proto::AlbumUploadChunk {
                content,
                ..Default::default()
            });
        }
        let file = self.files.next()?;
        let total_bytes = file.content.len() as u64;
        self.content = file.content.into_iter();
        Some(proto::AlbumUploadChunk {
            filename: file.filename,
            total_bytes,
            ..Default::default()
        })
    }
}

#[async_trait::async_trait]
impl api::SourceApi for GrpcApi {
    async fn storage_quota(&self, id: String) -> Result<api::StorageQuota, ApiError> {
        let quota = self
            .client()
            .get_storage_quota(Request::new(proto::SourceId { id }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(api::StorageQuota {
            used_bytes: quota.used_bytes,
            quota_bytes: quota.quota_bytes,
            remaining_bytes: quota.remaining_bytes,
        })
    }

    async fn upload_track(&self, upload: api::TrackUpload) -> Result<(), ApiError> {
        if upload.content.is_empty() || upload.content.len() > api::MAX_MUSIC_UPLOAD_BYTES {
            return Err(ApiError::invalid_input(
                "audio files must be between 1 byte and 500 MiB",
            ));
        }
        let header = proto::TrackUploadChunk {
            source_id: upload.source_id,
            filename: upload.filename,
            total_bytes: upload.content.len() as u64,
            content: Vec::new(),
            album: upload.album,
        };
        let chunks = upload_chunks(upload.content).map(|content| proto::TrackUploadChunk {
            content,
            ..Default::default()
        });
        let stream = futures_util::stream::iter(std::iter::once(header).chain(chunks));
        self.client()
            .upload_track(Request::new(stream))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn upload_album(&self, upload: api::AlbumUpload) -> Result<(), ApiError> {
        let total: usize = upload.files.iter().map(|file| file.content.len()).sum();
        if upload.files.iter().any(|file| file.content.is_empty())
            || total == 0
            || total > api::MAX_MUSIC_UPLOAD_BYTES
        {
            return Err(ApiError::invalid_input(
                "an album must be between 1 byte and 500 MiB",
            ));
        }
        let header = proto::AlbumUploadChunk {
            source_id: upload.source_id,
            title: upload.title,
            artist: upload.artist,
            total_bytes: total as u64,
            ..Default::default()
        };
        let files = AlbumChunks {
            files: upload.files.into_iter(),
            content: Vec::new().into_iter(),
        };
        let stream = futures_util::stream::iter(std::iter::once(header).chain(files));
        self.client()
            .upload_album(Request::new(stream))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn upload_targets(&self, id: String) -> Result<api::UploadTargets, ApiError> {
        let targets = self
            .client()
            .get_upload_targets(Request::new(proto::SourceId { id }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(api::UploadTargets {
            albums: targets
                .albums
                .into_iter()
                .map(|album| api::UploadAlbum {
                    id: album.id,
                    title: album.title,
                    artist: album.artist,
                })
                .collect(),
            new_albums: targets.new_albums,
        })
    }

    async fn sources(&self) -> Result<Vec<api::SourceInfo>, ApiError> {
        let list = self
            .client()
            .get_sources(Request::new(proto::GetSourcesRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .sources
            .iter()
            .map(convert::source_info_from_proto)
            .collect())
    }

    async fn services(&self) -> Result<Vec<api::ServiceInfo>, ApiError> {
        let list = self
            .client()
            .get_services(Request::new(proto::GetServicesRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .services
            .iter()
            .map(convert::service_info_from_proto)
            .collect())
    }

    async fn check_source_draft(
        &self,
        draft: api::SourceDraft,
    ) -> Result<api::DraftCheck, ApiError> {
        let check = self
            .client()
            .check_source_draft(Request::new(convert::source_draft_to_proto(&draft)))
            .await
            .map_err(wire_error)?;
        Ok(convert::draft_check_from_proto(check.get_ref()))
    }

    async fn probe_source_draft(
        &self,
        draft: api::SourceDraft,
    ) -> Result<api::DraftProbe, ApiError> {
        let probe = self
            .client()
            .probe_source_draft(Request::new(convert::source_draft_to_proto(&draft)))
            .await
            .map_err(wire_error)?;
        Ok(convert::draft_probe_from_proto(probe.get_ref()))
    }

    async fn set_source_settings(
        &self,
        id: String,
        values: Vec<api::FieldValue>,
    ) -> Result<api::SourceInfo, ApiError> {
        let info = self
            .client()
            .set_source_settings(Request::new(proto::SetSourceSettingsRequest {
                id,
                values: values.iter().map(convert::field_value_to_proto).collect(),
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::source_info_from_proto(info.get_ref()))
    }

    async fn switch_source(&self, id: String) -> Result<api::SourceInfo, ApiError> {
        let info = self
            .client()
            .select_source(Request::new(proto::SourceId { id }))
            .await
            .map_err(wire_error)?;
        Ok(convert::source_info_from_proto(info.get_ref()))
    }

    async fn upsert_source(&self, draft: api::SourceDraft) -> Result<api::SourceInfo, ApiError> {
        let info = self
            .client()
            .upsert_source(Request::new(convert::source_draft_to_proto(&draft)))
            .await
            .map_err(wire_error)?;
        Ok(convert::source_info_from_proto(info.get_ref()))
    }

    async fn delete_source(&self, id: String) -> Result<(), ApiError> {
        self.client()
            .delete_source(Request::new(proto::SourceId { id }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn provision_credentials(
        &self,
        provision: api::CredentialProvision,
    ) -> Result<api::SourceInfo, ApiError> {
        let info = self
            .client()
            .provision_credentials(Request::new(convert::credential_provision_to_proto(
                &provision,
            )))
            .await
            .map_err(wire_error)?;
        Ok(convert::source_info_from_proto(info.get_ref()))
    }

    async fn login_source(
        &self,
        request: api::SourceLoginRequest,
    ) -> Result<api::SourceInfo, ApiError> {
        let info = self
            .client()
            .login_source(Request::new(proto::SourceLoginRequest {
                server_id: request.server_id,
                username: request.username,
                password: request.password,
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::source_info_from_proto(info.get_ref()))
    }

    async fn clear_credentials(&self, id: String) -> Result<(), ApiError> {
        self.client()
            .clear_credentials(Request::new(proto::SourceId { id }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn authenticate_source(&self, id: String) -> Result<api::SourceInfo, ApiError> {
        let info = self
            .client()
            .authenticate_source(Request::new(proto::SourceId { id }))
            .await
            .map_err(wire_error)?;
        Ok(convert::source_info_from_proto(info.get_ref()))
    }

    async fn browser_sessions(
        &self,
        service: String,
    ) -> Result<Vec<api::BrowserSession>, ApiError> {
        let list = self
            .client()
            .get_browser_sessions(Request::new(proto::GetBrowserSessionsRequest { service }))
            .await
            .map_err(wire_error)?;
        Ok(list
            .into_inner()
            .sessions
            .into_iter()
            .map(|session| api::BrowserSession {
                id: session.id,
                browser: session.browser,
                profile: session.profile,
                account: session.account,
            })
            .collect())
    }

    async fn import_browser_session(
        &self,
        id: String,
        session: String,
    ) -> Result<api::SourceInfo, ApiError> {
        let info = self
            .client()
            .import_browser_session(Request::new(proto::ImportBrowserSessionRequest {
                id,
                session,
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::source_info_from_proto(info.get_ref()))
    }

    async fn browse_source(
        &self,
        id: String,
        path: String,
    ) -> Result<Vec<api::SourceFolderEntry>, ApiError> {
        let list = self
            .client()
            .browse_source(Request::new(proto::BrowseSourceRequest { id, path }))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .entries
            .iter()
            .map(|entry| api::SourceFolderEntry {
                path: entry.path.clone(),
                name: entry.name.clone(),
            })
            .collect())
    }

    async fn validate_source(&self, id: String) -> Result<api::SourceState, ApiError> {
        let state = self
            .client()
            .validate_source(Request::new(proto::SourceId { id }))
            .await
            .map_err(wire_error)?;
        Ok(convert::source_state_from_proto(state.get_ref().state))
    }

    async fn network_status(&self) -> Result<api::NetworkStatus, ApiError> {
        let status = self
            .client()
            .get_network_status(Request::new(proto::GetNetworkStatusRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::network_status_from_proto(status.get_ref()))
    }

    async fn set_offline(&self, offline: bool) -> Result<api::NetworkStatus, ApiError> {
        let status = self
            .client()
            .set_offline(Request::new(proto::SetOfflineRequest { offline }))
            .await
            .map_err(wire_error)?;
        Ok(convert::network_status_from_proto(status.get_ref()))
    }

    async fn accounts(&self, id: String) -> Result<Vec<api::SourceAccount>, ApiError> {
        let list = self
            .client()
            .get_source_accounts(Request::new(proto::SourceId { id }))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .accounts
            .iter()
            .map(convert::source_account_from_proto)
            .collect())
    }

    async fn switch_account(
        &self,
        id: String,
        account: Option<String>,
    ) -> Result<api::SourceInfo, ApiError> {
        let info = self
            .client()
            .switch_source_account(Request::new(proto::SwitchSourceAccountRequest {
                id,
                account,
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::source_info_from_proto(info.get_ref()))
    }

    async fn test_source_connection(
        &self,
        id: String,
    ) -> Result<Vec<api::ConnectionCheck>, ApiError> {
        let report = self
            .client()
            .test_source_connection(Request::new(proto::SourceId { id }))
            .await
            .map_err(wire_error)?;
        Ok(report
            .get_ref()
            .checks
            .iter()
            .filter_map(convert::connection_check_from_proto)
            .collect())
    }

    async fn can_open_browser(&self) -> Result<bool, ApiError> {
        let access = self
            .client()
            .can_open_browser(Request::new(proto::CanOpenBrowserRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(access.get_ref().available)
    }

    async fn integrations(&self) -> Result<Vec<api::IntegrationInfo>, ApiError> {
        let list = self
            .client()
            .get_integrations(Request::new(proto::GetIntegrationsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .integrations
            .iter()
            .map(convert::integration_info_from_proto)
            .collect())
    }

    async fn set_integration_settings(
        &self,
        id: String,
        values: Vec<api::FieldValue>,
    ) -> Result<api::IntegrationInfo, ApiError> {
        let info = self
            .client()
            .set_integration_settings(Request::new(proto::SetIntegrationSettingsRequest {
                id,
                values: values.iter().map(convert::field_value_to_proto).collect(),
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::integration_info_from_proto(info.get_ref()))
    }

    async fn clear_integration(&self, id: String) -> Result<(), ApiError> {
        self.client()
            .clear_integration(Request::new(proto::IntegrationId { id }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn integration_panels(&self) -> Result<Vec<api::IntegrationPanel>, ApiError> {
        let list = self
            .client()
            .get_integration_panels(Request::new(proto::GetIntegrationPanelsRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .panels
            .iter()
            .map(convert::integration_panel_from_proto)
            .collect())
    }

    async fn act_on_integration(
        &self,
        id: String,
        section: String,
        control: String,
        value: f32,
        text: String,
    ) -> Result<(), ApiError> {
        self.client()
            .act_on_integration(Request::new(proto::ActOnIntegrationRequest {
                id,
                section,
                control,
                value,
                text,
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn authenticate_integration(&self, id: String) -> Result<api::IntegrationInfo, ApiError> {
        let info = self
            .client()
            .authenticate_integration(Request::new(proto::IntegrationId { id }))
            .await
            .map_err(wire_error)?;
        Ok(convert::integration_info_from_proto(info.get_ref()))
    }

    async fn browser_profiles(&self) -> Result<Vec<api::BrowserProfile>, ApiError> {
        let list = self
            .client()
            .get_browser_profiles(Request::new(proto::GetBrowserProfilesRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .profiles
            .iter()
            .map(convert::browser_profile_from_proto)
            .collect())
    }

    async fn connect_integration_from_browser(
        &self,
        id: String,
        profile: String,
    ) -> Result<api::IntegrationInfo, ApiError> {
        let info = self
            .client()
            .connect_integration_from_browser(Request::new(
                proto::ConnectIntegrationFromBrowserRequest { id, profile },
            ))
            .await
            .map_err(wire_error)?;
        Ok(convert::integration_info_from_proto(info.get_ref()))
    }
}

#[async_trait::async_trait]
impl api::HubApi for GrpcApi {
    async fn hub_status(&self) -> Result<api::HubStatus, ApiError> {
        let status = self
            .client()
            .get_hub_status(Request::new(proto::GetHubStatusRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(convert::hub_status_from_proto(status.get_ref()))
    }

    async fn hub_register(
        &self,
        email: String,
        password: String,
        display_name: String,
    ) -> Result<api::HubAuthResult, ApiError> {
        let result = self
            .client()
            .hub_register(Request::new(proto::HubRegisterRequest {
                email,
                password,
                display_name,
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::hub_auth_result_from_proto(result.get_ref()))
    }

    async fn hub_login(
        &self,
        email: String,
        password: String,
    ) -> Result<api::HubAuthResult, ApiError> {
        let result = self
            .client()
            .hub_login(Request::new(proto::HubLoginRequest { email, password }))
            .await
            .map_err(wire_error)?;
        Ok(convert::hub_auth_result_from_proto(result.get_ref()))
    }

    async fn hub_oauth_login(
        &self,
        provider: api::HubOauthProvider,
    ) -> Result<api::HubAuthResult, ApiError> {
        let result = self
            .client()
            .hub_oauth_login(Request::new(proto::HubOauthLoginRequest {
                provider: convert::hub_oauth_provider_to_proto(provider) as i32,
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::hub_auth_result_from_proto(result.get_ref()))
    }

    async fn hub_begin_oauth(
        &self,
        provider: api::HubOauthProvider,
        redirect_uri: String,
        code_challenge: String,
    ) -> Result<api::HubOauthStart, ApiError> {
        let start = self
            .client()
            .hub_begin_oauth(Request::new(proto::HubBeginOauthRequest {
                provider: convert::hub_oauth_provider_to_proto(provider) as i32,
                redirect_uri,
                code_challenge,
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::hub_oauth_start_from_proto(start.get_ref()))
    }

    async fn hub_complete_oauth(
        &self,
        request: api::HubOauthCompleteRequest,
    ) -> Result<api::HubAuthResult, ApiError> {
        let result = self
            .client()
            .hub_complete_oauth(Request::new(convert::hub_oauth_complete_to_proto(&request)))
            .await
            .map_err(wire_error)?;
        Ok(convert::hub_auth_result_from_proto(result.get_ref()))
    }

    async fn hub_begin_passkey_registration(
        &self,
        passkey_name: String,
    ) -> Result<api::HubPasskeyChallenge, ApiError> {
        let challenge = self
            .client()
            .hub_begin_passkey_registration(Request::new(
                proto::HubBeginPasskeyRegistrationRequest { passkey_name },
            ))
            .await
            .map_err(wire_error)?;
        Ok(convert::hub_passkey_challenge_from_proto(
            challenge.get_ref(),
        ))
    }

    async fn hub_finish_passkey_registration(
        &self,
        challenge_id: String,
        passkey_name: String,
        credential_json: String,
    ) -> Result<api::HubPasskeyInfo, ApiError> {
        let info = self
            .client()
            .hub_finish_passkey_registration(Request::new(
                proto::HubFinishPasskeyRegistrationRequest {
                    challenge_id,
                    passkey_name,
                    credential_json,
                },
            ))
            .await
            .map_err(wire_error)?;
        Ok(convert::hub_passkey_info_from_proto(info.get_ref()))
    }

    async fn hub_begin_passkey_login(
        &self,
        email: Option<String>,
    ) -> Result<api::HubPasskeyChallenge, ApiError> {
        let challenge = self
            .client()
            .hub_begin_passkey_login(Request::new(proto::HubBeginPasskeyLoginRequest { email }))
            .await
            .map_err(wire_error)?;
        Ok(convert::hub_passkey_challenge_from_proto(
            challenge.get_ref(),
        ))
    }

    async fn hub_finish_passkey_login(
        &self,
        challenge_id: String,
        credential_json: String,
    ) -> Result<api::HubAuthResult, ApiError> {
        let result = self
            .client()
            .hub_finish_passkey_login(Request::new(proto::HubFinishPasskeyLoginRequest {
                challenge_id,
                credential_json,
            }))
            .await
            .map_err(wire_error)?;
        Ok(convert::hub_auth_result_from_proto(result.get_ref()))
    }

    async fn hub_list_passkeys(&self) -> Result<Vec<api::HubPasskeyInfo>, ApiError> {
        let list = self
            .client()
            .hub_list_passkeys(Request::new(proto::HubListPasskeysRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .passkeys
            .iter()
            .map(convert::hub_passkey_info_from_proto)
            .collect())
    }

    async fn hub_delete_passkey(&self, passkey_id: String) -> Result<(), ApiError> {
        self.client()
            .hub_delete_passkey(Request::new(proto::HubDeletePasskeyRequest { passkey_id }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn hub_logout(&self, expected_user_id: Option<String>) -> Result<(), ApiError> {
        self.client()
            .hub_logout(Request::new(proto::HubLogoutRequest {
                user_id: expected_user_id.unwrap_or_default(),
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn hub_list_devices(&self) -> Result<Vec<api::HubDeviceInfo>, ApiError> {
        let list = self
            .client()
            .hub_list_devices(Request::new(proto::HubListDevicesRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(list
            .get_ref()
            .devices
            .iter()
            .map(convert::hub_device_info_from_proto)
            .collect())
    }

    async fn hub_revoke_device(&self, device_id: String) -> Result<(), ApiError> {
        self.client()
            .hub_revoke_device(Request::new(proto::HubRevokeDeviceRequest { device_id }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn jam_status(&self) -> Result<api::JamStatus, ApiError> {
        let resp = self
            .client()
            .get_jam_status(Request::new(proto::GetJamStatusRequest {}))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(convert::jam_status_from_proto(&resp))
    }

    async fn jam_create(
        &self,
        name: String,
        policy: api::JamControlPolicy,
        seed_current_queue: bool,
    ) -> Result<api::JamRoomState, ApiError> {
        let resp = self
            .client()
            .jam_create(Request::new(proto::JamCreateRequest {
                name,
                policy: convert::jam_policy_to_proto(policy) as i32,
                seed_current_queue,
            }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(convert::jam_room_from_proto(&resp))
    }

    async fn jam_join(&self, invite_code: String) -> Result<api::JamRoomState, ApiError> {
        let resp = self
            .client()
            .jam_join(Request::new(proto::JamJoinRequest { invite_code }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(convert::jam_room_from_proto(&resp))
    }

    async fn jam_leave(&self) -> Result<(), ApiError> {
        self.client()
            .jam_leave(Request::new(proto::JamLeaveRequest {}))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn jam_set_playback(
        &self,
        current_index: u32,
        playing: bool,
        position_ms: u64,
    ) -> Result<(), ApiError> {
        self.client()
            .jam_set_playback(Request::new(proto::JamSetPlaybackRequest {
                current_index,
                playing,
                position_ms,
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn jam_enqueue(&self, track_keys: Vec<String>, play_next: bool) -> Result<(), ApiError> {
        self.client()
            .jam_enqueue(Request::new(proto::JamEnqueueRequest {
                track_keys,
                play_next,
            }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn jam_remove_track(&self, entry_id: String) -> Result<(), ApiError> {
        self.client()
            .jam_remove_track(Request::new(proto::JamRemoveTrackRequest { entry_id }))
            .await
            .map_err(wire_error)?;
        Ok(())
    }

    async fn hub_sync_status(&self) -> Result<api::HubSyncStatus, ApiError> {
        let resp = self
            .client()
            .get_hub_sync_status(Request::new(proto::GetHubSyncStatusRequest {}))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(convert::hub_sync_status_from_proto(&resp))
    }

    async fn hub_sync_now(&self) -> Result<api::HubSyncStatus, ApiError> {
        let resp = self
            .client()
            .hub_sync_now(Request::new(proto::HubSyncNowRequest {}))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(convert::hub_sync_status_from_proto(&resp))
    }

    async fn hub_account_key_status(&self) -> Result<api::HubAccountKeyStatus, ApiError> {
        let resp = self
            .client()
            .get_hub_account_key_status(Request::new(proto::GetHubAccountKeyStatusRequest {}))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(convert::hub_account_key_status_from_proto(&resp))
    }

    async fn hub_create_account_key(&self) -> Result<api::HubAccountKeyStatus, ApiError> {
        let resp = self
            .client()
            .create_hub_account_key(Request::new(proto::CreateHubAccountKeyRequest {}))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(convert::hub_account_key_status_from_proto(&resp))
    }

    async fn hub_import_account_key(
        &self,
        code: String,
        replace: bool,
    ) -> Result<api::HubAccountKeyStatus, ApiError> {
        let resp = self
            .client()
            .import_hub_account_key(Request::new(proto::ImportHubAccountKeyRequest {
                recovery_code: code,
                replace,
            }))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(convert::hub_account_key_status_from_proto(&resp))
    }

    async fn hub_export_account_key(&self) -> Result<String, ApiError> {
        let resp = self
            .client()
            .export_hub_account_key(Request::new(proto::ExportHubAccountKeyRequest {}))
            .await
            .map_err(wire_error)?
            .into_inner();
        Ok(resp.recovery_code)
    }
}
