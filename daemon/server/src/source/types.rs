use std::fmt;

use crate::stream::AudioFormat;

/// Why a media-source operation failed, classified so the UI can react
/// differently instead of pattern-matching opaque strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceError {
    Unsupported(&'static str),
    Connectivity,
    Auth,
    InvalidInput(String),
    Backend(String),
    /// The source answered, and the answer says why it will not serve this.
    Refused(Refusal, String),
}

/// Why a source refused a request, as far as its answer tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The account's session is no longer accepted.
    SessionExpired,
    /// The service wants proof this is not a bot, from this network.
    Challenged,
    /// Every way of asking was refused with nothing pointing at the account,
    /// the network or the item: an outage or a change on the service's side.
    ServiceRefused,
    /// No answer came back at all.
    Network,
    /// This item cannot be played: removed, private or region-locked.
    Unavailable,
    /// The account may not do this one thing; its sign-in is fine.
    NotAllowed,
}

impl SourceError {
    pub fn unsupported(op: &'static str) -> Self {
        SourceError::Unsupported(op)
    }

    /// A request that got no answer, not one the server refused.
    pub fn from_request(error: reqwest::Error) -> Self {
        if error.is_connect() || error.is_timeout() {
            SourceError::Connectivity
        } else {
            SourceError::Backend(error.without_url().to_string())
        }
    }

    /// A non-success HTTP status, where 401 and 403 mean the credentials were refused.
    pub fn from_status(status: reqwest::StatusCode, what: &str) -> Self {
        match status.as_u16() {
            401 | 403 => SourceError::Auth,
            _ => SourceError::Backend(format!("{what} failed: {status}")),
        }
    }
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SourceError::Unsupported(op) => write!(f, "this source doesn't support {op}"),
            SourceError::Connectivity => f.write_str("the server has no active connection"),
            SourceError::Auth => {
                f.write_str("this source isn't signed in - open Settings to re-sign in")
            }
            SourceError::InvalidInput(m) | SourceError::Backend(m) | SourceError::Refused(_, m) => {
                f.write_str(m)
            }
        }
    }
}

impl std::error::Error for SourceError {}

impl From<String> for SourceError {
    fn from(m: String) -> Self {
        SourceError::Backend(m)
    }
}

impl From<db::DbError> for SourceError {
    fn from(e: db::DbError) -> Self {
        SourceError::Backend(e.to_string())
    }
}

/// One batch of a radio. The cursor is opaque to everyone but the source that
/// issued it, and is stored with the queue so a restart picks the radio up.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RadioPage {
    pub tracks: Vec<reader::Track>,
    pub more: Option<String>,
    /// What picked the songs; none for a page that is not a radio or mix.
    pub basis: Option<MixBasis>,
}

impl RadioPage {
    pub fn last(tracks: Vec<reader::Track>) -> Self {
        Self {
            tracks,
            more: None,
            basis: None,
        }
    }
}

/// How a radio or mix found its songs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixBasis {
    /// Analysis of the audio itself.
    Sonic,
    /// Tags, listening data or a metadata service.
    Metadata,
}

