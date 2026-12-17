//! The tonic shell over a running session: the gRPC wire.
//!
//! Reads and mutations are unary RPCs. Event delivery is a live server-streaming
//! broadcast with a `Resync` greeting (no replay backlog), so the wire follows
//! gRPC's native request/response and streaming semantics instead of simulating
//! an HTTP request/response protocol inside a bidirectional stream.
//! The reflection services are registered so `grpcurl` can list the schema,
//! which is public in the repository anyway.

use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use api::{ApiError, ApiEvent, KopuzApi};
use futures_util::Stream;
use proto::convert;
use proto::kopuz_server::{Kopuz, KopuzServer};
use tokio::sync::broadcast;
use tonic::{Request, Response, Status};

use daemon::SessionHandle;

/// How many apps hold an event subscription right now; `kopuzctl` calls never subscribe, so they never count.
#[derive(Clone, Default)]
pub struct Clients(Arc<std::sync::atomic::AtomicUsize>);

impl Clients {
    pub fn count(&self) -> usize {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn join(&self) -> ClientGuard {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        ClientGuard(self.clone())
    }
}

/// One subscriber, counted for as long as its stream is alive.
struct ClientGuard(Clients);

impl Drop for ClientGuard {
    fn drop(&mut self) {
        self.0.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

pub struct GrpcState {
    pub api: Arc<dyn KopuzApi>,
    /// Entity-addressed artwork; `None` makes GetArtwork answer unsupported.
    pub artwork: Option<Arc<daemon::ArtworkService>>,
    pub session: SessionHandle,
    pub started: Instant,
    pub clients: Clients,
    /// `None` makes the update RPCs answer unsupported.
    pub updater: Option<Arc<crate::updates::Updater>>,
}

pub struct KopuzGrpc(Arc<GrpcState>);

mod rpc_hub;
mod rpc_library;
mod rpc_misc;
mod rpc_player;
mod rpc_playlists;
mod rpc_plugins;
mod rpc_sources;

fn no_updater() -> Status {
    failed(ApiError::unsupported("updates"))
}

fn failed(error: ApiError) -> Status {
    proto::status::to_status(error)
}

/// Installing runs code someone else wrote, so it is left to the owner of
/// the socket or pipe; `--listen` carries no credentials to say who asked.
fn over_tcp<T>(request: &Request<T>) -> bool {
    request.remote_addr().is_some()
}

fn not_from_here() -> Status {
    failed(ApiError::unsupported(
        "plugins are installed and removed only from this computer",
    ))
}

const ARTWORK_CHUNK: usize = 256 * 1024;

type ServerStream<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send + 'static>>;

fn event_message(event: &ApiEvent) -> proto::EventEnvelope {
    proto::EventEnvelope {
        event: Some(convert::event_to_proto(event)),
    }
}

fn resync_message() -> proto::EventEnvelope {
    event_message(&ApiEvent::Resync)
}

impl KopuzGrpc {
    fn updater(&self) -> Option<&Arc<crate::updates::Updater>> {
        self.0.updater.as_ref()
    }

    #[allow(clippy::result_large_err)]
    async fn player_mutation(
        &self,
        command: api::PlayerCommand,
    ) -> Result<Response<proto::MutationResult>, Status> {
        let ack = self.0.api.player_command(command).await.map_err(failed)?;
        Ok(Response::new(proto::MutationResult { rev: ack.rev }))
    }

    #[allow(clippy::result_large_err)]
    async fn uploads_to(&self, source_id: &str) -> Result<(), Status> {
        let source = self
            .0
            .api
            .sources()
            .await
            .map_err(failed)?
            .into_iter()
            .find(|source| source.id == source_id)
            .ok_or_else(|| Status::not_found("no such source"))?;
        match source.capabilities.uploads {
            true => Ok(()),
            false => Err(Status::unimplemented(
                "this source does not support music uploads",
            )),
        }
    }
}

#[allow(clippy::result_large_err)]
async fn next_upload_message<T>(stream: &mut tonic::Streaming<T>) -> Result<Option<T>, Status> {
    tokio::time::timeout(std::time::Duration::from_secs(30), stream.message())
        .await
        .map_err(|_| Status::deadline_exceeded("upload timed out"))?
}

/// What an album stream may name: without these, tiny files with huge names add up unseen by the size cap.
const MAX_ALBUM_FILES: usize = 1000;
const MAX_UPLOAD_FILENAME_BYTES: usize = 1024;

/// One upload is buffered at a time, so several cannot add up in memory.
#[allow(clippy::result_large_err)]
async fn upload_buffer() -> Result<tokio::sync::SemaphorePermit<'static>, Status> {
    static BUFFERING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    BUFFERING
        .acquire()
        .await
        .map_err(|_| Status::unavailable("uploads have stopped"))
}

/// The live broadcast, nothing else. A subscriber that falls behind is
/// told to resync; there is no backlog to replay, because a peer that lost
/// this stream lost the process that owns it.
struct EventSubscription {
    /// Sent before anything else, so a subscriber knows the stream is live.
    greeting: Option<proto::EventEnvelope>,
    live: broadcast::Receiver<ApiEvent>,
    _client: ClientGuard,
}

impl EventSubscription {
    async fn next(mut self) -> Option<(Result<proto::EventEnvelope, Status>, Self)> {
        if let Some(greeting) = self.greeting.take() {
            return Some((Ok(greeting), self));
        }
        match self.live.recv().await {
            Ok(event) => Some((Ok(event_message(&event)), self)),
            Err(broadcast::error::RecvError::Lagged(_)) => Some((Ok(resync_message()), self)),
            Err(broadcast::error::RecvError::Closed) => None,
        }
    }
}

#[tonic::async_trait]
impl Kopuz for KopuzGrpc {
    type SubscribeStream = ServerStream<proto::EventEnvelope>;
    type GetArtworkStream = ServerStream<proto::ArtworkChunk>;

