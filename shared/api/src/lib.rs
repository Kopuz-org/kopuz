//! Wire types and the client-facing trait for the Kopuz daemon API.
//!
//! Everything here is transport-neutral: `LocalApi` (daemon crate) implements
//! [`KopuzApi`] with direct in-process calls; `GrpcApi` (client crate)
//! implements it over the gRPC wire. The protobuf schema in `kopuz-proto` is
//! the versioned wire contract.
//!
//! The trait starts with the playback core and grows one resource group at a
//! time as the daemon services land.

mod artwork;
mod catalog;
mod error;
mod events;
mod hub;
mod jobs;
mod library;
mod mutations;
mod player;
mod playlists;
mod plugins;
mod prefs;
mod queue;
mod radio;
pub mod schema;
mod sources;
mod updates;

pub use sources::{
    AlbumUpload, MAX_MUSIC_UPLOAD_BYTES, StorageQuota, TrackUpload, UploadAlbum, UploadFile,
    UploadTargets,
};

pub use artwork::{ArtworkData, ArtworkRef, ArtworkRequest, ArtworkTarget};
pub use catalog::{
    CatalogActions, CatalogChip, CatalogDetail, CatalogDetailRequest, CatalogHeader, CatalogItem,
    CatalogItemKind, CatalogPage, CatalogShelf, DiscoverRows, ForYou, ForYouUnavailable, Rating,
    ReleaseKind, ShelfLayout,
};
pub use error::{ApiError, ErrorBody, ErrorCode, ErrorReason};
pub use events::{
    ApiEvent, JobKind, JobProgress, NetworkStatus, NoticeLevel, OfflineCacheStatus, OfflineMode,
    SourceState, Table,
};
pub use hub::{
    HubAccountKeyStatus, HubAuthResult, HubDeviceInfo, HubLinkedIdentity, HubOauthCompleteRequest,
    HubOauthProvider, HubOauthStart, HubPasskeyChallenge, HubPasskeyInfo, HubStatus, HubSyncStatus,
    HubUserProfile, JamControlPolicy, JamMemberInfo, JamPlaybackInfo, JamRoomState, JamStatus,
    JamTrackInfo,
};
pub use jobs::{
    DownloadCandidate, DownloadHistoryEntry, DownloadItemState, DownloadItemStatus, DownloadState,
};
pub use library::{
    AlbumInfo, AlbumPage, AlbumQuery, ArtistCredit, ArtistDetail, ArtistInfo, ArtistInfoView,
    ArtistPage, ArtistQuery, DEFAULT_PAGE_LIMIT, DayPlays, LetterOffset, ListenLogEntry,
    ListeningRecap, ListeningStats, LyricChunkView, LyricLineView, LyricsView, Page, Ranked,
    RankedTrack, RecapEntry, RecapPeak, RecapPeriod, RecapPoint, RecapSourceShare, RecapUnit,
    SearchRequest, SearchResults, SearchSuggestion, SimilarArtist, StatsView, TrackCounterpart,
    TrackFilter, TrackInfo, TrackPage, TrackSort, TrackVersion, jump_letter, letter_offsets,
    total_duration_secs,
};
pub use mutations::{ArtworkChange, ArtworkUpload, TrackMetadataPatch};
pub use player::{
    BufferedRange, ExternalDevice, ExternalPlayback, FadingState, Intent, LoopMode, OutputDevice,
    OutputKind, OutputRoute, Phase, PlayerCommand, PlayerState, PositionAnchor, QueueSummary,
    TrackKind, VideoChunk, VideoRequest,
};
pub use playlists::{
    ExternalPlaylist, PlaylistCatalog, PlaylistEdit, PlaylistFolderInfo, PlaylistImport,
    PlaylistInfo, PlaylistPrivacy, PlaylistReorder,
};
pub use plugins::{
    AUDIO_GRANT, ActionPlace, ActionTarget, CommunityTheme, FOLDERS_GRANT, LIBRARY_GRANT,
    PLAYBACK_GRANT, PanelBlock, PanelPlace, PanelTarget, PluginAction, PluginCatalog, PluginInfo,
    PluginOrigin, PluginPanel, PluginUpdate, STORAGE_GRANT, ThemeCatalog, ThemeSubmission,
};
pub use prefs::{
    FrontendPref, MAX_PREF_ENTRIES_PER_CALL, MAX_PREF_FRONTEND_BYTES, MAX_PREF_KEY_BYTES,
    MAX_PREF_TOTAL_BYTES, MAX_PREF_VALUE_BYTES, PrefEntry,
};
pub use queue::{
    MixBasis, QueueContext, QueueEdit, QueueItem, QueueMode, QueueSnapshot, QueueWindow,
    SetQueueRequest,
};
pub use radio::{RadioOrigin, RadioStationInfo, RadioStreamInfo};
pub use schema::{
    ChoiceOption, FieldKind, FieldSpec, FieldValue, Icon, Problem, Text, decode_directories,
    encode_directories, spec_value, toggle_of, value_of,
};
pub use sources::{
    AlbumPresentation, ArtistPresentation, BrowserProfile, BrowserSession, CheckOutcome, CheckStep,
    ConnectKind, ConnectionCheck, CredentialProvision, DraftCheck, DraftProbe, FavoritesSyncMode,
    FolderProbe, IntegrationInfo, IntegrationPanel, PageEntry, PanelControl, PanelControlKind,
    PanelSection, PlaylistCapability, SearchFilter, ServerProbe, ServiceInfo, ServiceRef,
    SignInKind, SourceAccount, SourceCapabilities, SourceDraft, SourceFolderEntry, SourceInfo,
    SourceLoginRequest,
};

