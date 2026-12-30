//! Sources as a frontend sees them: what is configured, which one is active,
//! and what each can do.
//!
//! A frontend never constructs a media source, and never names one. It reads
//! these rows to decide which affordances to render -- a delete button, a tag
//! editor, a discover tab -- renders the field lists the daemon publishes to
//! configure them, and calls the mutating methods to change what is
//! configured. No credential ever appears here; the daemon holds them.

use crate::schema::{ChoiceOption, FieldSpec, FieldValue, Icon, Problem, Text};

/// How much of a playlist a source lets a client change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlaylistCapability {
    #[default]
    None,
    AddRemove,
    Reorder,
}

/// Whether artists are a view of the tracks held or the source's own
/// catalog. Decides, among other things, whether an artist with no photo may
/// borrow one of their album covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ArtistPresentation {
    #[default]
    Library,
    Remote,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AlbumPresentation {
    #[default]
    Standard,
    /// Albums are catalog entries the library holds only partially, so a
    /// detail view asks the source for the full listing.
    Remote,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FavoritesSyncMode {
    #[default]
    Instant,
    Paginated,
}

/// A catalog page a frontend can link to, opened with [`crate::CatalogItemKind::Page`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageEntry {
    pub id: String,
    pub label: Text,
    pub icon: Icon,
    /// Discover's landing previews this page as a row.
    pub landing: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFilter {
    pub id: String,
    pub label: Text,
}

/// What the active source supports. Every "should this button exist?" question
/// in a frontend is answered from here, so none of them branches on a service
/// name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceCapabilities {
    pub edit_tags: bool,
    pub delete_from_disk: bool,
    pub scan_folders: bool,
    /// Playlists live in folders.
    pub folders: bool,
    /// Its library is a directory tree to be picked from, not a catalog.
    pub browse_folders: bool,
    pub sync: bool,
    pub downloads: bool,
    pub rip_audio: bool,
    pub uploads: bool,
    pub storage_quota: bool,
    pub discover: bool,
    /// It takes a "stop recommending this" signal for a track.
    pub dont_recommend: bool,
    pub rate: bool,
    pub follow: bool,
    pub save: bool,
    pub remove_from_history: bool,
    /// A playlist has a description and a privacy `edit_playlist` can change.
    pub playlist_details: bool,
    pub track_radio: bool,
    pub playlist_radio: bool,
    /// The playlist holding the account's favorites; a playlist radio of it is the favorites radio.
    pub favorites_playlist: Option<String>,
    /// A playlist radio of it plays a random pick of what the source thinks the account likes.
    pub random_playlist: Option<String>,
    /// Playing a search result starts a track radio from it rather than
    /// queueing the results.
    pub search_radio: bool,
    /// It plays on devices of its own, which a client can list and move to.
    pub external_devices: bool,
    /// It plays through a browser on the host, not the engine.
    pub browser_playback: bool,
    /// Rows can have a music video cut, whose picture [`crate::PlayerApi::video`] serves.
    pub music_videos: bool,
    /// One sign-in holds several accounts a client can switch between.
    pub accounts: bool,
    /// It offers several formats per track, chosen by `stream_quality`.
    pub stream_quality: bool,
    /// Its listings mark explicit tracks, so `skip_explicit` has something to skip.
    pub explicit_flags: bool,
    /// It keeps a watch history, which `pause_watch_history` stops feeding.
    pub watch_history: bool,
    /// Every play of its tracks goes through kopuz, so kopuz's play counts are its whole listening history.
    pub complete_play_history: bool,
    /// The account can rate tracks and albums.
    pub ratings: bool,
    pub artist_info: bool,
    /// It lists internet radio stations.
    pub radio_stations: bool,
    /// It finds songs leading from one track to another.
    pub sonic_path: bool,
    pub album_radio: bool,
    pub artist_radio: bool,
    /// A mix of several tracks.
    pub mix_radio: bool,
    pub playlists: PlaylistCapability,
    pub artists: ArtistPresentation,
    pub albums: AlbumPresentation,
    pub favorites_sync: FavoritesSyncMode,
    /// The catalog pages it offers, in the order to list them.
    pub pages: Vec<PageEntry>,
    /// The filters its search takes, in the order to offer them.
    pub search_filters: Vec<SearchFilter>,
}

/// What making a source usable takes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SignInKind {
    /// Nothing: no account is involved, or one is signed in already.
    #[default]
    None,
    /// A username and a password, which the client collects.
    Password,
    /// A browser the daemon drives; the client only asks for it.
    Browser,
}