    async fn subscribe(
        &self,
        _request: Request<proto::SubscribeRequest>,
    ) -> Result<Response<Self::SubscribeStream>, Status> {
        self.rpc_subscribe(_request).await
    }

    async fn play(
        &self,
        _request: Request<proto::PlayRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_play(_request).await
    }

    async fn pause(
        &self,
        _request: Request<proto::PauseRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_pause(_request).await
    }

    async fn toggle(
        &self,
        _request: Request<proto::ToggleRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_toggle(_request).await
    }

    async fn next(
        &self,
        _request: Request<proto::NextRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_next(_request).await
    }

    async fn previous(
        &self,
        _request: Request<proto::PreviousRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_previous(_request).await
    }

    async fn stop(
        &self,
        _request: Request<proto::StopRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_stop(_request).await
    }

    async fn seek(
        &self,
        request: Request<proto::Seek>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_seek(request).await
    }

    async fn set_volume(
        &self,
        request: Request<proto::SetVolume>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_set_volume(request).await
    }

    async fn set_speed(
        &self,
        request: Request<proto::SetSpeed>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_set_speed(request).await
    }

    async fn set_muted(
        &self,
        request: Request<proto::SetMuted>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_set_muted(request).await
    }

    async fn set_mode(
        &self,
        request: Request<proto::SetMode>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_set_mode(request).await
    }

    async fn set_version(
        &self,
        request: Request<proto::SetVersion>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_set_version(request).await
    }

    async fn get_status(
        &self,
        _request: Request<proto::GetStatusRequest>,
    ) -> Result<Response<proto::DaemonStatus>, Status> {
        self.rpc_get_status(_request).await
    }

    async fn get_update_status(
        &self,
        _request: Request<proto::GetUpdateStatusRequest>,
    ) -> Result<Response<proto::UpdateStatus>, Status> {
        self.rpc_get_update_status(_request).await
    }

    async fn check_for_update(
        &self,
        _request: Request<proto::CheckForUpdateRequest>,
    ) -> Result<Response<proto::UpdateStatus>, Status> {
        self.rpc_check_for_update(_request).await
    }

    async fn install_update(
        &self,
        request: Request<proto::InstallUpdateRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_install_update(request).await
    }

    async fn get_player_state(
        &self,
        _request: Request<proto::GetPlayerStateRequest>,
    ) -> Result<Response<proto::PlayerState>, Status> {
        self.rpc_get_player_state(_request).await
    }

    async fn get_queue(
        &self,
        request: Request<proto::Page>,
    ) -> Result<Response<proto::QueueWindow>, Status> {
        self.rpc_get_queue(request).await
    }

    async fn get_queue_snapshot(
        &self,
        _request: Request<proto::GetQueueSnapshotRequest>,
    ) -> Result<Response<proto::QueueSnapshot>, Status> {
        self.rpc_get_queue_snapshot(_request).await
    }

    async fn get_tracks(
        &self,
        request: Request<proto::TracksRequest>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        self.rpc_get_tracks(request).await
    }

    async fn get_folder_tracks(
        &self,
        request: Request<proto::FolderRequest>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        self.rpc_get_folder_tracks(request).await
    }

    async fn get_tracks_by_keys(
        &self,
        request: Request<proto::TracksByKeysRequest>,
    ) -> Result<Response<proto::TrackList>, Status> {
        self.rpc_get_tracks_by_keys(request).await
    }

    async fn get_albums(
        &self,
        request: Request<proto::AlbumsRequest>,
    ) -> Result<Response<proto::AlbumPage>, Status> {
        self.rpc_get_albums(request).await
    }

    async fn get_recently_added_albums(
        &self,
        request: Request<proto::Page>,
    ) -> Result<Response<proto::AlbumPage>, Status> {
        self.rpc_get_recently_added_albums(request).await
    }

    async fn get_album(
        &self,
        request: Request<proto::AlbumRef>,
    ) -> Result<Response<proto::AlbumResponse>, Status> {
        self.rpc_get_album(request).await
    }

    async fn get_album_tracks(
        &self,
        request: Request<proto::AlbumTracksRequest>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        self.rpc_get_album_tracks(request).await
    }

    async fn get_artists(
        &self,
        request: Request<proto::ArtistsRequest>,
    ) -> Result<Response<proto::ArtistPage>, Status> {
        self.rpc_get_artists(request).await
    }

    async fn get_album_letters(
        &self,
        request: Request<proto::AlbumQuery>,
    ) -> Result<Response<proto::LetterIndex>, Status> {
        self.rpc_get_album_letters(request).await
    }

    async fn get_artist_letters(
        &self,
        request: Request<proto::ArtistQuery>,
    ) -> Result<Response<proto::LetterIndex>, Status> {
        self.rpc_get_artist_letters(request).await
    }

    async fn get_artist_tracks(
        &self,
        request: Request<proto::ArtistTracksRequest>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        self.rpc_get_artist_tracks(request).await
    }

    async fn get_artist(
        &self,
        request: Request<proto::ArtistRequest>,
    ) -> Result<Response<proto::ArtistDetail>, Status> {
        self.rpc_get_artist(request).await
    }

    async fn get_artist_info(
        &self,
        request: Request<proto::ArtistRequest>,
    ) -> Result<Response<proto::ArtistInfoResponse>, Status> {
        self.rpc_get_artist_info(request).await
    }

    async fn get_artist_sample_tracks(
        &self,
        request: Request<proto::Page>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        self.rpc_get_artist_sample_tracks(request).await
    }

    async fn get_genres(
        &self,
        _request: Request<proto::GetGenresRequest>,
    ) -> Result<Response<proto::GenreList>, Status> {
        self.rpc_get_genres(_request).await
    }

    async fn get_top_genre(
        &self,
        _request: Request<proto::GetTopGenreRequest>,
    ) -> Result<Response<proto::TopGenreResponse>, Status> {
        self.rpc_get_top_genre(_request).await
    }