pub use updates::{AvailableUpdate, UpdateStatus};

pub use config::store::{LockSource, SettingLock};
pub use config::{SettingKey, SettingsEdit};

/// The layered settings, plus the keys a managed layer pins and which layer that is (rendered locked, citing it, in settings UIs).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConfigView {
    pub settings: config::Settings,
    pub locks: Vec<SettingLock>,
    /// Rises with every saved change, so a client can tell an older view from a newer one.
    pub revision: u64,
}

/// What became of one edit sent to [`ConfigApi::edit_config`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditOutcome {
    Applied,
    /// A managed settings layer pins the key.
    Locked,
    /// The value breaks a rule, or the daemon owns the key and sets it through another API.
    Invalid {
        reason: String,
    },
}

/// One outcome per edit, in the order sent, and the settings after them all.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EditReport {
    pub outcomes: Vec<EditOutcome>,
    pub view: ConfigView,
}

/// What this build speaks: bump it with any wire change a mismatched peer would misread, never for an added field.
pub const WIRE_REVISION: u32 = 3;

/// What a daemon says it is, for a frontend that was not built beside it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DaemonStatus {
    pub version: String,
    pub uptime_secs: u64,
    /// The wire contract it speaks; see [`WIRE_REVISION`].
    pub proto_revision: u32,
}

/// Returned by every command; `rev` names the state revision that includes
/// the command's effect, so a client can wait for the event stream to catch
/// up before trusting its local mirror.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandAck {
    pub rev: u64,
    /// For a queue built from a radio or mix: how the source picked its songs.
    pub basis: Option<MixBasis>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SponsorSegment {
    pub start_ms: u64,
    pub end_ms: u64,
}