/// What a mix starts from; each ref is an item id of that kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixSeed {
    Album,
    Artist,
    Tracks,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtistInfo {
    pub biography: Option<String>,
    pub image: Option<String>,
    pub similar: Vec<reader::ArtistCredit>,
    /// A page about the artist elsewhere.
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioStation {
    pub id: String,
    pub name: String,
    pub stream_url: String,
    pub homepage: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlaylistOps {
    None,
    AddRemove,
    Reorder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtistView {
    Library,
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FavoritesSync {
    Instant,
    Paginated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlbumType {
    Standard,
    YtMusic,
}

/// Which seeds a source can generate a radio/mix from. The two are separate
/// because backends implement them separately: the Subsonic API has a
/// song-seeded similar-songs call but nothing playlist-seeded, so a single flag
/// made the playlist cards offer an action that could only ever fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RadioSeeds {
    /// Backs [`MediaSource::start_radio`](super::MediaSource::start_radio).
    pub track: bool,
    /// Backs [`MediaSource::start_playlist_radio`](super::MediaSource::start_playlist_radio).
    pub playlist: bool,
    /// Playing a search result starts a radio from it instead of queueing the
    /// results: a catalog search is a list of unrelated matches, not an album.
    /// Needs `track`.
    pub search: bool,
    /// Backs [`MediaSource::start_mix`](super::MediaSource::start_mix) seeded from an album.
    pub album: bool,
    /// Backs [`MediaSource::start_mix`](super::MediaSource::start_mix) seeded from an artist.
    pub artist: bool,
    /// Backs [`MediaSource::start_mix`](super::MediaSource::start_mix) seeded from several tracks.
    pub tracks: bool,
}

impl RadioSeeds {
    /// No radio at all, the default for a source that overrides neither op.
    pub const NONE: Self = Self {
        track: false,
        playlist: false,
        search: false,
        album: false,
        artist: false,
        tracks: false,
    };

    /// A song seed only, the Subsonic/OpenSubsonic shape.
    pub const TRACK: Self = Self {
        track: true,
        playlist: false,
        search: false,
        album: false,
        artist: false,
        tracks: false,
    };

    /// Both seeds, the catalog-remote shape.
    pub const ALL: Self = Self {
        track: true,
        playlist: true,
        search: false,
        album: false,
        artist: false,
        tracks: false,
    };
}

pub struct FavoritesPage {
    pub tracks: Vec<reader::Track>,
    pub next: Option<String>,
}

pub struct PlaylistPage {
    pub tracks: Vec<reader::Track>,
    pub next: Option<String>,
    /// Set on the first page, by sources that read a header.
    pub header: Option<crate::ytmusic::discover::BrowsePage>,
}

/// Account actions beyond favorites, each backing an optional `MediaSource` op.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LibraryActions {
    pub rate: bool,
    pub follow: bool,
    pub save: bool,
    pub remove_from_history: bool,
    pub playlist_details: bool,
}

impl LibraryActions {
    pub const NONE: Self = Self {
        rate: false,
        follow: false,
        save: false,
        remove_from_history: false,
        playlist_details: false,
    };

    pub const ALL: Self = Self {
        rate: true,
        follow: true,
        save: true,
        remove_from_history: true,
        playlist_details: true,
    };
}

/// A field left `None` keeps its value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlaylistDetails {
    pub name: Option<String>,
    pub description: Option<String>,
    pub privacy: Option<crate::ytmusic::discover::Privacy>,
}

/// What looking one artist up found: a photo, and the name the source's own record gives when the lookup went by id.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ArtistLookup {
    pub image: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemotePlayRecord {
    pub track_key: String,
    pub count: u64,
    pub last_played_at: Option<i64>,
}

#[derive(Default)]
pub struct LibrarySnapshot {
    pub albums: Vec<reader::Album>,
    pub tracks: Vec<reader::Track>,
    /// The source's own artist listing, with each photo URL it has.
    pub artists: Vec<(reader::ArtistCredit, Option<String>)>,
    /// What the server reports per track for the account: plays and ratings.
    pub track_stats: Vec<db::ServerTrackStats>,
    /// Server-side play counts and timestamps to blend into local listening logs.
    pub play_history: Vec<RemotePlayRecord>,
}

/// Parse an RFC 3339 / ISO-8601 UTC or offset timestamp into Unix seconds.
pub(crate) fn parse_iso8601_unix(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let (date, rest) = raw.split_once(['T', 't', ' '])?;
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let (time_part, offset_secs) = if let Some(stripped) = rest.strip_suffix(['Z', 'z']) {
        (stripped, 0i64)
    } else if let Some(pos) = rest.rfind(['+', '-']) {
        let (time_part, tz) = rest.split_at(pos);
        let sign = if tz.starts_with('-') { -1i64 } else { 1i64 };
        let tz = &tz[1..];
        let (h, m) = tz.split_once(':').unwrap_or((tz, "0"));
        let tz_hours: i64 = h.parse().ok()?;
        let tz_mins: i64 = m.parse().ok()?;
        (time_part, sign * (tz_hours * 3600 + tz_mins * 60))
    } else {
        (rest, 0i64)
    };

    let time_no_frac = time_part.split('.').next()?;
    let mut time_parts = time_no_frac.split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next()?.parse().ok()?;
    let second: i64 = time_parts.next().unwrap_or("0").parse().ok()?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) || !(0..=60).contains(&second) {
        return None;
    }

    // Howard Hinnant's civil-from-days formula (inverse) for days since 1970-01-01.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    Some(days * 86_400 + hour * 3600 + minute * 60 + second - offset_secs)
}

/// Format Unix seconds as the ISO 8601 UTC `datePlayed` Jellyfin's model binder parses.
pub(crate) fn format_rfc3339_utc(unix_secs: i64) -> String {
    let days = unix_secs.div_euclid(86_400);
    let secs_of_day = unix_secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(month <= 2);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub edit_tags: bool,
    pub delete_from_disk: bool,
    pub scan_folders: bool,
    /// Playlists can be filed in folders.
    pub folders: bool,
    /// Its library is a directory tree to pick roots from, not a catalog.
    pub browse_folders: bool,
    /// It plays on devices of its own, which a client can list and move to.
    pub external_devices: bool,
    /// It plays through a browser on the host, not the engine.
    pub browser_playback: bool,
    /// One sign-in holds several accounts (YouTube brand accounts).
    pub accounts: bool,
    pub sync: bool,
    pub downloads: bool,
    pub uploads: bool,
    pub storage_quota: bool,
    pub discover: bool,
    /// The person can tell it to stop recommending a track — a negative
    /// signal to the source's recommender, not a library edit.
    pub dont_recommend: bool,
    /// Its tracks can have a music video cut, which plays with a picture.
    pub music_videos: bool,
    pub radio: RadioSeeds,
    /// It keeps a play queue of its own that other clients read and write.
    pub play_queue: bool,
    pub playlists: PlaylistOps,
    pub artist_view: ArtistView,
    pub albums: AlbumType,
    pub favorites_sync: FavoritesSync,
    pub account_avatar: bool,
    /// It offers several formats per track, chosen by [`config::StreamQuality`].
    pub stream_quality: bool,
    /// Its listings mark explicit tracks, so skipping them can work.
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
    /// Backs [`MediaSource::sonic_path`](super::MediaSource::sonic_path).
    pub sonic_path: bool,
    pub library_actions: LibraryActions,
}

/// `label` is a translation key, `icon` an icon class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogPageEntry {
    pub id: String,
    pub label: &'static str,
    pub icon: &'static str,
    /// Discover's landing previews this page as a row.
    pub landing: bool,
}