    async fn get_genre_tracks(
        &self,
        request: Request<proto::GenreTracksRequest>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        self.rpc_get_genre_tracks(request).await
    }

    async fn get_recent_tracks(
        &self,
        request: Request<proto::Page>,
    ) -> Result<Response<proto::TrackPage>, Status> {
        self.rpc_get_recent_tracks(request).await
    }

    async fn search(
        &self,
        request: Request<proto::SearchRequest>,
    ) -> Result<Response<proto::SearchResults>, Status> {
        self.rpc_search(request).await
    }

    async fn get_search_suggestions(
        &self,
        request: Request<proto::SearchSuggestionsRequest>,
    ) -> Result<Response<proto::SearchSuggestions>, Status> {
        self.rpc_get_search_suggestions(request).await
    }

    async fn get_sponsor_segments(
        &self,
        request: Request<proto::TrackRef>,
    ) -> Result<Response<proto::SponsorSegments>, Status> {
        self.rpc_get_sponsor_segments(request).await
    }

    async fn get_track_web_url(
        &self,
        request: Request<proto::TrackWebUrlRequest>,
    ) -> Result<Response<proto::WebUrl>, Status> {
        self.rpc_get_track_web_url(request).await
    }

    async fn get_album_web_url(
        &self,
        request: Request<proto::AlbumWebUrlRequest>,
    ) -> Result<Response<proto::WebUrl>, Status> {
        self.rpc_get_album_web_url(request).await
    }

    async fn get_catalog(
        &self,
        request: Request<proto::CatalogRequest>,
    ) -> Result<Response<proto::CatalogPage>, Status> {
        self.rpc_get_catalog(request).await
    }

    async fn get_catalog_detail(
        &self,
        request: Request<proto::CatalogDetailRequest>,
    ) -> Result<Response<proto::CatalogDetail>, Status> {
        self.rpc_get_catalog_detail(request).await
    }

    async fn get_for_you(
        &self,
        _request: Request<proto::GetForYouRequest>,
    ) -> Result<Response<proto::ForYou>, Status> {
        self.rpc_get_for_you(_request).await
    }

    async fn refresh_for_you(
        &self,
        _request: Request<proto::RefreshForYouRequest>,
    ) -> Result<Response<proto::ForYou>, Status> {
        self.rpc_refresh_for_you(_request).await
    }

    async fn get_discover_rows(
        &self,
        _request: Request<proto::GetDiscoverRowsRequest>,
    ) -> Result<Response<proto::DiscoverRows>, Status> {
        self.rpc_get_discover_rows(_request).await
    }

    async fn refresh_discover_rows(
        &self,
        _request: Request<proto::RefreshDiscoverRowsRequest>,
    ) -> Result<Response<proto::DiscoverRows>, Status> {
        self.rpc_refresh_discover_rows(_request).await
    }

    async fn get_radio_stations(
        &self,
        _request: Request<proto::GetRadioStationsRequest>,
    ) -> Result<Response<proto::RadioStationList>, Status> {
        self.rpc_get_radio_stations(_request).await
    }

    async fn search_radio(
        &self,
        request: Request<proto::SearchRadioRequest>,
    ) -> Result<Response<proto::RadioStationList>, Status> {
        self.rpc_search_radio(request).await
    }

    async fn pin_radio_station(
        &self,
        request: Request<proto::PinRadioStationRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_pin_radio_station(request).await
    }

    async fn validate_radio_registry(
        &self,
        request: Request<proto::ValidateRadioRegistryRequest>,
    ) -> Result<Response<proto::RadioRegistryInfo>, Status> {
        self.rpc_validate_radio_registry(request).await
    }

    async fn update_track_metadata(
        &self,
        request: Request<proto::TrackMetadataPatch>,
    ) -> Result<Response<proto::TrackInfo>, Status> {
        self.rpc_update_track_metadata(request).await
    }

    async fn delete_tracks(
        &self,
        request: Request<proto::DeleteTracksRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_delete_tracks(request).await
    }

    async fn delete_album(
        &self,
        request: Request<proto::DeleteAlbumRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_delete_album(request).await
    }

    async fn upload_artwork(
        &self,
        request: Request<proto::ArtworkUpload>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_upload_artwork(request).await
    }

    async fn remove_artwork(
        &self,
        request: Request<proto::ArtworkTarget>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_remove_artwork(request).await
    }

    async fn refresh_artist_artwork(
        &self,
        request: Request<proto::RefreshArtistArtworkRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_refresh_artist_artwork(request).await
    }

    async fn get_playlists(
        &self,
        _request: Request<proto::GetPlaylistsRequest>,
    ) -> Result<Response<proto::PlaylistCatalog>, Status> {
        self.rpc_get_playlists(_request).await
    }

    async fn create_playlist(
        &self,
        request: Request<proto::CreatePlaylistRequest>,
    ) -> Result<Response<proto::PlaylistId>, Status> {
        self.rpc_create_playlist(request).await
    }

    async fn import_external_playlist(
        &self,
        request: Request<proto::ImportExternalPlaylistRequest>,
    ) -> Result<Response<proto::PlaylistImport>, Status> {
        self.rpc_import_external_playlist(request).await
    }

    async fn import_playlist(
        &self,
        request: Request<proto::ImportPlaylistRequest>,
    ) -> Result<Response<proto::PlaylistImport>, Status> {
        self.rpc_import_playlist(request).await
    }

    async fn rename_playlist(
        &self,
        request: Request<proto::RenamePlaylistRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_rename_playlist(request).await
    }

    async fn delete_playlist(
        &self,
        request: Request<proto::PlaylistId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_delete_playlist(request).await
    }

    async fn add_playlist_tracks(
        &self,
        request: Request<proto::AddPlaylistTracksRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_add_playlist_tracks(request).await
    }

    async fn remove_playlist_track(
        &self,
        request: Request<proto::RemovePlaylistTrackRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_remove_playlist_track(request).await
    }

    async fn reorder_playlist(
        &self,
        request: Request<proto::ReorderPlaylistRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_reorder_playlist(request).await
    }