/// A service the daemon can be pointed at, and the form for adding one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceInfo {
    pub id: String,
    pub name: Text,
    /// One plain line on what it plays from, for a picker.
    pub summary: Text,
    pub icon: Icon,
    /// A colour to tint its rows with.
    pub accent: String,
    pub experimental: bool,
    /// Tagged as sponsored where sources are picked.
    pub sponsored: bool,
    pub fields: Vec<FieldSpec>,
}

/// Which service a configured source speaks, as much as a client needs: what
/// to call it and how to draw it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceRef {
    pub id: String,
    pub name: Text,
    pub icon: Icon,
    pub accent: String,
}

/// One configured source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceInfo {
    pub id: String,
    pub name: String,
    pub service: ServiceRef,
    pub active: bool,
    /// Whether the daemon holds usable credentials for it.
    pub authenticated: bool,
    /// What signing it in would take, where it is not signed in already.
    pub sign_in: SignInKind,
    /// What signing in *again* would take, whatever it holds now. Stored
    /// credentials go stale, and `sign_in` reads `None` once a source has any,
    /// so it cannot answer for a source that needs re-authenticating.
    pub reauth: SignInKind,
    pub capabilities: SourceCapabilities,
    /// The line under its name: an address, or whatever else identifies it.
    pub detail: Option<String>,
    /// Usable without an account.
    pub anonymous: bool,
    /// Its options, with the values it currently has.
    pub settings: Vec<FieldSpec>,
    /// Reachability is worth watching: the library lives across the network.
    pub needs_network: bool,
    /// Keeps working with the internet down: a folder library, or a server on this machine or its network.
    pub works_offline: bool,
    /// Every install has it, so it cannot be deleted.
    pub permanent: bool,
    /// Available only while the removable medium is inserted; offer to switch on discovery.
    pub temporary: bool,
    /// What the daemon's last probe found; `None` until it has probed this source.
    pub state: Option<crate::SourceState>,
    pub avatar: Option<crate::ArtworkRef>,
}

/// One account a source's sign-in can act as, such as a YouTube brand account.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceAccount {
    /// What to switch to; `None` is the signed-in account itself.
    pub id: Option<String>,
    pub name: String,
    pub handle: Option<String>,
    pub active: bool,
}

/// A source to create or update, as the answers to a [`ServiceInfo`]'s form.
/// `secrets` are write-only and never come back.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SourceDraft {
    pub id: Option<String>,
    pub name: String,
    pub service: String,
    pub values: Vec<FieldValue>,
    pub secrets: Vec<FieldValue>,
}

impl std::fmt::Debug for SourceDraft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SourceDraft")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("service", &self.service)
            .field("values", &self.values)
            .field(
                "secrets",
                &format_args!("<{} redacted>", self.secrets.len()),
            )
            .finish()
    }
}

/// What a draft would do if it were saved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftCheck {
    pub sign_in: SignInKind,
    pub problems: Vec<Problem>,
}

/// What trying an unsaved draft found; nothing is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftProbe {
    /// One per folder, in the order the draft lists them.
    Folders(Vec<FolderProbe>),
    Server(ServerProbe),
    /// There is nothing to reach before it is signed in, as with a streaming service.
    NotProbeable,
}

/// One folder of a folder-source draft.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderProbe {
    pub path: String,
    pub exists: bool,
    pub readable: bool,
    /// Audio files under it by the scanner's file-type rule; no tags are read.
    pub audio_files: u32,
    /// The count stopped early, at its cap or its time limit, so there are at least `audio_files`.
    pub at_least: bool,
}

/// What one request to a server draft's address answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerProbe {
    /// A success status.
    Reachable,
    /// No answer: the name did not resolve, the connection failed or it timed out.
    Unreachable,
    /// An answer that is not a success, such as 401 or 502.
    Status(u16),
}

/// Write-only: a secret a client obtained out of band. No response ever
/// contains these values.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct CredentialProvision {
    pub server_id: String,
    pub secret: String,
    pub user_id: Option<String>,
    pub browser: Option<String>,
}

impl std::fmt::Debug for CredentialProvision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CredentialProvision")
            .field("server_id", &self.server_id)
            .field("secret", &"<redacted>")
            .field("user_id", &self.user_id)
            .field("browser", &self.browser)
            .finish()
    }
}