/// `label` is a translation key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchFilterEntry {
    pub id: &'static str,
    pub label: &'static str,
}

/// One account a sign-in can act as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceAccount {
    /// `None` for the signed-in account itself.
    pub id: Option<String>,
    pub name: String,
    pub handle: Option<String>,
    pub active: bool,
}

/// One step of a connection test. Mirrors `api::ConnectionCheck`, which this
/// crate does not depend on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub step: CheckStep,
    pub outcome: CheckOutcome,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStep {
    Reach,
    Session,
    SignedInPlayback,
    AnonymousPlayback,
    PlaybackToken,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckOutcome {
    Passed,
    Failed,
    Skipped,
}

impl Check {
    pub fn of<T>(
        step: CheckStep,
        result: Result<T, String>,
        detail: impl FnOnce(T) -> String,
    ) -> Self {
        match result {
            Ok(value) => Check {
                step,
                outcome: CheckOutcome::Passed,
                detail: detail(value),
            },
            Err(error) => Check {
                step,
                outcome: CheckOutcome::Failed,
                detail: error,
            },
        }
    }

    pub fn skipped(step: CheckStep, why: &str) -> Self {
        Check {
            step,
            outcome: CheckOutcome::Skipped,
            detail: why.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthOutcome {
    Valid,
    Expired,
    Unreachable,
}

/// What [`super::MediaSource::open_stream`] found for an item.
pub enum Opened {
    /// A seekable protocol-native stream.
    Native(Box<dyn symphonia::core::io::MediaSource>),
    /// The stream it resolved to learn the above, so the load need not ask again.
    Resolved(StreamInfo),
    /// Nothing: the load resolves the stream itself.
    Unopened,
}

pub struct StreamInfo {
    pub url: String,
    /// A community plugin's hosts, which every fetch of `url` is held to.
    pub guard: Option<utils::http::Guard>,
    pub format: Option<(AudioFormat, bool)>,
    pub user_agent: Option<String>,
    pub duration_secs: Option<u64>,
    pub bitrate: Option<u32>,
    pub content_length: Option<u64>,
    pub loudness_db: Option<f32>,
}

/// A picture-only stream, fetched by range. The URL is the source's and is
/// never handed to a frontend.
#[derive(Debug, Clone)]
pub struct VideoStream {
    pub url: String,
    pub content_type: String,
    pub user_agent: Option<String>,
    pub content_length: Option<u64>,
}

pub struct PlaylistMeta {
    pub id: String,
    pub name: String,
    pub image_tag: Option<String>,
}

/// What kind of release a source files an album as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseKind {
    Album,
    Single,
    Ep,
    Audiobook,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteAlbum {
    pub browse_id: String,
    pub title: String,
    pub artist: Option<String>,
    pub artist_id: Option<String>,
    pub year: Option<String>,
    /// The kind the source reports; `None` when it reports none it names.
    pub kind: Option<ReleaseKind>,
    pub description: Option<String>,
    pub thumbnail: Option<String>,
    pub audio_playlist_id: Option<String>,
    pub tracks: Vec<reader::Track>,
    pub actions: crate::ytmusic::discover::ItemActions,
}

impl From<crate::ytmusic::discover::YtAlbum> for RemoteAlbum {
    fn from(a: crate::ytmusic::discover::YtAlbum) -> Self {
        Self {
            browse_id: a.browse_id,
            title: a.title,
            artist: a.artist,
            artist_id: a.artist_id,
            year: a.year,
            kind: a.kind,
            description: a.description,
            thumbnail: a.thumbnail,
            audio_playlist_id: a.audio_playlist_id,
            tracks: a.tracks,
            actions: a.actions,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageQuota {
    pub used_bytes: u64,
    pub quota_bytes: u64,
    pub remaining_bytes: u64,
}

/// An album on the source that an upload can join.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadAlbum {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
}

/// Where an upload can go.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UploadTargets {
    pub albums: Vec<UploadAlbum>,
    /// Whether [`super::MediaSource::upload_album`] is supported.
    pub new_albums: bool,
}

pub struct UploadFile {
    pub filename: String,
    pub content: Vec<u8>,
}

pub struct RemotePlayQueue {
    pub tracks: Vec<reader::Track>,
    /// The playing track's item id, matched against `tracks[i].id.key()`.
    pub current_id: Option<String>,
    pub position_ms: u64,
    pub changed_by: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iso8601_utc_and_offset_timestamps() {
        assert_eq!(parse_iso8601_unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_iso8601_unix("2025-03-14T15:09:26.1234567Z"),
            Some(1_741_964_966)
        );
        assert_eq!(
            parse_iso8601_unix("2025-03-14T18:09:26+03:00"),
            Some(1_741_964_966)
        );
        assert_eq!(
            parse_iso8601_unix("2025-03-14T10:09:26-05:00"),
            Some(1_741_964_966)
        );
        assert_eq!(parse_iso8601_unix("not-a-timestamp"), None);
    }

    #[test]
    fn formats_compact_utc_for_jellyfin_date_played() {
        assert_eq!(format_rfc3339_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_rfc3339_utc(1_741_964_966), "2025-03-14T15:09:26Z");
    }
}