    async fn refresh_playlist(
        &self,
        request: Request<proto::PlaylistId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_refresh_playlist(request).await
    }

    async fn create_playlist_folder(
        &self,
        request: Request<proto::CreatePlaylistFolderRequest>,
    ) -> Result<Response<proto::PlaylistFolderId>, Status> {
        self.rpc_create_playlist_folder(request).await
    }

    async fn rename_playlist_folder(
        &self,
        request: Request<proto::RenamePlaylistFolderRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_rename_playlist_folder(request).await
    }

    async fn delete_playlist_folder(
        &self,
        request: Request<proto::PlaylistFolderId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_delete_playlist_folder(request).await
    }

    async fn move_playlist(
        &self,
        request: Request<proto::MovePlaylistRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_move_playlist(request).await
    }

    async fn get_similar_artists(
        &self,
        request: Request<proto::SimilarArtistsRequest>,
    ) -> Result<Response<proto::SimilarArtists>, Status> {
        self.rpc_get_similar_artists(request).await
    }

    async fn get_listening_stats(
        &self,
        request: Request<proto::ListeningStatsRequest>,
    ) -> Result<Response<proto::ListeningStats>, Status> {
        self.rpc_get_listening_stats(request).await
    }

    async fn get_stats(
        &self,
        _request: Request<proto::GetStatsRequest>,
    ) -> Result<Response<proto::Stats>, Status> {
        self.rpc_get_stats(_request).await
    }

    async fn get_lyrics(
        &self,
        request: Request<proto::TrackRef>,
    ) -> Result<Response<proto::Lyrics>, Status> {
        self.rpc_get_lyrics(request).await
    }

    async fn get_favorites(
        &self,
        _request: Request<proto::GetFavoritesRequest>,
    ) -> Result<Response<proto::Favorites>, Status> {
        self.rpc_get_favorites(_request).await
    }

    async fn get_jobs(
        &self,
        _request: Request<proto::GetJobsRequest>,
    ) -> Result<Response<proto::JobList>, Status> {
        self.rpc_get_jobs(_request).await
    }

    async fn get_downloads(
        &self,
        _request: Request<proto::GetDownloadsRequest>,
    ) -> Result<Response<proto::DownloadList>, Status> {
        self.rpc_get_downloads(_request).await
    }

    async fn get_config(
        &self,
        _request: Request<proto::GetConfigRequest>,
    ) -> Result<Response<proto::ConfigView>, Status> {
        self.rpc_get_config(_request).await
    }

    async fn set_queue(
        &self,
        request: Request<proto::SetQueueRequest>,
    ) -> Result<Response<proto::SetQueueResult>, Status> {
        self.rpc_set_queue(request).await
    }

    async fn edit_queue(
        &self,
        request: Request<proto::QueueEditRequest>,
    ) -> Result<Response<proto::MutationResult>, Status> {
        self.rpc_edit_queue(request).await
    }

    async fn get_external_devices(
        &self,
        request: Request<proto::ExternalDevicesRequest>,
    ) -> Result<Response<proto::ExternalDeviceList>, Status> {
        self.rpc_get_external_devices(request).await
    }

    async fn get_output_devices(
        &self,
        _request: Request<proto::GetOutputDevicesRequest>,
    ) -> Result<Response<proto::OutputDeviceList>, Status> {
        self.rpc_get_output_devices(_request).await
    }

    async fn open_listen_link(
        &self,
        request: Request<proto::OpenListenLinkRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_open_listen_link(request).await
    }

    async fn select_external_device(
        &self,
        request: Request<proto::SelectExternalDeviceRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_select_external_device(request).await
    }

    async fn set_favorite(
        &self,
        request: Request<proto::FavoriteRequest>,
    ) -> Result<Response<proto::SetFavoriteResponse>, Status> {
        self.rpc_set_favorite(request).await
    }

    async fn set_star_rating(
        &self,
        request: Request<proto::StarRatingRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_set_star_rating(request).await
    }

    async fn dont_recommend(
        &self,
        request: Request<proto::DontRecommendRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_dont_recommend(request).await
    }

    async fn rate(
        &self,
        request: Request<proto::RateRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_rate(request).await
    }

    async fn follow(
        &self,
        request: Request<proto::FollowRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_follow(request).await
    }

    async fn save(
        &self,
        request: Request<proto::SaveRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_save(request).await
    }

    async fn remove_from_history(
        &self,
        request: Request<proto::RemoveFromHistoryRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_remove_from_history(request).await
    }

    async fn start_job(
        &self,
        request: Request<proto::StartJobRequest>,
    ) -> Result<Response<proto::JobRef>, Status> {
        self.rpc_start_job(request).await
    }

    async fn cancel_job(
        &self,
        request: Request<proto::JobId>,
    ) -> Result<Response<proto::CancelJobResponse>, Status> {
        self.rpc_cancel_job(request).await
    }

    async fn rip_audio(
        &self,
        request: Request<proto::RipAudioRequest>,
    ) -> Result<Response<proto::JobRef>, Status> {
        self.rpc_rip_audio(request).await
    }

    async fn start_downloads(
        &self,
        request: Request<proto::DownloadRequest>,
    ) -> Result<Response<proto::JobRef>, Status> {
        self.rpc_start_downloads(request).await
    }

    async fn download_url(
        &self,
        request: Request<proto::DownloadUrlRequest>,
    ) -> Result<Response<proto::JobRef>, Status> {
        self.rpc_download_url(request).await
    }

    async fn search_downloads(
        &self,
        request: Request<proto::SearchDownloadsRequest>,
    ) -> Result<Response<proto::DownloadCandidates>, Status> {
        self.rpc_search_downloads(request).await
    }

    async fn get_download_formats(
        &self,
        _request: Request<proto::GetDownloadFormatsRequest>,
    ) -> Result<Response<proto::DownloadFormats>, Status> {
        self.rpc_get_download_formats(_request).await
    }