pub type EventStream = futures_util::stream::BoxStream<'static, ApiEvent>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRef {
    pub job_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Running,
    Finished,
    Failed,
    Cancelled,
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct JobStatus {
    pub id: String,
    pub kind: JobKind,
    pub state: JobState,
    pub phase: String,
    pub current: Option<u64>,
    pub total: Option<u64>,
    pub message: Option<String>,
    pub error: Option<ErrorBody>,
    /// Started by the daemon's own schedule rather than by a user.
    pub automatic: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FavoritesView {
    pub refs: Vec<String>,
    pub generation: u64,
}

/// Transport and queue.
#[async_trait::async_trait]
pub trait PlayerApi: Send + Sync {
    async fn player_state(&self) -> Result<PlayerState, ApiError>;

    async fn player_command(&self, cmd: PlayerCommand) -> Result<CommandAck, ApiError>;

    async fn queue_window(&self, page: Page) -> Result<QueueWindow, ApiError>;

    /// The whole queue, including the shuffle permutation. A frontend that
    /// mirrors the queue reads this once and then follows `queue.changed`.
    async fn queue_snapshot(&self) -> Result<QueueSnapshot, ApiError>;

    async fn set_queue(&self, req: SetQueueRequest) -> Result<CommandAck, ApiError>;

    async fn queue_edit(&self, edit: QueueEdit) -> Result<CommandAck, ApiError>;

    /// Where a source can play on its own: the Connect devices, the phones,
    /// the speakers. Empty unless its capabilities say it has them and it is
    /// signed in.
    async fn external_devices(&self, source_id: String) -> Result<Vec<ExternalDevice>, ApiError>;

    /// Move that source's playback to one of those devices, or back to this
    /// app's own with `None`.
    async fn select_external_device(
        &self,
        source_id: String,
        device_id: Option<String>,
    ) -> Result<(), ApiError>;

    /// The audio outputs the daemon's player can be pointed at with `Playback::output_device`.
    async fn output_devices(&self) -> Result<Vec<OutputDevice>, ApiError>;

    /// A byte range of a queued music video's picture for a muted element, which follows
    /// [`PlayerState::position`] less `output_latency_ms` one to one.
    async fn video(&self, request: VideoRequest) -> Result<VideoChunk, ApiError>;

    /// Play what a "Listen on Kopuz" link carries, on its own source; the outcome is also a notice, for the window that is open.
    async fn open_listen_link(&self, link: String) -> Result<(), ApiError>;
}

/// Reading the library, and the per-track state that belongs to it.
#[async_trait::async_trait]
pub trait LibraryApi: Send + Sync {
    async fn tracks(&self, filter: TrackFilter, page: Page) -> Result<TrackPage, ApiError>;

    /// Tracks under a directory prefix, path-ordered.
    async fn folder_tracks(&self, prefix: String, page: Page) -> Result<TrackPage, ApiError>;

    /// Rows for specific keys, in the order asked for. Keys the library does
    /// not hold are skipped rather than erroring.
    async fn tracks_by_keys(&self, keys: Vec<String>) -> Result<Vec<TrackInfo>, ApiError>;

    /// A window of the albums `query` selects; `total` counts the whole filtered set.
    async fn albums(&self, query: AlbumQuery, page: Page) -> Result<AlbumPage, ApiError>;

    /// Non-empty albums newest-first, the order of [`config::AlbumSortField::RecentlyAdded`].
    async fn albums_recently_added(&self, page: Page) -> Result<AlbumPage, ApiError>;

    async fn album(&self, id: String) -> Result<Option<AlbumInfo>, ApiError>;

    async fn album_tracks(&self, id: String, page: Page) -> Result<TrackPage, ApiError>;

    /// A window of the artists `query` selects; `total` counts the whole filtered set.
    async fn artists(&self, query: ArtistQuery, page: Page) -> Result<ArtistPage, ApiError>;

    /// The first index of each jump letter in `query`'s order; empty unless titles lead the order.
    async fn album_letters(&self, query: AlbumQuery) -> Result<Vec<LetterOffset>, ApiError>;

    /// The first index of each jump letter in `query`'s order; empty unless names lead the order.
    async fn artist_letters(&self, query: ArtistQuery) -> Result<Vec<LetterOffset>, ApiError>;

    async fn artist_tracks(&self, artist: String, page: Page) -> Result<TrackPage, ApiError>;

    /// One artist's name, photo, count and billed albums.
    async fn artist(&self, artist: String) -> Result<ArtistDetail, ApiError>;

    async fn similar_artists(&self, name: String) -> Result<Vec<SimilarArtist>, ApiError>;
    /// What the active source says about an artist: biography, similar artists, a link. `None` when
    /// its capability [`SourceCapabilities::artist_info`] is off or it knows nothing of them.
    async fn artist_info(&self, artist: String) -> Result<Option<ArtistInfoView>, ApiError>;

    /// One track per artist, for the artist grid's tiles.
    async fn artist_sample_tracks(&self, page: Page) -> Result<TrackPage, ApiError>;

    async fn genres(&self) -> Result<Vec<String>, ApiError>;

    /// The genre with the most tracks, for the home page's heading.
    async fn top_genre(&self) -> Result<Option<String>, ApiError>;

    async fn genre_tracks(&self, genre: String, page: Page) -> Result<TrackPage, ApiError>;

    /// Most recently played first.
    async fn recent_tracks(&self, page: Page) -> Result<TrackPage, ApiError>;

    /// Search the active source. Remote sources answer over the network, so
    /// this is a daemon call and not a filter the caller composes.
    async fn search(&self, request: SearchRequest) -> Result<SearchResults, ApiError>;

    /// Completions for a half-typed query; empty for a source that offers none.
    async fn search_suggestions(&self, query: String) -> Result<Vec<SearchSuggestion>, ApiError>;

    /// The source's public page for a row, for a share action. `None` when the
    /// source has no web pages, which is a client's cue to fall back to a
    /// metadata lookup rather than to build a URL from a service name.
    async fn track_web_url(&self, key: String) -> Result<Option<String>, ApiError>;

    /// Opt-in lookup for skipping sponsored portions of a recording.
    async fn sponsor_segments(&self, key: String) -> Result<Vec<SponsorSegment>, ApiError>;

    /// The same for an album, by the id it is browsed under.
    async fn album_web_url(&self, id: String) -> Result<Option<String>, ApiError>;

    /// The source's browse feed. `continuation` pages it; `None` starts over.
    async fn catalog(&self, continuation: Option<String>) -> Result<CatalogPage, ApiError>;

    /// Open one catalog entity. Tracks it returns are registered, so a client
    /// can queue them by key like any others.
    async fn catalog_detail(
        &self,
        request: CatalogDetailRequest,
    ) -> Result<CatalogDetail, ApiError>;

    /// The active source's "For you" mix, built on first ask and held in memory; fails only when every radio does.
    async fn for_you(&self) -> Result<ForYou, ApiError>;

    /// Throw the mix away and build a new one from a fresh pick of liked tracks.
    async fn refresh_for_you(&self) -> Result<ForYou, ApiError>;

    /// The active source's Discover rows, built on first ask and held in memory until refreshed or the daemon restarts.
    async fn discover_rows(&self) -> Result<DiscoverRows, ApiError>;

    /// Throw the rows away and build them again: the source's mixes fetched anew, the play-stat rows picked afresh.
    async fn refresh_discover_rows(&self) -> Result<DiscoverRows, ApiError>;

    /// Every station the configured registries hold, pinned ones marked.
    async fn radio_stations(&self) -> Result<Vec<RadioStationInfo>, ApiError>;

    /// Search the public station directory. Hits join the live registry, so
    /// one can be played by id straight afterwards.
    async fn search_radio(
        &self,
        query: String,
        limit: u32,
    ) -> Result<Vec<RadioStationInfo>, ApiError>;

    /// Pin a station so it survives a registry refresh and appears first.
    async fn pin_radio_station(&self, id: String, pinned: bool) -> Result<(), ApiError>;

    /// Check that a URL really is a station registry, and say how many
    /// stations it holds. A client writes the registry list into its config;
    /// this is how it can refuse a bad URL without fetching one itself.
    async fn validate_radio_registry(&self, url: String) -> Result<u32, ApiError>;

    /// Look for photos for these artists, skipping found and recently missed ones; results arrive as a `Tracks` invalidation.
    async fn refresh_artist_artwork(&self, artists: Vec<String>) -> Result<(), ApiError>;

    async fn lyrics(&self, key: String) -> Result<LyricsView, ApiError>;

    async fn stats(&self) -> Result<StatsView, ApiError>;

    /// Listens over `period`, ending now (`all_sources = true` unifies every connected music source,
    /// unless `source` pins one specific partition key such as `"local"` or `"server:<id>"`).
    async fn listening_recap(
        &self,
        period: RecapPeriod,
        all_sources: bool,
        source: Option<String>,
    ) -> Result<ListeningRecap, ApiError>;

    /// Chronological listening log (`all_sources = true` unifies every connected music source,
    /// unless `source` pins one specific partition key).
    async fn listening_log(
        &self,
        all_sources: bool,
        source: Option<String>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<ListenLogEntry>, ApiError>;

    /// Import historical listens from a Google Takeout (`watch-history.json`),
    /// Spotify (`Streaming_History_Audio_*.json` / `StreamingHistory_music_*.json`),
    /// or Apple Music (`Apple Music Play Activity.csv`) export file. Returns the
    /// number of newly imported plays.
    async fn import_listening_history(&self, path: String) -> Result<u64, ApiError>;

    async fn listening_stats(&self, days: Option<u32>) -> Result<ListeningStats, ApiError>;

    async fn favorites(&self) -> Result<FavoritesView, ApiError>;

    /// Optimistic set: recorded locally and reflected immediately, pushed to
    /// the remote in the background of the call; a rejected push reverts the
    /// local state and surfaces the error.
    async fn set_favorite(&self, key: String, favorite: bool) -> Result<(), ApiError>;

    /// 1 to 5 stars on a track, 0 clears; more than 5 is invalid input. Gated by
    /// [`SourceCapabilities::ratings`]; a source without it answers `unsupported`.
    async fn set_star_rating(&self, key: String, stars: u8) -> Result<(), ApiError>;

    /// Tell the active source to stop recommending this track. Gated by
    /// [`SourceCapabilities::dont_recommend`]; a source without it answers
    /// `unsupported`. It is not a favorite -- but the source may clear a like
    /// it holds for the track, so the local favorite row is cleared with it.
    async fn dont_recommend(&self, key: String) -> Result<(), ApiError>;

    /// Takes a `rate_ref` or a track's key; a like on a song also sets its favorite.
    async fn rate(&self, item_ref: String, rating: Rating) -> Result<(), ApiError>;

    async fn follow(&self, artist_ref: String, follow: bool) -> Result<(), ApiError>;

    async fn save(&self, item_ref: String, saved: bool) -> Result<(), ApiError>;

    async fn remove_from_history(&self, token: String) -> Result<(), ApiError>;

    /// Rewrite one track's tags, and its embedded cover with them. Only
    /// files have tags to edit; a server track answers `unsupported`.
    async fn update_track_metadata(&self, patch: TrackMetadataPatch)
    -> Result<TrackInfo, ApiError>;

    /// Forget these tracks. `from_disk` also unlinks the files, which is
    /// refused for anything outside the configured library roots.
    async fn delete_tracks(&self, keys: Vec<String>, from_disk: bool) -> Result<(), ApiError>;

    async fn delete_album(&self, id: String, from_disk: bool) -> Result<(), ApiError>;

    /// Set a picture for an album, artist, playlist or track. The daemon
    /// stores it and tells the source, so a server that hosts covers gets it.
    async fn upload_artwork(&self, upload: ArtworkUpload) -> Result<(), ApiError>;

    async fn remove_artwork(&self, target: ArtworkTarget) -> Result<(), ApiError>;
}

/// Playlists and the folders they sit in.
///
/// Every mutation goes through the active source, so a server playlist is
/// pushed to the server and one held only here is not, without the caller knowing
/// which it holds. The daemon reports the change as a `Playlists` (or
/// `Folders`) invalidation.
#[async_trait::async_trait]
pub trait PlaylistApi: Send + Sync {
    async fn playlists(&self) -> Result<PlaylistCatalog, ApiError>;

    /// Create a playlist and return its id.
    async fn create_playlist(&self, name: String, keys: Vec<String>) -> Result<String, ApiError>;

    /// Create a playlist from an M3U file's text, matching each entry to a
    /// library track by its path, then its file name and folders, then its
    /// `#EXTINF` artist and title. `base_dir` is the file's folder, for
    /// entries written relative to it.
    async fn import_playlist(
        &self,
        name: String,
        m3u: String,
        base_dir: Option<String>,
    ) -> Result<PlaylistImport, ApiError>;

    async fn import_external_playlist(
        &self,
        source: ExternalPlaylist,
    ) -> Result<PlaylistImport, ApiError>;

    async fn rename_playlist(&self, id: String, name: String) -> Result<(), ApiError>;

    /// A description or privacy needs `playlist_details` and goes to the source with the name.
    async fn edit_playlist(&self, id: String, edit: PlaylistEdit) -> Result<(), ApiError>;

    async fn delete_playlist(&self, id: String) -> Result<(), ApiError>;

    async fn add_playlist_tracks(&self, id: String, keys: Vec<String>) -> Result<(), ApiError>;

    /// Remove one entry by position. Position rather than key, because a
    /// playlist may hold the same track twice.
    async fn remove_playlist_track(&self, id: String, index: u32) -> Result<(), ApiError>;

    async fn reorder_playlist(&self, id: String, reorder: PlaylistReorder) -> Result<(), ApiError>;

    /// Pull a server playlist's contents again. A no-op for a playlist held only here.
    async fn refresh_playlist(&self, id: String) -> Result<(), ApiError>;

    async fn create_playlist_folder(&self, name: String) -> Result<String, ApiError>;

    async fn rename_playlist_folder(&self, id: String, name: String) -> Result<(), ApiError>;

    async fn delete_playlist_folder(&self, id: String) -> Result<(), ApiError>;

    /// Move a playlist into a folder, or out of every folder with `None`.
    async fn move_playlist(
        &self,
        playlist_id: String,
        folder_id: Option<String>,
    ) -> Result<(), ApiError>;
}

/// Cover bytes for a library entity. Clients ask by id rather than resolving
/// a URL themselves: the daemon holds the credentials that sign server cover
/// URLs, and they never reach the wire.
#[async_trait::async_trait]
pub trait ArtworkApi: Send + Sync {
    async fn artwork(&self, request: ArtworkRequest) -> Result<ArtworkData, ApiError>;

    /// How covers are looked up when a row has none. Which providers exist,
    /// and in what order they are tried, is the daemon's -- it does the
    /// looking up.
    async fn artwork_settings(&self) -> Result<Vec<FieldSpec>, ApiError>;

    async fn set_artwork_settings(
        &self,
        values: Vec<FieldValue>,
    ) -> Result<Vec<FieldSpec>, ApiError>;
}

/// Long-running work and the offline cache.
#[async_trait::async_trait]
pub trait JobApi: Send + Sync {
    /// Start a long-running job (`scan`, `library_sync`, `favorites_sync`).
    /// Progress arrives as `job.progress` / `job.finished` events; a second
    /// start of an already-running kind joins it and returns its ref.
    async fn start_job(&self, kind: JobKind) -> Result<JobRef, ApiError>;

    async fn jobs(&self) -> Result<Vec<JobStatus>, ApiError>;

    async fn cancel_job(&self, id: String) -> Result<(), ApiError>;

    /// Cache server tracks for offline playback; returns the download job.
    async fn download(&self, keys: Vec<String>) -> Result<JobRef, ApiError>;

    /// Rip tracks from the active optical source to FLAC files in an absolute
    /// directory on the daemon host. Existing files are never overwritten.
    async fn rip_audio(&self, _keys: Vec<String>, _output_dir: String) -> Result<JobRef, ApiError> {
        Err(ApiError::unsupported("audio CD ripping"))
    }

    /// Item ids with a registered offline copy.
    async fn downloads(&self) -> Result<Vec<String>, ApiError>;

    async fn remove_download(&self, key: String) -> Result<(), ApiError>;

    /// Per-item state for the downloads a batch is working through.
    async fn download_statuses(&self) -> Result<Vec<DownloadItemStatus>, ApiError>;

    /// The songs kept from their own stream for offline listening; a download of one moves it out of the cache.
    async fn offline_cache_status(&self) -> Result<OfflineCacheStatus, ApiError>;

    /// Delete every cached song; downloads stay.
    async fn clear_offline_cache(&self) -> Result<(), ApiError>;

    /// Fetch a URL to a file. What tool does it, and every option it is given
    /// beyond the format, is the daemon's; progress arrives as job events and
    /// the outcome joins [`Self::downloader_history`].
    async fn download_url(&self, url: String, format: String) -> Result<JobRef, ApiError>;

    /// Songs to download for `query`: what YouTube Music finds for a name, or
    /// the tracks a pasted link stands for. Each comes back with the URL
    /// [`Self::download_url`] takes.
    async fn search_downloads(&self, query: String) -> Result<Vec<DownloadCandidate>, ApiError>;

    /// The formats a download can be asked for, picked per download rather
    /// than kept in the settings.
    async fn download_formats(&self) -> Result<Vec<ChoiceOption>, ApiError>;

    /// The downloader's own options, with the values it currently has.
    async fn downloader_settings(&self) -> Result<Vec<FieldSpec>, ApiError>;

    async fn set_downloader_settings(
        &self,
        values: Vec<FieldValue>,
    ) -> Result<Vec<FieldSpec>, ApiError>;

    async fn downloader_history(&self) -> Result<Vec<DownloadHistoryEntry>, ApiError>;

    async fn clear_downloader_history(&self) -> Result<(), ApiError>;
}

/// What is configured to play from, and what is signed into.
///
/// A frontend never builds a media source or holds a credential. It reads
/// these rows to decide what to offer, and calls these methods to change what
/// is configured; every secret stays behind the seam. Browser sign-in belongs
/// here for the same reason: it spawns a browser and ends holding a token.
#[async_trait::async_trait]
pub trait SourceApi: Send + Sync {
    async fn storage_quota(&self, id: String) -> Result<StorageQuota, ApiError>;

    /// Upload one audio file. Refresh the library after a batch has finished.
    async fn upload_track(&self, upload: TrackUpload) -> Result<(), ApiError>;

    /// Upload several files as one new album, where [`UploadTargets::new_albums`] says so.
    async fn upload_album(&self, upload: AlbumUpload) -> Result<(), ApiError>;

    async fn upload_targets(&self, id: String) -> Result<UploadTargets, ApiError>;

    async fn sources(&self) -> Result<Vec<SourceInfo>, ApiError>;

    /// Every service this daemon can be pointed at, each with the form that
    /// adds one. A client renders these rather than knowing any of them.
    async fn services(&self) -> Result<Vec<ServiceInfo>, ApiError>;

    /// What a draft would do if it were saved, and what is wrong with it.
    /// Cheap enough to call as a form is typed into.
    async fn check_source_draft(&self, draft: SourceDraft) -> Result<DraftCheck, ApiError>;

    /// Try a draft before it is saved: count a folder source's audio files, or send one request to a server's address; stores nothing.
    async fn probe_source_draft(&self, draft: SourceDraft) -> Result<DraftProbe, ApiError>;

    /// Answer a source's own options, a folder source's folders included.
    /// Absent keys are left alone, and an empty secret is not a request to
    /// clear one.
    async fn set_source_settings(
        &self,
        id: String,
        values: Vec<FieldValue>,
    ) -> Result<SourceInfo, ApiError>;

    /// Make one active. Returns the source as it now stands, including
    /// whether it is usable -- a server with no credentials still becomes
    /// active, so the caller prompts a sign-in rather than showing an empty
    /// library.
    async fn switch_source(&self, id: String) -> Result<SourceInfo, ApiError>;

    /// Create or update a source from the answers to its service's form. Absent `id` creates.
    async fn upsert_source(&self, draft: SourceDraft) -> Result<SourceInfo, ApiError>;

    async fn delete_source(&self, id: String) -> Result<(), ApiError>;

    /// Store a secret obtained elsewhere. Write-only.
    async fn provision_credentials(
        &self,
        provision: CredentialProvision,
    ) -> Result<SourceInfo, ApiError>;

    /// Sign in with a username and password, for servers that take one.
    async fn login_source(&self, request: SourceLoginRequest) -> Result<SourceInfo, ApiError>;

    async fn clear_credentials(&self, id: String) -> Result<(), ApiError>;

    /// Run this source's browser sign-in and keep the result. The caller
    /// learns that the source is authenticated, never with what.
    async fn authenticate_source(&self, id: String) -> Result<SourceInfo, ApiError>;

    /// Profiles on the daemon's machine already signed in to `service`.
    async fn browser_sessions(&self, service: String) -> Result<Vec<BrowserSession>, ApiError>;

    /// The browser can stay open.
    async fn import_browser_session(
        &self,
        id: String,
        session: String,
    ) -> Result<SourceInfo, ApiError>;

    /// List folders on a server that has them, for a folder picker.
    async fn browse_source(
        &self,
        id: String,
        path: String,
    ) -> Result<Vec<SourceFolderEntry>, ApiError>;

    /// Probe whether a source is reachable and still signed in.
    async fn validate_source(&self, id: String) -> Result<SourceState, ApiError>;

    /// Whether the internet is reachable, and the source to offer back once it is; changes arrive as `NetworkStatus` events.
    async fn network_status(&self) -> Result<NetworkStatus, ApiError>;

    /// Enter offline mode (`true`), or leave it however it was entered; answers the status it leads to.
    async fn set_offline(&self, offline: bool) -> Result<NetworkStatus, ApiError>;

    async fn accounts(&self, id: String) -> Result<Vec<SourceAccount>, ApiError>;

    /// `None` is the signed-in account itself. On the active source playback
    /// stops and the library, playlists and favorites sync again.
    async fn switch_account(
        &self,
        id: String,
        account: Option<String>,
    ) -> Result<SourceInfo, ApiError>;

    /// Walk each step of reaching a source and playing from it, and report
    /// every one, so a failure says which part broke. Records nothing.
    async fn test_source_connection(&self, id: String) -> Result<Vec<ConnectionCheck>, ApiError>;

    /// Whether this daemon can run a browser sign-in at all. A sandboxed
    /// daemon cannot spawn one, and a client asks before offering a source
    /// whose only sign-in is a browser one.
    async fn can_open_browser(&self) -> Result<bool, ApiError>;

    /// Everything configured per account rather than per source, each with the
    /// fields that configure it.
    async fn integrations(&self) -> Result<Vec<IntegrationInfo>, ApiError>;

    /// Answer an integration's fields. A secret is write-only, and an empty
    /// one leaves what is stored alone.
    async fn set_integration_settings(
        &self,
        id: String,
        values: Vec<FieldValue>,
    ) -> Result<IntegrationInfo, ApiError>;

    async fn clear_integration(&self, id: String) -> Result<(), ApiError>;

    /// What each running integration plugin that has a panel shows now. Cheap
    /// enough to ask a few times a second while someone looks.
    async fn integration_panels(&self) -> Result<Vec<IntegrationPanel>, ApiError>;

    /// The person changed a panel control: `value` for a meter, toggle, slider
    /// or button, `text` for a choice. The last value of a toggle, slider or
    /// choice is kept and put back when the integration next opens.
    async fn act_on_integration(
        &self,
        id: String,
        section: String,
        control: String,
        value: f32,
        text: String,
    ) -> Result<(), ApiError>;

    /// Run a service's web sign-in and keep the session key it returns.
    async fn authenticate_integration(&self, id: String) -> Result<IntegrationInfo, ApiError>;

    /// The browser profiles on the daemon's machine, for an integration
    /// connected from one.
    async fn browser_profiles(&self) -> Result<Vec<BrowserProfile>, ApiError>;

    /// Take an integration's credential from a browser profile signed in to
    /// it, checked with the service before it is kept.
    async fn connect_integration_from_browser(
        &self,
        id: String,
        profile: String,
    ) -> Result<IntegrationInfo, ApiError>;
}

/// The settings surface.
#[async_trait::async_trait]
pub trait ConfigApi: Send + Sync {
    async fn config(&self) -> Result<ConfigView, ApiError>;

    /// Apply each edit in order and answer each on its own; a refused edit never refuses the rest, and a key no edit names is left as held.
    async fn edit_config(&self, edits: Vec<SettingsEdit>) -> Result<EditReport, ApiError>;

    /// Hear an equalizer setting without keeping it. The engine applies it
    /// live; nothing is written, so cancelling a preview is doing nothing.
    async fn preview_equalizer(&self, equalizer: config::EqualizerSettings)
    -> Result<(), ApiError>;

    /// Hear a ReplayGain setting without keeping it, as [`Self::preview_equalizer`] does.
    async fn preview_replay_gain(
        &self,
        replay_gain: config::ReplayGainSettings,
    ) -> Result<(), ApiError>;

    /// What this daemon is, including the wire contract it speaks.
    async fn daemon_status(&self) -> Result<DaemonStatus, ApiError>;

    /// What the last release check found; changes arrive as `Update` events.
    async fn update_status(&self) -> Result<UpdateStatus, ApiError> {
        Err(ApiError::unsupported("updates"))
    }

    /// Ask GitHub for the newest release now, whatever `auto_check_updates` says.
    async fn check_for_update(&self) -> Result<UpdateStatus, ApiError> {
        Err(ApiError::unsupported("updates"))
    }

    /// Download and stage an installable update. The helper that applies it waits for this daemon and for `app_pid`, then starts the app again.
    async fn install_update(&self, _app_pid: Option<u32>) -> Result<(), ApiError> {
        Err(ApiError::unsupported("updates"))
    }

    /// Run on every connect: nothing else may be read from a daemon on another wire revision.
    async fn handshake(&self) -> Result<Handshake, ApiError> {
        let status = self.daemon_status().await?;
        Ok(match status.proto_revision == WIRE_REVISION {
            true => Handshake::Ready(status),
            false => Handshake::Mismatched {
                daemon: status.proto_revision,
                client: WIRE_REVISION,
            },
        })
    }
}

/// What a connect found: a daemon to talk to, or one whose fields this build would misread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handshake {
    Ready(DaemonStatus),
    Mismatched { daemon: u32, client: u32 },
}

/// Where a frontend keeps its own UI preferences, namespaced by frontend name.
#[async_trait::async_trait]
pub trait PrefsApi: Send + Sync {
    /// Every preference stored for `frontend`, key-ordered.
    async fn frontend_prefs(&self, frontend: String) -> Result<Vec<FrontendPref>, ApiError>;

    /// Store (`Some`) or delete (`None`) each key, all or none; the event names only keys that changed.
    async fn set_frontend_prefs(
        &self,
        frontend: String,
        entries: Vec<PrefEntry>,
    ) -> Result<(), ApiError>;
}

/// The plugins the daemon runs, and the community marketplace.
#[async_trait::async_trait]
pub trait PluginApi: Send + Sync {
    /// Installed plugins and what the marketplace offers. A marketplace that
    /// cannot be reached leaves the installed ones listed and says why.
    async fn plugins(&self) -> Result<PluginCatalog, ApiError>;

    /// Install a community plugin, or update an installed one, while sources
    /// keep running: the marketplace's version, or the update waiting in the
    /// plugin directory. `network` is the hosts and grants the user was shown
    /// (`PluginInfo::consent`); a plugin asking for any other set is refused. Calls already running finish on the
    /// old version and its sources keep their rows and credentials.
    async fn install_plugin(
        &self,
        id: String,
        network: Vec<String>,
    ) -> Result<PluginInfo, ApiError>;

    /// Remove an installed community plugin. Sources of its services stay,
    /// reading what they cached, until it is installed again.
    async fn uninstall_plugin(&self, id: String) -> Result<(), ApiError>;

    /// What the integration plugins turned on offer to run, in the order
    /// their manifests list it. Changes with `Table::Plugins`.
    async fn plugin_actions(&self) -> Result<Vec<PluginAction>, ApiError>;

    /// Run one of [`Self::plugin_actions`] on `target`; `input` answers its
    /// `ask`. A line the plugin answered with is for the person to read.
    async fn run_plugin_action(
        &self,
        plugin: String,
        id: String,
        target: ActionTarget,
        input: Option<String>,
    ) -> Result<Option<String>, ApiError>;

    /// Community themes offered by the marketplace. An unreachable index
    /// returns an empty list with `marketplace_error` set.
    async fn community_themes(&self) -> Result<ThemeCatalog, ApiError>;

    /// Publish a custom theme from the in-app editor to the community marketplace.
    async fn submit_community_theme(
        &self,
        submission: ThemeSubmission,
    ) -> Result<CommunityTheme, ApiError>;

    /// The sections the integration plugins turned on fill, in the order
    /// their manifests list them. Changes with `Table::Plugins`.
    async fn plugin_panels(&self) -> Result<Vec<PluginPanel>, ApiError>;

    /// What one of [`Self::plugin_panels`] shows for `target` now; nothing to
    /// show is an empty list.
    async fn render_plugin_panel(
        &self,
        plugin: String,
        id: String,
        target: PanelTarget,
    ) -> Result<Vec<PanelBlock>, ApiError>;
}

/// Kopuzer hub account authentication, passkeys, and linked devices.
#[async_trait::async_trait]
pub trait HubApi: Send + Sync {
    async fn hub_status(&self) -> Result<HubStatus, ApiError>;

    async fn hub_register(
        &self,
        email: String,
        password: String,
        display_name: String,
    ) -> Result<HubAuthResult, ApiError>;

    async fn hub_login(&self, email: String, password: String) -> Result<HubAuthResult, ApiError>;

    /// Desktop browser OAuth flow with PKCE and a local loopback callback handled by the daemon.
    async fn hub_oauth_login(&self, provider: HubOauthProvider) -> Result<HubAuthResult, ApiError>;

    async fn hub_begin_oauth(
        &self,
        provider: HubOauthProvider,
        redirect_uri: String,
        code_challenge: String,
    ) -> Result<HubOauthStart, ApiError>;

    async fn hub_complete_oauth(
        &self,
        request: HubOauthCompleteRequest,
    ) -> Result<HubAuthResult, ApiError>;

    async fn hub_begin_passkey_registration(
        &self,
        passkey_name: String,
    ) -> Result<HubPasskeyChallenge, ApiError>;

    async fn hub_finish_passkey_registration(
        &self,
        challenge_id: String,
        passkey_name: String,
        credential_json: String,
    ) -> Result<HubPasskeyInfo, ApiError>;

    async fn hub_begin_passkey_login(
        &self,
        email: Option<String>,
    ) -> Result<HubPasskeyChallenge, ApiError>;

    async fn hub_finish_passkey_login(
        &self,
        challenge_id: String,
        credential_json: String,
    ) -> Result<HubAuthResult, ApiError>;

    async fn hub_list_passkeys(&self) -> Result<Vec<HubPasskeyInfo>, ApiError>;

    async fn hub_delete_passkey(&self, passkey_id: String) -> Result<(), ApiError>;

    async fn hub_logout(&self) -> Result<(), ApiError>;

    async fn hub_list_devices(&self) -> Result<Vec<HubDeviceInfo>, ApiError>;

    async fn hub_revoke_device(&self, device_id: String) -> Result<(), ApiError>;

    async fn jam_status(&self) -> Result<JamStatus, ApiError>;

    async fn jam_create(
        &self,
        name: String,
        policy: JamControlPolicy,
        seed_current_queue: bool,
    ) -> Result<JamRoomState, ApiError>;

    async fn jam_join(&self, invite_code: String) -> Result<JamRoomState, ApiError>;

    async fn jam_leave(&self) -> Result<(), ApiError>;

    async fn jam_set_playback(
        &self,
        current_index: u32,
        playing: bool,
        position_ms: u64,
    ) -> Result<(), ApiError>;

    async fn jam_enqueue(&self, track_keys: Vec<String>, play_next: bool) -> Result<(), ApiError>;

    async fn jam_remove_track(&self, entry_id: String) -> Result<(), ApiError>;

    async fn hub_sync_status(&self) -> Result<HubSyncStatus, ApiError>;

    async fn hub_sync_now(&self) -> Result<HubSyncStatus, ApiError>;

    async fn hub_account_key_status(&self) -> Result<HubAccountKeyStatus, ApiError>;

    /// Make a fresh key on the account's first device; refused when one exists.
    async fn hub_create_account_key(&self) -> Result<HubAccountKeyStatus, ApiError>;

    /// Take the key from a recovery code another device exported.
    async fn hub_import_account_key(&self, code: String) -> Result<HubAccountKeyStatus, ApiError>;

    /// The recovery code for this device's key.
    async fn hub_export_account_key(&self) -> Result<String, ApiError>;
}

/// Subscribe to the state stream. Every subscriber gets every event from the
/// moment of subscription; a snapshot fetch plus this stream is the complete
/// synchronization story.
pub trait EventApi: Send + Sync {
    fn events(&self) -> EventStream;
}

/// Everything a frontend can ask of a daemon.
///
/// Split by domain so each implementor writes one `impl` block per group
/// instead of one that grows without bound; consumers still hold a single
/// `Arc<dyn KopuzApi>` and call any method on it.
pub trait KopuzApi:
    PlayerApi
    + LibraryApi
    + PlaylistApi
    + ArtworkApi
    + JobApi
    + SourceApi
    + ConfigApi
    + PrefsApi
    + PluginApi
    + HubApi
    + EventApi
    + Send
    + Sync
{
}

impl<T> KopuzApi for T where
    T: PlayerApi
        + LibraryApi
        + PlaylistApi
        + ArtworkApi
        + JobApi
        + SourceApi
        + ConfigApi
        + PrefsApi
        + PluginApi
        + HubApi
        + EventApi
        + Send
        + Sync
        + ?Sized
{
}

/// The sub-traits, for code holding a concrete implementor rather than a
/// `dyn KopuzApi` -- a method is only callable with its own trait in scope.
pub mod prelude {
    pub use super::{
        ArtworkApi, ConfigApi, EventApi, HubApi, JobApi, KopuzApi, LibraryApi, PlayerApi,
        PlaylistApi, PluginApi, PrefsApi, SourceApi,
    };
}

#[cfg(test)]
mod handshake_tests {
    use super::*;

    struct Daemon(Result<u32, ApiError>);

    #[async_trait::async_trait]
    impl ConfigApi for Daemon {
        async fn config(&self) -> Result<ConfigView, ApiError> {
            unreachable!()
        }
        async fn edit_config(&self, _: Vec<SettingsEdit>) -> Result<EditReport, ApiError> {
            unreachable!()
        }
        async fn preview_equalizer(&self, _: config::EqualizerSettings) -> Result<(), ApiError> {
            unreachable!()
        }
        async fn preview_replay_gain(&self, _: config::ReplayGainSettings) -> Result<(), ApiError> {
            unreachable!()
        }
        async fn daemon_status(&self) -> Result<DaemonStatus, ApiError> {
            self.0.clone().map(|proto_revision| DaemonStatus {
                proto_revision,
                ..Default::default()
            })
        }
    }

    #[tokio::test]
    async fn only_a_daemon_on_this_revision_is_ready() {
        let ready = Daemon(Ok(WIRE_REVISION)).handshake().await.unwrap();
        assert!(matches!(ready, Handshake::Ready(_)));

        for daemon in [0, WIRE_REVISION + 1] {
            assert_eq!(
                Daemon(Ok(daemon)).handshake().await.unwrap(),
                Handshake::Mismatched {
                    daemon,
                    client: WIRE_REVISION
                }
            );
        }
    }

    /// A status that never arrived proves nothing, so it is the caller's error, not a match.
    #[tokio::test]
    async fn a_failed_status_is_an_error_not_a_match() {
        let gone = ApiError::new(ErrorCode::DaemonGone, "gone");

        let result = Daemon(Err(gone.clone())).handshake().await;

        assert_eq!(result, Err(gone));
    }
}