/// Write-only username/password sign-in, for servers that take one.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SourceLoginRequest {
    pub server_id: String,
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for SourceLoginRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SourceLoginRequest")
            .field("server_id", &self.server_id)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .finish()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserSession {
    pub id: String,
    pub browser: String,
    pub profile: String,
    /// The account the browser itself is signed in to, where it says.
    pub account: Option<String>,
}

/// One entry when browsing a server's folder tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceFolderEntry {
    pub path: String,
    pub name: String,
}

/// How an integration is connected, once its fields are filled in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ConnectKind {
    /// Nothing to press: filling the fields in is the whole of it.
    #[default]
    None,
    /// The daemon opens a sign-in page and keeps what it returns.
    WebSignIn,
    /// The person picks one of [`BrowserProfile`]s already signed in to the
    /// service and the daemon takes the credential from it. The fields stay
    /// the manual route.
    BrowserProfile,
}

/// A profile of a browser on the daemon's machine. `id` is opaque: a client
/// hands it back to connect from that profile.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserProfile {
    pub id: String,
    pub browser: String,
    pub name: String,
}

/// Something configured per account rather than per source: a scrobbler, a
/// metadata service, a presence integration. Same shape as a service, so the
/// same renderer draws it; the credentials are never in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IntegrationInfo {
    pub id: String,
    pub name: Text,
    pub icon: Icon,
    pub configured: bool,
    pub connect: ConnectKind,
    pub fields: Vec<FieldSpec>,
}

/// What a running integration plugin shows right now: its sections of live
/// controls. The plugin chooses the words, so they are not translated.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IntegrationPanel {
    pub id: String,
    pub name: Text,
    pub sections: Vec<PanelSection>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PanelSection {
    /// Stable within the integration, such as a device's id; empty for the
    /// integration's own section.
    pub key: String,
    pub title: String,
    pub controls: Vec<PanelControl>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PanelControl {
    /// Stable within its section; acting names it.
    pub key: String,
    pub label: String,
    pub kind: PanelControlKind,
    /// A meter's level from 0 to 1, a toggle's 0 or 1, a slider's position.
    pub value: f32,
    /// A status line's words, or a choice's selected option.
    pub text: String,
    /// Also offered from the player, not only in settings.
    pub quick: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum PanelControlKind {
    /// A line of text.
    #[default]
    Status,
    /// A level from 0 to 1, redrawn as it changes.
    Meter,
    /// Pressing it acts with value 0.
    Button,
    Toggle,
    Slider {
        min: f32,
        max: f32,
        step: f32,
    },
    Choice {
        options: Vec<ChoiceOption>,
    },
}

/// One step of a connection test, in the order it ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionCheck {
    pub step: CheckStep,
    pub outcome: CheckOutcome,
    /// What the source answered, for a bug report. Not localized.
    pub detail: String,
}

/// What a connection test step looked at. A source runs the steps that apply
/// to it, so most report only a few.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStep {
    /// The service answers at all.
    Reach,
    /// The stored sign-in is still accepted.
    Session,
    /// A stream for the signed-in account.
    SignedInPlayback,
    /// A stream with no account.
    AnonymousPlayback,
    /// The token the service asks for when it doubts a request.
    PlaybackToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckOutcome {
    Passed,
    Failed,
    /// Did not apply, such as a signed-in step with no account.
    Skipped,
}

/// Maximum audio payload accepted by either daemon transport.
pub const MAX_MUSIC_UPLOAD_BYTES: usize = 500 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageQuota {
    pub used_bytes: u64,
    pub quota_bytes: u64,
    pub remaining_bytes: u64,
}

pub struct TrackUpload {
    pub source_id: String,
    pub filename: String,
    pub content: Vec<u8>,
    /// The id of an [`UploadAlbum`] to file the track into. `None` leaves
    /// the album to what the file's own tags say.
    pub album: Option<String>,
}

/// An album on the source that an upload can join.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadAlbum {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
}

/// Where an upload to a source can go.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UploadTargets {
    pub albums: Vec<UploadAlbum>,
    /// Whether the source takes an [`AlbumUpload`].
    pub new_albums: bool,
}

/// Several files sent together as one new album. Their sizes add up to no
/// more than [`MAX_MUSIC_UPLOAD_BYTES`].
pub struct AlbumUpload {
    pub source_id: String,
    pub title: String,
    pub artist: Option<String>,
    pub files: Vec<UploadFile>,
}

pub struct UploadFile {
    pub filename: String,
    pub content: Vec<u8>,
}