    async fn get_artwork_settings(
        &self,
        _request: Request<proto::GetArtworkSettingsRequest>,
    ) -> Result<Response<proto::ArtworkSettings>, Status> {
        self.rpc_get_artwork_settings(_request).await
    }

    async fn set_artwork_settings(
        &self,
        request: Request<proto::SetArtworkSettingsRequest>,
    ) -> Result<Response<proto::ArtworkSettings>, Status> {
        self.rpc_set_artwork_settings(request).await
    }

    async fn get_downloader_settings(
        &self,
        _request: Request<proto::GetDownloaderSettingsRequest>,
    ) -> Result<Response<proto::DownloaderSettings>, Status> {
        self.rpc_get_downloader_settings(_request).await
    }

    async fn set_downloader_settings(
        &self,
        request: Request<proto::SetDownloaderSettingsRequest>,
    ) -> Result<Response<proto::DownloaderSettings>, Status> {
        self.rpc_set_downloader_settings(request).await
    }

    async fn get_downloader_history(
        &self,
        _request: Request<proto::GetDownloaderHistoryRequest>,
    ) -> Result<Response<proto::DownloadHistory>, Status> {
        self.rpc_get_downloader_history(_request).await
    }

    async fn clear_downloader_history(
        &self,
        _request: Request<proto::ClearDownloaderHistoryRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_clear_downloader_history(_request).await
    }

    async fn get_download_statuses(
        &self,
        _request: Request<proto::GetDownloadStatusesRequest>,
    ) -> Result<Response<proto::DownloadStatusList>, Status> {
        self.rpc_get_download_statuses(_request).await
    }

    async fn remove_download(
        &self,
        request: Request<proto::TrackRef>,
    ) -> Result<Response<proto::RemoveDownloadResponse>, Status> {
        self.rpc_remove_download(request).await
    }

    async fn get_offline_cache_status(
        &self,
        _request: Request<proto::GetOfflineCacheStatusRequest>,
    ) -> Result<Response<proto::OfflineCacheStatus>, Status> {
        self.rpc_get_offline_cache_status(_request).await
    }

    async fn clear_offline_cache(
        &self,
        _request: Request<proto::ClearOfflineCacheRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_clear_offline_cache(_request).await
    }

    /// An edit this build cannot read is answered invalid in its place; the readable ones still apply.
    async fn edit_config(
        &self,
        request: Request<proto::EditConfigRequest>,
    ) -> Result<Response<proto::EditReport>, Status> {
        self.rpc_edit_config(request).await
    }

    async fn get_frontend_prefs(
        &self,
        request: Request<proto::GetFrontendPrefsRequest>,
    ) -> Result<Response<proto::FrontendPrefsList>, Status> {
        self.rpc_get_frontend_prefs(request).await
    }

    async fn set_frontend_prefs(
        &self,
        request: Request<proto::SetFrontendPrefsRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_set_frontend_prefs(request).await
    }

    async fn get_plugins(
        &self,
        _request: Request<proto::GetPluginsRequest>,
    ) -> Result<Response<proto::PluginCatalog>, Status> {
        self.rpc_get_plugins(_request).await
    }

    async fn install_plugin(
        &self,
        request: Request<proto::InstallPluginRequest>,
    ) -> Result<Response<proto::PluginInfo>, Status> {
        self.rpc_install_plugin(request).await
    }

    async fn uninstall_plugin(
        &self,
        request: Request<proto::PluginId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_uninstall_plugin(request).await
    }

    async fn get_plugin_actions(
        &self,
        _request: Request<proto::GetPluginActionsRequest>,
    ) -> Result<Response<proto::PluginActionList>, Status> {
        self.rpc_get_plugin_actions(_request).await
    }

    async fn run_plugin_action(
        &self,
        request: Request<proto::RunPluginActionRequest>,
    ) -> Result<Response<proto::PluginActionAnswer>, Status> {
        self.rpc_run_plugin_action(request).await
    }

    async fn get_plugin_panels(
        &self,
        _request: Request<proto::GetPluginPanelsRequest>,
    ) -> Result<Response<proto::PluginPanelList>, Status> {
        self.rpc_get_plugin_panels(_request).await
    }

    async fn get_community_themes(
        &self,
        _request: Request<proto::GetCommunityThemesRequest>,
    ) -> Result<Response<proto::ThemeCatalog>, Status> {
        self.rpc_get_community_themes(_request).await
    }

    async fn submit_community_theme(
        &self,
        request: Request<proto::ThemeSubmission>,
    ) -> Result<Response<proto::CommunityTheme>, Status> {
        self.rpc_submit_community_theme(request).await
    }

    async fn render_plugin_panel(
        &self,
        request: Request<proto::RenderPluginPanelRequest>,
    ) -> Result<Response<proto::PanelBlockList>, Status> {
        self.rpc_render_plugin_panel(request).await
    }

    async fn preview_equalizer(
        &self,
        request: Request<proto::EqualizerSettings>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_preview_equalizer(request).await
    }

    async fn preview_replay_gain(
        &self,
        request: Request<proto::ReplayGainSettings>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_preview_replay_gain(request).await
    }

    #[allow(clippy::result_large_err)]
    async fn get_artwork(
        &self,
        request: Request<proto::ArtworkRequest>,
    ) -> Result<Response<Self::GetArtworkStream>, Status> {
        self.rpc_get_artwork(request).await
    }

    async fn get_video(
        &self,
        request: Request<proto::VideoRequest>,
    ) -> Result<Response<proto::VideoChunk>, Status> {
        self.rpc_get_video(request).await
    }

    async fn get_sources(
        &self,
        _request: Request<proto::GetSourcesRequest>,
    ) -> Result<Response<proto::SourceList>, Status> {
        self.rpc_get_sources(_request).await
    }

    async fn get_services(
        &self,
        _request: Request<proto::GetServicesRequest>,
    ) -> Result<Response<proto::ServiceList>, Status> {
        self.rpc_get_services(_request).await
    }

    async fn select_source(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        self.rpc_select_source(request).await
    }

    async fn set_source_settings(
        &self,
        request: Request<proto::SetSourceSettingsRequest>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        self.rpc_set_source_settings(request).await
    }

    async fn get_storage_quota(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::StorageQuota>, Status> {
        self.rpc_get_storage_quota(request).await
    }

    async fn upload_track(
        &self,
        request: Request<tonic::Streaming<proto::TrackUploadChunk>>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_upload_track(request).await
    }

    async fn upload_album(
        &self,
        request: Request<tonic::Streaming<proto::AlbumUploadChunk>>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_upload_album(request).await
    }

    async fn get_upload_targets(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::UploadTargets>, Status> {
        self.rpc_get_upload_targets(request).await
    }

    async fn check_source_draft(
        &self,
        request: Request<proto::SourceDraft>,
    ) -> Result<Response<proto::DraftCheck>, Status> {
        self.rpc_check_source_draft(request).await
    }

    async fn probe_source_draft(
        &self,
        request: Request<proto::SourceDraft>,
    ) -> Result<Response<proto::DraftProbe>, Status> {
        self.rpc_probe_source_draft(request).await
    }

    async fn upsert_source(
        &self,
        request: Request<proto::SourceDraft>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        self.rpc_upsert_source(request).await
    }

    async fn delete_source(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_delete_source(request).await
    }

    async fn provision_credentials(
        &self,
        request: Request<proto::CredentialProvision>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        self.rpc_provision_credentials(request).await
    }

    async fn login_source(
        &self,
        request: Request<proto::SourceLoginRequest>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        self.rpc_login_source(request).await
    }

    async fn clear_credentials(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_clear_credentials(request).await
    }

    async fn authenticate_source(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        self.rpc_authenticate_source(request).await
    }

    async fn get_browser_sessions(
        &self,
        request: Request<proto::GetBrowserSessionsRequest>,
    ) -> Result<Response<proto::BrowserSessionList>, Status> {
        self.rpc_get_browser_sessions(request).await
    }

    async fn import_browser_session(
        &self,
        request: Request<proto::ImportBrowserSessionRequest>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        self.rpc_import_browser_session(request).await
    }

    async fn browse_source(
        &self,
        request: Request<proto::BrowseSourceRequest>,
    ) -> Result<Response<proto::SourceFolderList>, Status> {
        self.rpc_browse_source(request).await
    }

    async fn validate_source(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::SourceStateResponse>, Status> {
        self.rpc_validate_source(request).await
    }

    async fn get_network_status(
        &self,
        _request: Request<proto::GetNetworkStatusRequest>,
    ) -> Result<Response<proto::NetworkStatus>, Status> {
        self.rpc_get_network_status(_request).await
    }

    async fn set_offline(
        &self,
        request: Request<proto::SetOfflineRequest>,
    ) -> Result<Response<proto::NetworkStatus>, Status> {
        self.rpc_set_offline(request).await
    }

    async fn get_source_accounts(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::SourceAccountList>, Status> {
        self.rpc_get_source_accounts(request).await
    }

    async fn test_source_connection(
        &self,
        request: Request<proto::SourceId>,
    ) -> Result<Response<proto::ConnectionReport>, Status> {
        self.rpc_test_source_connection(request).await
    }

    async fn switch_source_account(
        &self,
        request: Request<proto::SwitchSourceAccountRequest>,
    ) -> Result<Response<proto::SourceInfo>, Status> {
        self.rpc_switch_source_account(request).await
    }

    async fn can_open_browser(
        &self,
        _request: Request<proto::CanOpenBrowserRequest>,
    ) -> Result<Response<proto::BrowserAccess>, Status> {
        self.rpc_can_open_browser(_request).await
    }

    async fn get_integrations(
        &self,
        _request: Request<proto::GetIntegrationsRequest>,
    ) -> Result<Response<proto::IntegrationList>, Status> {
        self.rpc_get_integrations(_request).await
    }

    async fn set_integration_settings(
        &self,
        request: Request<proto::SetIntegrationSettingsRequest>,
    ) -> Result<Response<proto::IntegrationInfo>, Status> {
        self.rpc_set_integration_settings(request).await
    }

    async fn clear_integration(
        &self,
        request: Request<proto::IntegrationId>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_clear_integration(request).await
    }

    async fn get_integration_panels(
        &self,
        _request: Request<proto::GetIntegrationPanelsRequest>,
    ) -> Result<Response<proto::IntegrationPanelList>, Status> {
        self.rpc_get_integration_panels(_request).await
    }

    async fn act_on_integration(
        &self,
        request: Request<proto::ActOnIntegrationRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_act_on_integration(request).await
    }

    async fn authenticate_integration(
        &self,
        request: Request<proto::IntegrationId>,
    ) -> Result<Response<proto::IntegrationInfo>, Status> {
        self.rpc_authenticate_integration(request).await
    }

    async fn get_browser_profiles(
        &self,
        _request: Request<proto::GetBrowserProfilesRequest>,
    ) -> Result<Response<proto::BrowserProfileList>, Status> {
        self.rpc_get_browser_profiles(_request).await
    }

    async fn connect_integration_from_browser(
        &self,
        request: Request<proto::ConnectIntegrationFromBrowserRequest>,
    ) -> Result<Response<proto::IntegrationInfo>, Status> {
        self.rpc_connect_integration_from_browser(request).await
    }

    async fn get_hub_status(
        &self,
        _request: Request<proto::GetHubStatusRequest>,
    ) -> Result<Response<proto::HubStatus>, Status> {
        self.rpc_get_hub_status(_request).await
    }

    async fn hub_register(
        &self,
        request: Request<proto::HubRegisterRequest>,
    ) -> Result<Response<proto::HubAuthResult>, Status> {
        self.rpc_hub_register(request).await
    }

    async fn hub_login(
        &self,
        request: Request<proto::HubLoginRequest>,
    ) -> Result<Response<proto::HubAuthResult>, Status> {
        self.rpc_hub_login(request).await
    }

    async fn hub_oauth_login(
        &self,
        request: Request<proto::HubOauthLoginRequest>,
    ) -> Result<Response<proto::HubAuthResult>, Status> {
        self.rpc_hub_oauth_login(request).await
    }

    async fn hub_begin_oauth(
        &self,
        request: Request<proto::HubBeginOauthRequest>,
    ) -> Result<Response<proto::HubOauthStart>, Status> {
        self.rpc_hub_begin_oauth(request).await
    }

    async fn hub_complete_oauth(
        &self,
        request: Request<proto::HubCompleteOauthRequest>,
    ) -> Result<Response<proto::HubAuthResult>, Status> {
        self.rpc_hub_complete_oauth(request).await
    }

    async fn hub_begin_passkey_registration(
        &self,
        request: Request<proto::HubBeginPasskeyRegistrationRequest>,
    ) -> Result<Response<proto::HubPasskeyChallenge>, Status> {
        self.rpc_hub_begin_passkey_registration(request).await
    }

    async fn hub_finish_passkey_registration(
        &self,
        request: Request<proto::HubFinishPasskeyRegistrationRequest>,
    ) -> Result<Response<proto::HubPasskeyInfo>, Status> {
        self.rpc_hub_finish_passkey_registration(request).await
    }

    async fn hub_begin_passkey_login(
        &self,
        request: Request<proto::HubBeginPasskeyLoginRequest>,
    ) -> Result<Response<proto::HubPasskeyChallenge>, Status> {
        self.rpc_hub_begin_passkey_login(request).await
    }

    async fn hub_finish_passkey_login(
        &self,
        request: Request<proto::HubFinishPasskeyLoginRequest>,
    ) -> Result<Response<proto::HubAuthResult>, Status> {
        self.rpc_hub_finish_passkey_login(request).await
    }

    async fn hub_list_passkeys(
        &self,
        _request: Request<proto::HubListPasskeysRequest>,
    ) -> Result<Response<proto::HubPasskeyList>, Status> {
        self.rpc_hub_list_passkeys(_request).await
    }

    async fn hub_delete_passkey(
        &self,
        request: Request<proto::HubDeletePasskeyRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_hub_delete_passkey(request).await
    }

    async fn hub_logout(
        &self,
        _request: Request<proto::HubLogoutRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_hub_logout(_request).await
    }

    async fn hub_list_devices(
        &self,
        _request: Request<proto::HubListDevicesRequest>,
    ) -> Result<Response<proto::HubDeviceList>, Status> {
        self.rpc_hub_list_devices(_request).await
    }

    async fn hub_revoke_device(
        &self,
        request: Request<proto::HubRevokeDeviceRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_hub_revoke_device(request).await
    }

    async fn get_jam_status(
        &self,
        _request: Request<proto::GetJamStatusRequest>,
    ) -> Result<Response<proto::JamStatus>, Status> {
        self.rpc_get_jam_status(_request).await
    }

    async fn jam_create(
        &self,
        request: Request<proto::JamCreateRequest>,
    ) -> Result<Response<proto::JamRoomState>, Status> {
        self.rpc_jam_create(request).await
    }

    async fn jam_join(
        &self,
        request: Request<proto::JamJoinRequest>,
    ) -> Result<Response<proto::JamRoomState>, Status> {
        self.rpc_jam_join(request).await
    }

    async fn jam_leave(
        &self,
        _request: Request<proto::JamLeaveRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_jam_leave(_request).await
    }

    async fn jam_set_playback(
        &self,
        request: Request<proto::JamSetPlaybackRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_jam_set_playback(request).await
    }

    async fn jam_enqueue(
        &self,
        request: Request<proto::JamEnqueueRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_jam_enqueue(request).await
    }

    async fn jam_remove_track(
        &self,
        request: Request<proto::JamRemoveTrackRequest>,
    ) -> Result<Response<proto::Unit>, Status> {
        self.rpc_jam_remove_track(request).await
    }

    async fn get_hub_sync_status(
        &self,
        _request: Request<proto::GetHubSyncStatusRequest>,
    ) -> Result<Response<proto::HubSyncStatus>, Status> {
        self.rpc_get_hub_sync_status(_request).await
    }

    async fn hub_sync_now(
        &self,
        _request: Request<proto::HubSyncNowRequest>,
    ) -> Result<Response<proto::HubSyncStatus>, Status> {
        self.rpc_hub_sync_now(_request).await
    }

    async fn get_hub_account_key_status(
        &self,
        _request: Request<proto::GetHubAccountKeyStatusRequest>,
    ) -> Result<Response<proto::HubAccountKeyStatus>, Status> {
        self.rpc_get_hub_account_key_status(_request).await
    }

    async fn create_hub_account_key(
        &self,
        _request: Request<proto::CreateHubAccountKeyRequest>,
    ) -> Result<Response<proto::HubAccountKeyStatus>, Status> {
        self.rpc_create_hub_account_key(_request).await
    }

    async fn import_hub_account_key(
        &self,
        request: Request<proto::ImportHubAccountKeyRequest>,
    ) -> Result<Response<proto::HubAccountKeyStatus>, Status> {
        self.rpc_import_hub_account_key(request).await
    }

    async fn export_hub_account_key(
        &self,
        _request: Request<proto::ExportHubAccountKeyRequest>,
    ) -> Result<Response<proto::HubRecoveryCode>, Status> {
        self.rpc_export_hub_account_key(_request).await
    }
}

/// The channel the daemon serves on: a Unix socket, or on Windows a named
/// pipe. Dropping it releases the address, so only the process that bound
/// a path ever removes it.
#[cfg(unix)]
#[derive(Debug)]
pub struct Listener {
    incoming: tokio_stream::wrappers::UnixListenerStream,
    path: std::path::PathBuf,
}

#[cfg(unix)]
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(unix)]
impl Stream for Listener {
    type Item = std::io::Result<tokio::net::UnixStream>;

    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        Pin::new(&mut self.incoming).poll_next(cx)
    }
}

#[cfg(windows)]
pub type Listener = proto::pipe::Listener;

/// Bind the socket the frontend dials. A leftover socket from a crashed
/// daemon has no listener behind it, so a refused connect is the signal
/// that it is stale -- clear it and take the path. Anything at the path
/// that is not a socket is somebody else's file and stays. The mode is the
/// access control: 0600 means only this user can open the channel.
#[cfg(unix)]
pub fn bind_socket(path: &std::path::Path) -> std::io::Result<Listener> {
    use std::io::{Error, ErrorKind};
    use std::os::unix::fs::{FileTypeExt, PermissionsExt};

    const SUN_PATH_MAX: usize = 100;
    if path.as_os_str().len() > SUN_PATH_MAX {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!(
                "socket path is {} bytes; a unix socket cannot exceed {SUN_PATH_MAX}: {}",
                path.as_os_str().len(),
                path.display()
            ),
        ));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_socket() => {
            match std::os::unix::net::UnixStream::connect(path) {
                Ok(_) => {
                    return Err(Error::new(
                        ErrorKind::AddrInUse,
                        format!("a kopuzd is already serving {}", path.display()),
                    ));
                }
                Err(error) if error.kind() == ErrorKind::ConnectionRefused => {
                    std::fs::remove_file(path)?;
                }
                Err(error) => {
                    return Err(Error::new(
                        error.kind(),
                        format!("cannot tell whether {} is served: {error}", path.display()),
                    ));
                }
            }
        }
        Ok(_) => {
            return Err(Error::new(
                ErrorKind::AlreadyExists,
                format!("{} exists and is not a socket", path.display()),
            ));
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let listener = tokio::net::UnixListener::bind(path)?;
    let guard = Listener {
        incoming: tokio_stream::wrappers::UnixListenerStream::new(listener),
        path: path.to_path_buf(),
    };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(guard)
}

/// Bind the pipe the frontend dials; see `proto::pipe` for the access
/// control it carries.
#[cfg(windows)]
pub fn bind_socket(path: &std::path::Path) -> std::io::Result<Listener> {
    Listener::bind(path)
}

/// Reflection (v1 and v1alpha) is registered so `grpcurl` works out of
/// the box, on every transport.
fn routes(state: Arc<GrpcState>) -> std::io::Result<tonic::transport::server::Router> {
    let reflection_v1 = tonic_reflection::server::Builder::configure()
        .register_encoded_file_descriptor_set(proto::FILE_DESCRIPTOR_SET)
        .build_v1()
        .map_err(std::io::Error::other)?;
    let reflection_v1alpha = tonic_reflection::server::Builder::configure()
        .register_encoded_file_descriptor_set(proto::FILE_DESCRIPTOR_SET)
        .build_v1alpha()
        .map_err(std::io::Error::other)?;
    Ok(tonic::transport::Server::builder()
        .add_service(reflection_v1)
        .add_service(reflection_v1alpha)
        .add_service(KopuzServer::new(KopuzGrpc(state))))
}

/// Serve the daemon on `listener` until the future is dropped.
pub async fn serve(listener: Listener, state: Arc<GrpcState>) -> std::io::Result<()> {
    #[cfg(unix)]
    let incoming = listener;
    #[cfg(windows)]
    let incoming = listener.incoming();
    routes(state)?
        .serve_with_incoming(incoming)
        .await
        .map_err(std::io::Error::other)
}

/// Serve the daemon over plain HTTP/2 on `listener` until the future is
/// dropped.
pub async fn serve_tcp(
    listener: tokio::net::TcpListener,
    state: Arc<GrpcState>,
) -> std::io::Result<()> {
    routes(state)?
        .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
        .await
        .map_err(std::io::Error::other)
}

#[cfg(all(test, unix))]
mod tests {
    use super::bind_socket;

    #[tokio::test]
    async fn the_socket_is_private_to_this_user() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("kopuzd.sock");
        let _listener = bind_socket(&path).expect("bind");
        let mode = std::fs::metadata(&path).expect("stat").permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "the socket mode is the access control");
    }

    #[tokio::test]
    async fn an_overlong_socket_path_is_named_not_just_refused() {
        let path = std::path::PathBuf::from(format!("/tmp/{}/kopuzd.sock", "x".repeat(120)));
        let error = bind_socket(&path).expect_err("refused");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        assert!(
            error.to_string().contains("unix socket cannot exceed"),
            "the message has to say what is wrong: {error}"
        );
    }

    #[tokio::test]
    async fn a_stale_socket_is_reclaimed_but_a_live_one_is_not() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("kopuzd.sock");

        drop(std::os::unix::net::UnixListener::bind(&path).expect("leftover"));
        let live = bind_socket(&path).expect("stale socket reclaimed");

        let error = bind_socket(&path).expect_err("live socket refused");
        assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse);
        drop(live);
    }

    #[tokio::test]
    async fn releasing_the_listener_unlinks_the_socket_it_bound() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("kopuzd.sock");
        let listener = bind_socket(&path).expect("bind");
        assert!(path.exists());
        drop(listener);
        assert!(
            !path.exists(),
            "the socket is unlinked by the process that bound it"
        );
    }

    #[tokio::test]
    async fn an_ordinary_file_at_the_path_is_not_deleted() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("kopuzd.sock");
        std::fs::write(&path, b"not a socket").expect("file");
        let error = bind_socket(&path).expect_err("refused");
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(
            std::fs::read(&path).expect("still there"),
            b"not a socket",
            "a failed connect is not licence to unlink a file"
        );
    }
}

fn ranked_to_proto(ranked: api::Ranked) -> proto::Ranked {
    proto::Ranked {
        name: ranked.name,
        detail: ranked.detail,
        plays: ranked.plays,
    }
}
