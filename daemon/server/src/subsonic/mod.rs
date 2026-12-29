//! Subsonic and OpenSubsonic REST API client.

pub mod stats;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use config::{MusicService, ReplayGainInfo, StreamQuality};
use rand::{RngExt, distr::Alphanumeric};
use reader::{ArtistCredit, CoverRef, Track, TrackId};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::sync::OnceCell;

use crate::source::{MixBasis, SourceError};

fn shared_http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        utils::http::builder()
            .connect_timeout(Duration::from_secs(10))
            .redirect(legacy_safe_redirect_policy())
            .build()
            .unwrap_or_else(|_| utils::http::client())
    })
}

pub fn legacy_https_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        utils::http::builder()
            .connect_timeout(Duration::from_secs(10))
            .redirect(https_only_redirect_policy())
            .build()
            .unwrap_or_else(|_| utils::http::client())
    })
}

pub fn url_has_legacy_password(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    if !parsed.path().contains("/rest/") {
        return false;
    }
    let mut has_user = false;
    let mut has_password = false;
    let mut has_version = false;
    let mut has_client = false;
    for (key, value) in parsed.query_pairs() {
        if value.is_empty() {
            continue;
        }
        match key.as_ref() {
            "u" => has_user = true,
            "p" => has_password = true,
            "v" => has_version = true,
            "c" => has_client = true,
            _ => {}
        }
    }
    has_user && has_password && has_version && has_client
}

fn https_only_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("too many redirects");
        }
        if !attempt.url().scheme().eq_ignore_ascii_case("https") {
            return attempt.error("refusing non-https redirect for legacy Subsonic auth");
        }
        attempt.follow()
    })
}

pub fn legacy_safe_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("too many redirects");
        }
        let carries_legacy = url_has_legacy_password(attempt.url().as_str())
            || attempt
                .previous()
                .iter()
                .any(|prev| url_has_legacy_password(prev.as_str()));
        if carries_legacy && !attempt.url().scheme().eq_ignore_ascii_case("https") {
            return attempt.error("refusing non-https redirect for legacy Subsonic auth");
        }
        attempt.follow()
    })
}

pub fn is_token_auth_error_41_body(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(text)
        && value
            .pointer("/subsonic-response/error/code")
            .and_then(serde_json::Value::as_i64)
            == Some(41)
    {
        return true;
    }
    text.contains("<subsonic-response")
        && (text.contains("code=\"41\"") || text.contains("code='41'"))
}

pub fn mark_legacy_auth(base_url: &str) -> bool {
    remember_legacy_auth(base_url)
}

fn extension_cache() -> &'static Mutex<HashMap<String, OpenSubsonicExtensions>> {
    static CACHE: OnceLock<Mutex<HashMap<String, OpenSubsonicExtensions>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn legacy_auth_cache() -> &'static Mutex<HashSet<String>> {
    static CACHE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashSet::new()))
}

fn allows_legacy_auth(base_url: &str) -> bool {
    reqwest::Url::parse(base_url.trim()).is_ok_and(|url| url.scheme().eq_ignore_ascii_case("https"))
}

pub fn uses_legacy_auth(base_url: &str) -> bool {
    let base_url = base_url.trim_end_matches('/');
    allows_legacy_auth(base_url)
        && legacy_auth_cache()
            .lock()
            .is_ok_and(|cache| cache.contains(base_url))
}

fn remember_legacy_auth(base_url: &str) -> bool {
    let base_url = base_url.trim_end_matches('/');
    if !allows_legacy_auth(base_url) {
        return false;
    }
    if let Ok(mut cache) = legacy_auth_cache().lock() {
        cache.insert(base_url.to_string());
    }
    true
}

const SUBSONIC_API_VERSION: &str = "1.16.1";
const CLIENT_NAME: &str = "kopuz";

/// Budget for an ordinary library call, which the server answers out of its own
/// database.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);

/// Budget for the similar-songs call. Navidrome answers it from its metadata
/// agents, and when no agent has track-level similarity it falls back to one
/// `getSimilarArtists` lookup plus a sequential top-songs lookup per similar
/// artist, each a live Last.fm round trip on its own 10s budget.
const SIMILAR_SONGS_TIMEOUT: Duration = Duration::from_secs(90);

/// The OpenSubsonic extension that exposes analysis-backed similarity. A server
/// advertises it only when something implements it (on Navidrome, the
/// AudioMuse-AI plugin); the endpoints return a bare 404 otherwise, so it has to
/// be asked for rather than attempted.
const SONIC_SIMILARITY_EXTENSION: &str = "sonicSimilarity";
const FORM_POST_EXTENSION: &str = "formPost";
const INDEX_BASED_QUEUE_EXTENSION: &str = "indexBasedQueue";

/// How many songs a single `updatePlaylist` batch adds.
const PLAYLIST_ADD_BATCH: usize = 100;

#[derive(Debug, Deserialize)]
struct SubsonicEnvelope<T> {
    #[serde(rename = "subsonic-response")]
    response: SubsonicResponse<T>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicResponse<T> {
    status: String,
    #[serde(default, rename = "type")]
    server_type: Option<String>,
    #[serde(default)]
    server_version: Option<String>,
    #[serde(default)]
    open_subsonic: Option<bool>,
    #[serde(default)]
    error: Option<SubsonicError>,
    #[serde(flatten)]
    data: T,
}

#[derive(Debug, Deserialize)]
struct SubsonicError {
    code: i32,
    message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenSubsonicExtensions {
    pub sonic_similarity: bool,
    pub form_post: bool,
    pub index_based_queue: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerInfo {
    pub server_type: Option<String>,
    pub server_version: Option<String>,
    pub open_subsonic: bool,
}

pub struct SubsonicClient {
    http: reqwest::Client,
    base_url: String,
    pub(crate) bandcamp: bool,
    username: String,
    password: String,
    legacy_auth: AtomicBool,
    /// Memoized OpenSubsonic extension probe.
    extensions: OnceCell<OpenSubsonicExtensions>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicAlbum {
    pub id: String,
    pub name: String,
    pub artist: Option<String>,
    pub artist_id: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u16>,
    pub cover_art: Option<String>,
    #[serde(default)]
    pub release_types: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicAlbumDetail {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub artist: Option<String>,
    pub artist_id: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u16>,
    pub cover_art: Option<String>,
    #[serde(default)]
    pub release_types: Vec<String>,
    #[serde(default)]
    pub song: Vec<SubsonicSong>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicAlbumInfo {
    pub notes: Option<String>,
    pub large_image_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicSong {
    pub id: String,
    pub title: String,
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub artist: Option<String>,
    /// Sent by Subsonic and OpenSubsonic both; absent on a tagless server.
    pub artist_id: Option<String>,
    /// OpenSubsonic only: each artist the song credits, in billing order, where
    /// `artist` holds the joined display string ("A feat. B").
    #[serde(default)]
    pub artists: Vec<SubsonicArtistRef>,
    pub duration: Option<u64>,
    pub bit_rate: Option<u32>,
    pub sampling_rate: Option<u32>,
    /// OpenSubsonic only, and absent or 0 for lossy files.
    pub bit_depth: Option<u32>,
    /// OpenSubsonic only; 0 when unknown.
    pub bpm: Option<u32>,
    pub track: Option<u32>,
    pub disc_number: Option<u32>,
    pub cover_art: Option<String>,
    pub replay_gain: Option<SubsonicReplayGain>,
    pub play_count: Option<u32>,
    /// ISO-8601 time of the account's last play.
    pub played: Option<String>,
    pub user_rating: Option<u32>,
    /// OpenSubsonic: `"explicit"` / `"clean"` / absent.
    pub explicit_status: Option<String>,
    pub music_brainz_id: Option<String>,
}

/// One entry of an OpenSubsonic song's `artists` list.
#[derive(Debug, Clone, Deserialize)]
pub struct SubsonicArtistRef {
    #[serde(default)]
    pub id: String,
    pub name: String,
}

/// The OpenSubsonic `replayGain` object. `baseGain` is deliberately unread:
/// it exists for Ogg Opus output gain, which the decode worker already applies.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicReplayGain {
    pub track_gain: Option<f32>,
    pub album_gain: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_peak: Option<f32>,
}

impl SubsonicSong {
    pub fn last_played(&self) -> Option<i64> {
        self.played.as_deref().and_then(stats::unix_secs)
    }

    pub fn rating(&self) -> Option<u8> {
        stats::stars(self.user_rating)
    }

    pub fn replay_gain(&self) -> ReplayGainInfo {
        let Some(gain) = &self.replay_gain else {
            return ReplayGainInfo::default();
        };
        ReplayGainInfo {
            track_gain_db: gain.track_gain.filter(|db| db.is_finite()),
            track_peak: gain
                .track_peak
                .filter(|peak| peak.is_finite() && *peak > 0.0),
            album_gain_db: gain.album_gain.filter(|db| db.is_finite()),
            album_peak: gain
                .album_peak
                .filter(|peak| peak.is_finite() && *peak > 0.0),
            loudness_db: None,
        }
    }

    pub fn is_explicit(&self) -> bool {
        self.explicit_status
            .as_deref()
            .is_some_and(|status| status.eq_ignore_ascii_case("explicit"))
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicPlaylist {
    pub id: String,
    pub name: String,
    pub cover_art: Option<String>,
}

/// Songs like a seed, and which kind of lookup found them.
pub struct Similar {
    pub songs: Vec<SubsonicSong>,
    /// None when the server has no analysis-backed similarity to compare with.
    pub basis: Option<MixBasis>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicArtist {
    pub id: String,
    pub name: String,
    pub cover_art: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicArtistDetail {
    pub id: String,
    pub name: String,
    pub cover_art: Option<String>,
    #[serde(default)]
    pub album: Vec<SubsonicAlbum>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicArtistInfo {
    pub biography: Option<String>,
    pub last_fm_url: Option<String>,
    pub medium_image_url: Option<String>,
    pub large_image_url: Option<String>,
    #[serde(default)]
    pub similar_artist: Vec<SubsonicArtist>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicGenre {
    pub value: String,
    #[serde(default)]
    pub song_count: u64,
    #[serde(default)]
    pub album_count: u64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmptyData {}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArtistIndex {
    #[serde(default)]
    artist: Vec<SubsonicArtist>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArtistsContainer {
    #[serde(default)]
    index: Vec<ArtistIndex>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetArtistsData {
    #[serde(default)]
    artists: ArtistsContainer,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetArtistData {
    #[serde(default)]
    artist: Option<SubsonicArtistDetail>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetArtistInfo2Data {
    #[serde(default)]
    artist_info2: Option<SubsonicArtistInfo>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlbumList2Container {
    #[serde(default)]
    album: Vec<SubsonicAlbum>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetAlbumList2Data {
    #[serde(default, rename = "albumList2")]
    album_list2: AlbumList2Container,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetAlbumData {
    #[serde(default)]
    album: Option<SubsonicAlbumDetail>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetAlbumInfo2Data {
    #[serde(default)]
    album_info: Option<SubsonicAlbumInfo>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchResult3 {
    #[serde(default)]
    song: Vec<SubsonicSong>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Search3Data {
    #[serde(default)]
    search_result3: SearchResult3,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenresContainer {
    #[serde(default)]
    genre: Vec<SubsonicGenre>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetGenresData {
    #[serde(default)]
    genres: GenresContainer,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SongsContainer {
    #[serde(default)]
    song: Vec<SubsonicSong>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetSongsByGenreData {
    #[serde(default)]
    songs_by_genre: SongsContainer,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetTopSongsData {
    #[serde(default)]
    top_songs: SongsContainer,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistsContainer {
    #[serde(default)]
    playlist: Vec<SubsonicPlaylist>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetPlaylistsData {
    #[serde(default)]
    playlists: PlaylistsContainer,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistEntriesContainer {
    #[serde(default)]
    entry: Vec<SubsonicSong>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetPlaylistData {
    #[serde(default)]
    playlist: Option<PlaylistEntriesContainer>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StarredSongsContainer {
    #[serde(default)]
    song: Vec<SubsonicSong>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetStarred2Data {
    #[serde(default)]
    starred2: Option<StarredSongsContainer>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistCreationData {
    #[serde(default)]
    playlist: Option<SubsonicPlaylist>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SimilarSongsContainer {
    #[serde(default)]
    song: Vec<SubsonicSong>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicPlayQueue {
    pub current: Option<String>,
    pub current_index: Option<usize>,
    pub position: Option<u64>,
    pub changed_by: Option<String>,
    #[serde(default)]
    pub entry: Vec<SubsonicSong>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetSimilarSongsData {
    #[serde(default)]
    similar_songs: Option<SimilarSongsContainer>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetSongData {
    #[serde(default)]
    song: Option<SubsonicSong>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SonicMatch {
    entry: SubsonicSong,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetSonicSimilarTracksData {
    #[serde(default)]
    sonic_match: Vec<SonicMatch>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenSubsonicExtension {
    name: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetOpenSubsonicExtensionsData {
    #[serde(default)]
    open_subsonic_extensions: Vec<OpenSubsonicExtension>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicRadioStation {
    pub id: String,
    pub name: String,
    pub stream_url: String,
    pub home_page_url: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InternetRadioStationsContainer {
    #[serde(default)]
    internet_radio_station: Vec<SubsonicRadioStation>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetInternetRadioStationsData {
    #[serde(default)]
    internet_radio_stations: Option<InternetRadioStationsContainer>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetPlayQueueData {
    #[serde(default)]
    play_queue: Option<SubsonicPlayQueue>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetPlayQueueByIndexData {
    #[serde(default)]
    play_queue_by_index: Option<SubsonicPlayQueue>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicUser {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub jukebox_role: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GetUserData {
    #[serde(default)]
    user: Option<SubsonicUser>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicJukeboxStatus {
    pub current_index: Option<i32>,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub gain: f32,
    pub position: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsonicJukeboxPlaylist {
    pub current_index: Option<i32>,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub gain: f32,
    pub position: Option<u64>,
    #[serde(default)]
    pub entry: Vec<SubsonicSong>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JukeboxStatusData {
    #[serde(default)]
    jukebox_status: SubsonicJukeboxStatus,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JukeboxPlaylistData {
    #[serde(default)]
    jukebox_playlist: SubsonicJukeboxPlaylist,
}

impl SubsonicClient {
    pub fn new(base_url: &str, username: &str, password: &str) -> Self {
        let base_url = base_url.trim_end_matches('/');
        let bandcamp = reqwest::Url::parse(base_url).is_ok_and(|url| {
            matches!(url.host_str(), Some("bandcamp.com" | "www.bandcamp.com"))
                && url.path() == "/api/subsonic"
        });
        Self {
            http: shared_http().clone(),
            base_url: base_url.to_string(),
            bandcamp,
            username: username.to_string(),
            password: if password.is_empty() {
                "__missing_subsonic_secret__".to_string()
            } else {
                password.to_string()
            },
            legacy_auth: AtomicBool::new(uses_legacy_auth(base_url)),
            extensions: OnceCell::new(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    pub fn password(&self) -> &str {
        &self.password
    }

    pub async fn ping(&self) -> Result<(), SourceError> {
        self.call::<EmptyData>("ping.view", Vec::new())
            .await
            .map(|_| ())
    }

    pub async fn server_info(&self) -> Result<ServerInfo, SourceError> {
        let response = self
            .call_envelope::<EmptyData>("ping.view", Vec::new(), DEFAULT_TIMEOUT, false)
            .await?;
        Ok(ServerInfo {
            server_type: response.server_type,
            server_version: response.server_version,
            open_subsonic: response.open_subsonic.unwrap_or(false),
        })
    }

    /// What the server advertises. Only an answer is kept, a plain Subsonic server's refusal included: a probe
    /// that failed, say on a timeout, reads as no extensions this once and is asked again next time, rather than
    /// turning them off for the session.
    pub async fn extensions(&self) -> &OpenSubsonicExtensions {
        static NONE: OpenSubsonicExtensions = OpenSubsonicExtensions {
            sonic_similarity: false,
            form_post: false,
            index_based_queue: false,
        };
        let probe: Result<&OpenSubsonicExtensions, SourceError> = self
            .extensions
            .get_or_try_init(|| async {
                if let Ok(cache) = extension_cache().lock()
                    && let Some(cached) = cache.get(&self.base_url)
                {
                    return Ok(cached.clone());
                }
                let resolved = match self
                    .call::<GetOpenSubsonicExtensionsData>(
                        "getOpenSubsonicExtensions.view",
                        Vec::new(),
                    )
                    .await
                {
                    Ok(data) => Ok(parse_extensions(&data.open_subsonic_extensions)),
                    // Plain Subsonic servers reject the endpoint with an API envelope error
                    // or HTTP 404/405/501 — cache "no extensions" so we stop re-probing.
                    Err(SourceError::Backend(message))
                        if is_missing_extensions_endpoint(&message) =>
                    {
                        Ok(OpenSubsonicExtensions::default())
                    }
                    Err(e) => Err(e),
                }?;
                if let Ok(mut cache) = extension_cache().lock() {
                    cache.insert(self.base_url.clone(), resolved.clone());
                }
                Ok(resolved)
            })
            .await;
        match probe {
            Ok(extensions) => extensions,
            Err(e) => {
                tracing::debug!("OpenSubsonic extension probe failed: {e}");
                &NONE
            }
        }
    }

    async fn has_sonic_similarity(&self) -> bool {
        self.extensions().await.sonic_similarity
    }

    /// Songs to build a radio queue from, seeded by one song.
    ///
    /// Server-side audio analysis wins when the server has it: the
    /// `sonicSimilarity` extension answers from the server's own analysis of the
    /// library, which is both better matched and far quicker than the
    /// metadata-agent route. Everything else falls back to plain
    /// `getSimilarSongs`, which every Subsonic server since API 1.11.0 exposes.
    /// The basis is none on a server without the extension, so no hint shows there.
    pub async fn get_similar_songs(
        &self,
        song_id: &str,
        count: usize,
    ) -> Result<Similar, SourceError> {
        if !self.has_sonic_similarity().await {
            let songs = self.get_similar_songs_by_metadata(song_id, count).await?;
            return Ok(Similar { songs, basis: None });
        }

        match self.get_sonic_similar_tracks(song_id, count).await {
            Ok(songs) if !songs.is_empty() => {
                return Ok(Similar {
                    songs,
                    basis: Some(MixBasis::Sonic),
                });
            }
            Ok(_) => tracing::debug!("sonic similarity returned nothing for {song_id}"),
            Err(e) => tracing::warn!("sonic similarity failed for {song_id}: {e}"),
        }
        let songs = self.get_similar_songs_by_metadata(song_id, count).await?;
        Ok(Similar {
            songs,
            basis: Some(MixBasis::Metadata),
        })
    }

    /// OpenSubsonic `findSonicPath`: songs that step from one song to another, both included.
    pub async fn find_sonic_path(
        &self,
        from_id: &str,
        to_id: &str,
        count: usize,
    ) -> Result<Vec<SubsonicSong>, SourceError> {
        if !self.has_sonic_similarity().await {
            return Err(SourceError::unsupported("sonic path"));
        }

        let data = self
            .call_within::<GetSonicSimilarTracksData>(
                "findSonicPath.view",
                vec![
                    ("startSongId".to_string(), from_id.to_string()),
                    ("endSongId".to_string(), to_id.to_string()),
                    ("count".to_string(), count.to_string()),
                ],
                SIMILAR_SONGS_TIMEOUT,
            )
            .await?;
        Ok(data.sonic_match.into_iter().map(|m| m.entry).collect())
    }

    /// An artist's albums, as `getArtist` lists them.
    pub async fn get_artist_albums(
        &self,
        artist_id: &str,
    ) -> Result<Vec<SubsonicAlbum>, SourceError> {
        let data = self
            .call::<GetArtistData>(
                "getArtist.view",
                vec![("id".to_string(), artist_id.to_string())],
            )
            .await?;
        Ok(data.artist.map(|a| a.album).unwrap_or_default())
    }

    pub async fn get_album_list(
        &self,
        offset: usize,
        size: usize,
    ) -> Result<Vec<SubsonicAlbum>, SourceError> {
        self.get_album_list_by("alphabeticalByName", offset, size)
            .await
    }

    pub async fn get_album_list_by(
        &self,
        list_type: &str,
        offset: usize,
        size: usize,
    ) -> Result<Vec<SubsonicAlbum>, SourceError> {
        let data = self
            .call::<GetAlbumList2Data>(
                "getAlbumList2.view",
                vec![
                    ("type".to_string(), list_type.to_string()),
                    ("offset".to_string(), offset.to_string()),
                    ("size".to_string(), size.to_string()),
                ],
            )
            .await?;
        Ok(data.album_list2.album)
    }

    /// OpenSubsonic/Navidrome fast song dump using an empty `search3` query.
    pub async fn search_all_songs_page(
        &self,
        offset: usize,
        count: usize,
    ) -> Result<Vec<SubsonicSong>, SourceError> {
        let data = self
            .call::<Search3Data>(
                "search3.view",
                vec![
                    ("query".to_string(), String::new()),
                    ("artistCount".to_string(), "0".to_string()),
                    ("artistOffset".to_string(), "0".to_string()),
                    ("albumCount".to_string(), "0".to_string()),
                    ("albumOffset".to_string(), "0".to_string()),
                    ("songCount".to_string(), count.to_string()),
                    ("songOffset".to_string(), offset.to_string()),
                ],
            )
            .await?;
        Ok(data.search_result3.song)
    }

    pub async fn get_album_detail(
        &self,
        album_id: &str,
    ) -> Result<Option<SubsonicAlbumDetail>, SourceError> {
        let data = self
            .call::<GetAlbumData>(
                "getAlbum.view",
                vec![("id".to_string(), album_id.to_string())],
            )
            .await?;
        Ok(data.album)
    }

    pub async fn get_album_songs(&self, album_id: &str) -> Result<Vec<SubsonicSong>, SourceError> {
        Ok(self
            .get_album_detail(album_id)
            .await?
            .map(|a| a.song)
            .unwrap_or_default())
    }

    pub async fn get_album_info(
        &self,
        album_id: &str,
    ) -> Result<Option<SubsonicAlbumInfo>, SourceError> {
        let data = self
            .call::<GetAlbumInfo2Data>(
                "getAlbumInfo2.view",
                vec![("id".to_string(), album_id.to_string())],
            )
            .await?;
        Ok(data.album_info)
    }

    pub async fn get_artist(
        &self,
        artist_id: &str,
    ) -> Result<Option<SubsonicArtistDetail>, SourceError> {
        let data = self
            .call::<GetArtistData>(
                "getArtist.view",
                vec![("id".to_string(), artist_id.to_string())],
            )
            .await?;
        Ok(data.artist)
    }

    pub async fn get_artist_info(
        &self,
        artist_id: &str,
        count: usize,
    ) -> Result<Option<SubsonicArtistInfo>, SourceError> {
        let data = self
            .call::<GetArtistInfo2Data>(
                "getArtistInfo2.view",
                vec![
                    ("id".to_string(), artist_id.to_string()),
                    ("count".to_string(), count.to_string()),
                    ("includeNotPresent".to_string(), "false".to_string()),
                ],
            )
            .await?;
        Ok(data.artist_info2)
    }

    pub async fn get_top_songs(
        &self,
        artist_name: &str,
        count: usize,
    ) -> Result<Vec<SubsonicSong>, SourceError> {
        let data = self
            .call::<GetTopSongsData>(
                "getTopSongs.view",
                vec![
                    ("artist".to_string(), artist_name.to_string()),
                    ("count".to_string(), count.to_string()),
                ],
            )
            .await?;
        Ok(data.top_songs.song)
    }

    pub async fn get_genres(&self) -> Result<Vec<SubsonicGenre>, SourceError> {
        let data = self
            .call::<GetGenresData>("getGenres.view", Vec::new())
            .await?;
        Ok(data.genres.genre)
    }

    pub async fn get_songs_by_genre(
        &self,
        genre: &str,
        count: usize,
    ) -> Result<Vec<SubsonicSong>, SourceError> {
        let data = self
            .call::<GetSongsByGenreData>(
                "getSongsByGenre.view",
                vec![
                    ("genre".to_string(), genre.to_string()),
                    ("count".to_string(), count.to_string()),
                ],
            )
            .await?;
        Ok(data.songs_by_genre.song)
    }

    async fn get_sonic_similar_tracks(
        &self,
        song_id: &str,
        count: usize,
    ) -> Result<Vec<SubsonicSong>, SourceError> {
        let data = self
            .call_within::<GetSonicSimilarTracksData>(
                "getSonicSimilarTracks.view",
                vec![
                    ("id".to_string(), song_id.to_string()),
                    ("count".to_string(), count.to_string()),
                ],
                SIMILAR_SONGS_TIMEOUT,
            )
            .await?;
        Ok(data.sonic_match.into_iter().map(|m| m.entry).collect())
    }

    async fn get_similar_songs_by_metadata(
        &self,
        song_id: &str,
        count: usize,
    ) -> Result<Vec<SubsonicSong>, SourceError> {
        let data = self
            .call_within::<GetSimilarSongsData>(
                "getSimilarSongs.view",
                vec![
                    ("id".to_string(), song_id.to_string()),
                    ("count".to_string(), count.to_string()),
                ],
                SIMILAR_SONGS_TIMEOUT,
            )
            .await?;
        Ok(data.similar_songs.map(|s| s.song).unwrap_or_default())
    }

    pub async fn get_song(&self, song_id: &str) -> Result<Option<SubsonicSong>, SourceError> {
        let data = self
            .call::<GetSongData>(
                "getSong.view",
                vec![("id".to_string(), song_id.to_string())],
            )
            .await?;
        Ok(data.song)
    }

    pub async fn get_playlists(&self) -> Result<Vec<SubsonicPlaylist>, SourceError> {
        let data = self
            .call::<GetPlaylistsData>("getPlaylists.view", Vec::new())
            .await?;
        Ok(data.playlists.playlist)
    }

    pub async fn get_playlist_entries(
        &self,
        playlist_id: &str,
    ) -> Result<Vec<SubsonicSong>, SourceError> {
        let data = self
            .call::<GetPlaylistData>(
                "getPlaylist.view",
                vec![("id".to_string(), playlist_id.to_string())],
            )
            .await?;
        Ok(data.playlist.map(|p| p.entry).unwrap_or_default())
    }

    pub async fn create_playlist(
        &self,
        name: &str,
        item_ids: &[String],
    ) -> Result<String, SourceError> {
        let form_post = self.extensions().await.form_post;
        let use_post = form_post && item_ids.len() > 20;
        let (initial, rest) = if !use_post && item_ids.len() > PLAYLIST_ADD_BATCH {
            item_ids.split_at(PLAYLIST_ADD_BATCH)
        } else {
            (item_ids, &[][..])
        };

        let mut params = vec![("name".to_string(), name.to_string())];
        for item_id in initial {
            params.push(("songId".to_string(), item_id.clone()));
        }

        let data = self
            .call_with_method::<PlaylistCreationData>(
                "createPlaylist.view",
                params,
                DEFAULT_TIMEOUT,
                use_post,
            )
            .await?;
        let Some(playlist) = data.playlist else {
            return Err(SourceError::Backend(
                "Subsonic createPlaylist did not return a playlist id".to_string(),
            ));
        };
        if !rest.is_empty()
            && let Err(err) = self.add_to_playlist(&playlist.id, rest).await
        {
            if let Err(cleanup_err) = self.delete_playlist(&playlist.id).await {
                tracing::warn!(
                    playlist_id = %playlist.id,
                    %cleanup_err,
                    "failed to remove partially created Subsonic playlist"
                );
            }
            return Err(err);
        }
        Ok(playlist.id)
    }

    pub async fn update_playlist_details(
        &self,
        playlist_id: &str,
        name: Option<&str>,
        comment: Option<&str>,
        public: Option<bool>,
    ) -> Result<(), SourceError> {
        let mut params = vec![("playlistId".to_string(), playlist_id.to_string())];
        if let Some(name) = name {
            params.push(("name".to_string(), name.to_string()));
        }
        if let Some(comment) = comment {
            params.push(("comment".to_string(), comment.to_string()));
        }
        if let Some(public) = public {
            params.push(("public".to_string(), public.to_string()));
        }
        let use_post = self.extensions().await.form_post;
        self.call_with_method::<EmptyData>("updatePlaylist.view", params, DEFAULT_TIMEOUT, use_post)
            .await
            .map(|_| ())
    }

    pub async fn delete_playlist(&self, playlist_id: &str) -> Result<(), SourceError> {
        self.call::<EmptyData>(
            "deletePlaylist.view",
            vec![("id".to_string(), playlist_id.to_string())],
        )
        .await
        .map(|_| ())
    }

    pub async fn add_to_playlist(
        &self,
        playlist_id: &str,
        item_ids: &[String],
    ) -> Result<Vec<String>, SourceError> {
        let use_post = self.extensions().await.form_post && item_ids.len() > 20;
        let mut added = Vec::with_capacity(item_ids.len());
        for chunk in item_ids.chunks(PLAYLIST_ADD_BATCH) {
            let mut params = vec![("playlistId".to_string(), playlist_id.to_string())];
            for item_id in chunk {
                params.push(("songIdToAdd".to_string(), item_id.clone()));
            }
            self.call_with_method::<EmptyData>(
                "updatePlaylist.view",
                params,
                DEFAULT_TIMEOUT,
                use_post,
            )
            .await?;
            added.extend(chunk.iter().cloned());
        }
        Ok(added)
    }

    pub async fn remove_from_playlist(
        &self,
        playlist_id: &str,
        song_index: u32,
    ) -> Result<(), SourceError> {
        self.call::<EmptyData>(
            "updatePlaylist.view",
            vec![
                ("playlistId".to_string(), playlist_id.to_string()),
                ("songIndexToRemove".to_string(), song_index.to_string()),
            ],
        )
        .await
        .map(|_| ())
    }

    async fn remove_playlist_index_range(
        &self,
        playlist_id: &str,
        start_index: usize,
        end_index: usize,
    ) -> Result<(), SourceError> {
        // Remove tail batches first so earlier indices never shift mid-loop.
        for start in (start_index..end_index).step_by(PLAYLIST_ADD_BATCH).rev() {
            let end = (start + PLAYLIST_ADD_BATCH).min(end_index);
            let mut params = vec![("playlistId".to_string(), playlist_id.to_string())];
            for i in start..end {
                params.push(("songIndexToRemove".to_string(), i.to_string()));
            }
            self.call_with_method::<EmptyData>(
                "updatePlaylist.view",
                params,
                DEFAULT_TIMEOUT,
                false,
            )
            .await?;
        }
        Ok(())
    }

    pub async fn reorder_playlist(
        &self,
        playlist_id: &str,
        ordered_song_ids: &[&str],
        total_tracks: usize,
    ) -> Result<(), SourceError> {
        let use_post = self.extensions().await.form_post;
        if !use_post && total_tracks + ordered_song_ids.len() > PLAYLIST_ADD_BATCH {
            let remote_ids: Vec<String> = self
                .get_playlist_entries(playlist_id)
                .await?
                .into_iter()
                .map(|s| s.id)
                .collect();
            let remote_total = remote_ids.len();
            if remote_total != total_tracks {
                if remote_total > total_tracks
                    && remote_ids[total_tracks..]
                        .iter()
                        .map(String::as_str)
                        .eq(ordered_song_ids.iter().copied())
                {
                    return self
                        .remove_playlist_index_range(playlist_id, 0, total_tracks)
                        .await;
                }
                return Err(SourceError::Backend(
                    "playlist changed remotely during reorder".into(),
                ));
            }
            let mut appended = 0usize;
            for chunk in ordered_song_ids.chunks(PLAYLIST_ADD_BATCH) {
                let mut params = vec![("playlistId".to_string(), playlist_id.to_string())];
                for id in chunk {
                    params.push(("songIdToAdd".to_string(), (*id).to_string()));
                }
                if let Err(err) = self
                    .call_with_method::<EmptyData>(
                        "updatePlaylist.view",
                        params,
                        DEFAULT_TIMEOUT,
                        false,
                    )
                    .await
                {
                    if appended > 0 {
                        let expected_matches = self
                            .get_playlist_entries(playlist_id)
                            .await
                            .is_ok_and(|current| {
                                current.len() == remote_total + appended
                                    && current.iter().map(|s| s.id.as_str()).eq(remote_ids
                                        .iter()
                                        .map(String::as_str)
                                        .chain(ordered_song_ids[..appended].iter().copied()))
                            });
                        if expected_matches
                            && let Err(rollback_err) = self
                                .remove_playlist_index_range(
                                    playlist_id,
                                    remote_total,
                                    remote_total + appended,
                                )
                                .await
                        {
                            tracing::warn!(
                                playlist_id,
                                %rollback_err,
                                "failed to roll back appended entries after Subsonic reorder error"
                            );
                        }
                    }
                    return Err(err);
                }
                appended += chunk.len();
            }
            if let Err(err) = self
                .remove_playlist_index_range(playlist_id, 0, remote_total)
                .await
            {
                if let Ok(current) = self.get_playlist_entries(playlist_id).await
                    && current.len() == remote_total + appended
                    && current.iter().map(|s| s.id.as_str()).eq(remote_ids
                        .iter()
                        .map(String::as_str)
                        .chain(ordered_song_ids.iter().copied()))
                {
                    let _ = self
                        .remove_playlist_index_range(
                            playlist_id,
                            remote_total,
                            remote_total + appended,
                        )
                        .await;
                }
                return Err(err);
            }
            return Ok(());
        }

        let mut params: Vec<(String, String)> =
            vec![("playlistId".to_string(), playlist_id.to_string())];
        for i in 0..total_tracks {
            params.push(("songIndexToRemove".to_string(), i.to_string()));
        }
        for id in ordered_song_ids {
            params.push(("songIdToAdd".to_string(), (*id).to_string()));
        }
        self.call_with_method::<EmptyData>("updatePlaylist.view", params, DEFAULT_TIMEOUT, use_post)
            .await
            .map(|_| ())
    }

    pub async fn get_artists(&self) -> Result<Vec<SubsonicArtist>, SourceError> {
        let data = self
            .call::<GetArtistsData>("getArtists.view", Vec::new())
            .await?;
        Ok(data
            .artists
            .index
            .into_iter()
            .flat_map(|idx| idx.artist)
            .collect())
    }

    pub async fn get_radio_stations(&self) -> Result<Vec<SubsonicRadioStation>, SourceError> {
        let data = self
            .call::<GetInternetRadioStationsData>("getInternetRadioStations.view", Vec::new())
            .await?;
        Ok(data
            .internet_radio_stations
            .map(|stations| stations.internet_radio_station)
            .unwrap_or_default())
    }

    pub async fn get_starred_song_ids(&self) -> Result<Vec<String>, SourceError> {
        let data = self
            .call::<GetStarred2Data>("getStarred2.view", Vec::new())
            .await?;
        Ok(data
            .starred2
            .map(|s| s.song.into_iter().map(|song| song.id).collect())
            .unwrap_or_default())
    }

    pub async fn star(&self, item_id: &str) -> Result<(), SourceError> {
        self.call::<EmptyData>("star.view", vec![("id".to_string(), item_id.to_string())])
            .await
            .map(|_| ())
    }

    pub async fn unstar(&self, item_id: &str) -> Result<(), SourceError> {
        self.call::<EmptyData>("unstar.view", vec![("id".to_string(), item_id.to_string())])
            .await
            .map(|_| ())
    }

    pub async fn set_rating(&self, item_id: &str, stars: u8) -> Result<(), SourceError> {
        let params = vec![
            ("id".to_string(), item_id.to_string()),
            ("rating".to_string(), stars.to_string()),
        ];
        self.call::<EmptyData>("setRating.view", params)
            .await
            .map(|_| ())
    }

    pub fn stream_url(&self, item_id: &str) -> Result<String, SourceError> {
        self.stream_url_for_quality(item_id, StreamQuality::High)
    }

    pub fn stream_url_for_quality(
        &self,
        item_id: &str,
        quality: StreamQuality,
    ) -> Result<String, SourceError> {
        let mut url =
            reqwest::Url::parse(&format!("{}/rest/stream.view", self.base_url)).map_err(|_| {
                SourceError::InvalidInput(format!("invalid Subsonic base URL '{}'", self.base_url))
            })?;
        {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in self.auth_params() {
                pairs.append_pair(&key, &value);
            }
            pairs.append_pair("id", item_id);
            if !self.bandcamp {
                match quality {
                    StreamQuality::High => {
                        pairs.append_pair("format", "raw");
                    }
                    StreamQuality::Normal => {
                        pairs.append_pair("maxBitRate", "256");
                        pairs.append_pair("format", "opus");
                    }
                    StreamQuality::Low => {
                        pairs.append_pair("maxBitRate", "128");
                        pairs.append_pair("format", "opus");
                    }
                }
            }
        }
        Ok(url.to_string())
    }

    pub async fn scrobble(&self, item_id: &str, submission: bool) -> Result<(), SourceError> {
        self.scrobble_at(item_id, submission, None).await
    }

    pub async fn scrobble_at(
        &self,
        item_id: &str,
        submission: bool,
        time_ms: Option<i64>,
    ) -> Result<(), SourceError> {
        let mut params = vec![
            ("id".to_string(), item_id.to_string()),
            ("submission".to_string(), submission.to_string()),
        ];
        if let Some(ms) = time_ms.filter(|ms| *ms > 0) {
            params.push(("time".to_string(), ms.to_string()));
        }
        self.call::<EmptyData>("scrobble.view", params)
            .await
            .map(|_| ())
    }

    pub async fn get_play_queue(&self) -> Result<Option<SubsonicPlayQueue>, SourceError> {
        if self.extensions().await.index_based_queue
            && let Ok(data) = self
                .call::<GetPlayQueueByIndexData>("getPlayQueueByIndex.view", Vec::new())
                .await
            && let Some(mut queue) = data.play_queue_by_index
        {
            if queue.current.is_none()
                && let Some(index) = queue.current_index
            {
                queue.current = queue.entry.get(index).map(|song| song.id.clone());
            }
            return Ok(Some(queue));
        }
        let data = self
            .call::<GetPlayQueueData>("getPlayQueue.view", Vec::new())
            .await?;
        Ok(data.play_queue)
    }

    /// An empty `item_ids` with no `current` clears the saved queue.
    pub async fn save_play_queue(
        &self,
        item_ids: &[String],
        current_index: Option<usize>,
        position_ms: Option<u64>,
    ) -> Result<(), SourceError> {
        let extensions = self.extensions().await.clone();
        let mut params: Vec<(String, String)> = item_ids
            .iter()
            .map(|id| ("id".to_string(), id.clone()))
            .collect();
        let endpoint = if extensions.index_based_queue {
            if let Some(index) = current_index {
                params.push(("currentIndex".to_string(), index.to_string()));
            }
            "savePlayQueueByIndex.view"
        } else {
            if let Some(current) = current_index.and_then(|idx| item_ids.get(idx)) {
                params.push(("current".to_string(), current.clone()));
            }
            "savePlayQueue.view"
        };
        if let Some(position) = position_ms {
            params.push(("position".to_string(), position.to_string()));
        }
        self.call_with_method::<EmptyData>(endpoint, params, DEFAULT_TIMEOUT, extensions.form_post)
            .await
            .map(|_| ())
    }

    pub async fn get_user(&self) -> Result<Option<SubsonicUser>, SourceError> {
        let data = self
            .call::<GetUserData>(
                "getUser.view",
                vec![("username".to_string(), self.username.clone())],
            )
            .await?;
        Ok(data.user)
    }

    pub async fn jukebox_get(&self) -> Result<SubsonicJukeboxPlaylist, SourceError> {
        let data = self
            .call::<JukeboxPlaylistData>(
                "jukeboxControl.view",
                vec![("action".to_string(), "get".to_string())],
            )
            .await?;
        Ok(data.jukebox_playlist)
    }

    pub async fn jukebox_set(&self, ids: &[String]) -> Result<SubsonicJukeboxStatus, SourceError> {
        let mut params = vec![("action".to_string(), "set".to_string())];
        for id in ids {
            params.push(("id".to_string(), id.clone()));
        }
        let use_post = self.extensions().await.form_post && ids.len() > 20;
        let data = self
            .call_with_method::<JukeboxStatusData>(
                "jukeboxControl.view",
                params,
                DEFAULT_TIMEOUT,
                use_post,
            )
            .await?;
        Ok(data.jukebox_status)
    }

    pub async fn jukebox_start(&self) -> Result<SubsonicJukeboxStatus, SourceError> {
        let data = self
            .call::<JukeboxStatusData>(
                "jukeboxControl.view",
                vec![("action".to_string(), "start".to_string())],
            )
            .await?;
        Ok(data.jukebox_status)
    }

    pub async fn jukebox_stop(&self) -> Result<SubsonicJukeboxStatus, SourceError> {
        let data = self
            .call::<JukeboxStatusData>(
                "jukeboxControl.view",
                vec![("action".to_string(), "stop".to_string())],
            )
            .await?;
        Ok(data.jukebox_status)
    }

    pub async fn jukebox_set_gain(&self, gain: f32) -> Result<SubsonicJukeboxStatus, SourceError> {
        let clamped = gain.clamp(0.0, 1.0);
        let data = self
            .call::<JukeboxStatusData>(
                "jukeboxControl.view",
                vec![
                    ("action".to_string(), "setGain".to_string()),
                    ("gain".to_string(), format!("{clamped:.3}")),
                ],
            )
            .await?;
        Ok(data.jukebox_status)
    }

    pub async fn jukebox_skip(&self, index: usize) -> Result<SubsonicJukeboxStatus, SourceError> {
        let data = self
            .call::<JukeboxStatusData>(
                "jukeboxControl.view",
                vec![
                    ("action".to_string(), "skip".to_string()),
                    ("index".to_string(), index.to_string()),
                ],
            )
            .await?;
        Ok(data.jukebox_status)
    }

    fn is_legacy_auth(&self) -> bool {
        if !allows_legacy_auth(&self.base_url) {
            return false;
        }
        if self.legacy_auth.load(Ordering::Relaxed) {
            return true;
        }
        if uses_legacy_auth(&self.base_url) {
            self.legacy_auth.store(true, Ordering::Relaxed);
            return true;
        }
        false
    }

    fn should_retry_with_legacy_auth(
        &self,
        attempt: usize,
        used_legacy: bool,
        status: &str,
        error_code: Option<i32>,
    ) -> bool {
        let token_auth_unsupported = !status.eq_ignore_ascii_case("ok") && error_code == Some(41);
        if attempt != 0 || !token_auth_unsupported || used_legacy {
            return false;
        }
        if remember_legacy_auth(&self.base_url) {
            self.legacy_auth.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    fn auth_params(&self) -> Vec<(String, String)> {
        self.auth_params_with(self.is_legacy_auth())
    }

    fn auth_params_with(&self, legacy: bool) -> Vec<(String, String)> {
        let legacy = legacy && allows_legacy_auth(&self.base_url);
        let mut params = vec![("u".to_string(), self.username.clone())];
        if legacy {
            params.push((
                "p".to_string(),
                format!("enc:{}", hex::encode(&self.password)),
            ));
        } else {
            let salt = random_salt();
            let token = format!("{:x}", md5::compute(format!("{}{}", self.password, salt)));
            params.push(("t".to_string(), token));
            params.push(("s".to_string(), salt));
        }
        params.push(("v".to_string(), SUBSONIC_API_VERSION.to_string()));
        params.push(("c".to_string(), CLIENT_NAME.to_string()));
        params.push(("f".to_string(), "json".to_string()));
        params
    }

    async fn call<T: DeserializeOwned + Default>(
        &self,
        endpoint: &str,
        extra_params: Vec<(String, String)>,
    ) -> Result<T, SourceError> {
        self.call_within(endpoint, extra_params, DEFAULT_TIMEOUT)
            .await
    }

    async fn call_within<T: DeserializeOwned + Default>(
        &self,
        endpoint: &str,
        extra_params: Vec<(String, String)>,
        timeout: Duration,
    ) -> Result<T, SourceError> {
        self.call_with_method(endpoint, extra_params, timeout, false)
            .await
    }

    async fn call_with_method<T: DeserializeOwned + Default>(
        &self,
        endpoint: &str,
        extra_params: Vec<(String, String)>,
        timeout: Duration,
        use_post: bool,
    ) -> Result<T, SourceError> {
        Ok(self
            .call_envelope(endpoint, extra_params, timeout, use_post)
            .await?
            .data)
    }

    async fn call_envelope<T: DeserializeOwned + Default>(
        &self,
        endpoint: &str,
        extra_params: Vec<(String, String)>,
        timeout: Duration,
        use_post: bool,
    ) -> Result<SubsonicResponse<T>, SourceError> {
        if utils::http::offline() && !is_local_base_url(&self.base_url) {
            return Err(SourceError::Connectivity);
        }
        let url = format!("{}/rest/{endpoint}", self.base_url);
        for attempt in 0..2 {
            let used_legacy = self.is_legacy_auth();
            let mut params = self.auth_params_with(used_legacy);
            params.extend(extra_params.iter().cloned());

            let client = if used_legacy {
                legacy_https_client()
            } else {
                &self.http
            };
            let request = if use_post {
                client.post(&url).form(&params)
            } else {
                client.get(&url).query(&params)
            };
            let response = request
                .timeout(timeout)
                .send()
                .await
                .map_err(SourceError::from_request)?;
            if !response.status().is_success() {
                return Err(SourceError::from_status(
                    response.status(),
                    "Subsonic request",
                ));
            }
            let parsed: SubsonicEnvelope<T> = response
                .json()
                .await
                .map_err(|error| SourceError::Backend(error.without_url().to_string()))?;
            let error_code = parsed.response.error.as_ref().map(|err| err.code);
            if self.should_retry_with_legacy_auth(
                attempt,
                used_legacy,
                &parsed.response.status,
                error_code,
            ) {
                tracing::debug!(
                    base_url = %self.base_url,
                    endpoint,
                    "Subsonic server rejected token auth with code 41; retrying with legacy auth"
                );
                continue;
            }
            if attempt == 0
                && !used_legacy
                && !parsed.response.status.eq_ignore_ascii_case("ok")
                && error_code == Some(41)
            {
                tracing::warn!(
                    base_url = %self.base_url,
                    endpoint,
                    "refusing Subsonic legacy password fallback over unencrypted HTTP"
                );
            }
            return unwrap_response(parsed);
        }
        Err(SourceError::Backend(
            "Subsonic request failed after legacy auth retry".to_string(),
        ))
    }
}

fn is_local_base_url(url: &str) -> bool {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(utils::http::local_host))
        .unwrap_or(false)
}

fn parse_extensions(list: &[OpenSubsonicExtension]) -> OpenSubsonicExtensions {
    let has = |name: &str| list.iter().any(|ext| ext.name == name);
    OpenSubsonicExtensions {
        sonic_similarity: has(SONIC_SIMILARITY_EXTENSION),
        form_post: has(FORM_POST_EXTENSION),
        index_based_queue: has(INDEX_BASED_QUEUE_EXTENSION),
    }
}

fn unwrap_response<T>(parsed: SubsonicEnvelope<T>) -> Result<SubsonicResponse<T>, SourceError> {
    if parsed.response.status.eq_ignore_ascii_case("ok") {
        return Ok(parsed.response);
    }
    match parsed.response.error {
        Some(err) => Err(envelope_error(err.code, &err.message)),
        None => Err(SourceError::Backend(
            "Subsonic request failed with unknown error".to_string(),
        )),
    }
}

/// How an error the server answered with begins, as opposed to a request that got no answer.
const ENVELOPE_FAILED: &str = "Subsonic request failed (";

fn is_missing_extensions_endpoint(message: &str) -> bool {
    message.starts_with(ENVELOPE_FAILED)
        || message.contains(" 404")
        || message.contains(" 405")
        || message.contains(" 501")
}

/// 40 is wrong credentials, 44 an invalid API key (OpenSubsonic) and 50 an account not allowed to do it.
fn envelope_error(code: i32, message: &str) -> SourceError {
    match code {
        40 | 44 | 50 => SourceError::Auth,
        _ => SourceError::Backend(format!("{ENVELOPE_FAILED}{code}): {message}")),
    }
}

pub fn random_salt() -> String {
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(16)
        .map(char::from)
        .collect()
}

/// Convert a Subsonic / OpenSubsonic song into a Kopuz `Track`.
/// The tempo the server states for a song; OpenSubsonic sends 0 when unknown.
pub fn tagged_bpm(song: &SubsonicSong) -> Option<f32> {
    song.bpm.filter(|&bpm| bpm > 0).map(|bpm| bpm as f32)
}

pub fn song_to_track(
    service: MusicService,
    song: SubsonicSong,
    album: Option<(&str, &str, &str)>,
) -> Track {
    let (fallback_album_id, fallback_album, fallback_artist) = album.unwrap_or_default();
    let album_id = match song.album_id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => CoverRef::stored_item_ref(service, id, None),
        None => fallback_album_id.to_string(),
    };
    let artist = song
        .artist
        .clone()
        .unwrap_or_else(|| fallback_artist.to_string());
    let credits = credits_of(&song, &artist);
    let bit_depth = song
        .bit_depth
        .and_then(|bits| u8::try_from(bits).ok())
        .unwrap_or(0);
    let bpm = tagged_bpm(&song);
    let replay_gain = song.replay_gain();
    let explicit = song.is_explicit();
    let plays = song
        .play_count
        .filter(|count| *count > 0)
        .map(|count| count.to_string());
    let cover = Some(
        match song.cover_art.as_deref().filter(|id| !id.is_empty()) {
            Some(id) => CoverRef::stored_item_ref(service, id, None),
            None => CoverRef::NO_COVER.to_string(),
        },
    );
    let artists = credits.iter().map(|credit| credit.name.clone()).collect();
    Track {
        id: TrackId::Server {
            service,
            item_id: song.id,
        },
        cover,
        album_id,
        title: song.title,
        artist,
        album: song.album.unwrap_or_else(|| fallback_album.to_string()),
        duration: song.duration.unwrap_or(0),
        khz: song.sampling_rate.unwrap_or(0),
        bitrate: song.bit_rate.unwrap_or(0).min(u16::MAX as u32) as u16,
        bit_depth,
        bpm,
        track_number: song.track,
        disc_number: song.disc_number,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: song.music_brainz_id,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        artists,
        credits,
        replay_gain,
        explicit,
        plays,
        counterpart: None,
    }
}

pub(crate) fn credits_of(song: &SubsonicSong, billed: &str) -> Vec<ArtistCredit> {
    let listed: Vec<ArtistCredit> = song
        .artists
        .iter()
        .filter(|artist| !artist.name.trim().is_empty())
        .map(|artist| match artist.id.is_empty() {
            true => ArtistCredit::unlinked(&artist.name),
            false => ArtistCredit::linked(&artist.name, &artist.id),
        })
        .collect();
    if !listed.is_empty() {
        return listed;
    }
    match song.artist_id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => vec![ArtistCredit::linked(billed, id)],
        None => vec![ArtistCredit::unlinked(billed)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_credential_code_is_an_auth_failure() {
        for code in [40, 44, 50] {
            assert_eq!(envelope_error(code, "m"), SourceError::Auth, "{code}");
        }
        for code in [0, 10, 30, 41, 70] {
            assert!(
                matches!(envelope_error(code, "m"), SourceError::Backend(_)),
                "{code}"
            );
        }
    }

    #[test]
    fn a_failed_envelope_is_classified_by_its_code() {
        let parsed: SubsonicEnvelope<EmptyData> = serde_json::from_str(
            r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"Wrong username or password"}}}"#,
        )
        .unwrap();
        assert_eq!(unwrap_response(parsed).err(), Some(SourceError::Auth));
    }

    #[test]
    fn missing_extensions_endpoint_detects_envelope_and_http_404_501() {
        assert!(is_missing_extensions_endpoint(
            "Subsonic request failed (0): unknown endpoint"
        ));
        assert!(is_missing_extensions_endpoint(
            "Subsonic request failed: 404 Not Found"
        ));
        assert!(is_missing_extensions_endpoint(
            "Subsonic request failed: 501 Not Implemented"
        ));
        assert!(!is_missing_extensions_endpoint(
            "Subsonic request failed: 503 Service Unavailable"
        ));
    }

    fn parse<T: DeserializeOwned + Default>(body: serde_json::Value) -> T {
        let envelope: SubsonicEnvelope<T> =
            serde_json::from_value(body).expect("valid Subsonic envelope");
        envelope.response.data
    }

    #[test]
    fn song_stats_parse() {
        let song: SubsonicSong = serde_json::from_value(serde_json::json!({
            "id": "s", "title": "T", "playCount": 7,
            "played": "2026-11-20T18:04:11.123Z", "userRating": 4
        }))
        .unwrap();
        assert_eq!(song.play_count, Some(7));
        assert_eq!(song.last_played(), Some(1_795_197_851));
        assert_eq!(song.rating(), Some(4));
    }

    #[test]
    fn an_offset_play_time_parses_and_zero_stars_is_no_rating() {
        let song: SubsonicSong = serde_json::from_value(serde_json::json!({
            "id": "s", "title": "T", "played": "2026-11-20T19:04:11+01:00", "userRating": 0
        }))
        .unwrap();
        assert_eq!(song.last_played(), Some(1_795_197_851));
        assert_eq!(song.rating(), None);
    }

    #[test]
    fn a_song_without_stats_reports_none() {
        let song: SubsonicSong =
            serde_json::from_value(serde_json::json!({"id": "s", "title": "T", "played": "never"}))
                .unwrap();
        assert_eq!(
            (song.play_count, song.last_played(), song.rating()),
            (None, None, None)
        );
    }

    #[test]
    fn similar_songs_response_parses() {
        let data: GetSimilarSongsData = parse(serde_json::json!({
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "similarSongs": {
                    "song": [{
                        "id": "song-1",
                        "title": "Feels Like We Only Go Backwards",
                        "artist": "Tame Impala",
                        "albumId": "album-1",
                        "duration": 193,
                        "coverArt": "cover-1"
                    }]
                }
            }
        }));

        let songs = data.similar_songs.expect("similarSongs container").song;
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].id, "song-1");
    }

    #[test]
    fn sonic_similar_tracks_response_parses() {
        let data: GetSonicSimilarTracksData = parse(serde_json::json!({
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "openSubsonic": true,
                "sonicMatch": [{
                    "entry": {
                        "id": "song-2",
                        "title": "The Less I Know the Better",
                        "artist": "Tame Impala"
                    },
                    "similarity": 0.95
                }]
            }
        }));

        assert_eq!(data.sonic_match.len(), 1);
        assert_eq!(data.sonic_match[0].entry.id, "song-2");
    }

    #[test]
    fn artist_info_response_parses() {
        let data: GetArtistInfo2Data = parse(serde_json::json!({
            "subsonic-response": {
                "status": "ok",
                "artistInfo2": {
                    "biography": "Bio",
                    "lastFmUrl": "https://last.fm/x",
                    "largeImageUrl": "https://img.test/l.jpg",
                    "similarArtist": [{ "id": "ar-2", "name": "Boris" }]
                }
            }
        }));
        let info = data.artist_info2.expect("info");
        assert_eq!(
            info.large_image_url.as_deref(),
            Some("https://img.test/l.jpg")
        );
        assert_eq!(info.similar_artist[0].id, "ar-2");
    }

    #[test]
    fn radio_stations_response_parses() {
        let data: GetInternetRadioStationsData = parse(serde_json::json!({
            "subsonic-response": {
                "status": "ok",
                "internetRadioStations": { "internetRadioStation": [
                    { "id": "r1", "name": "Jazz", "streamUrl": "http://s/1", "homePageUrl": "http://h" }
                ] }
            }
        }));
        let stations = data
            .internet_radio_stations
            .expect("stations")
            .internet_radio_station;
        assert_eq!(stations[0].home_page_url.as_deref(), Some("http://h"));
    }

    #[test]
    fn extension_probe_reads_the_advertised_names() {
        let data: GetOpenSubsonicExtensionsData = parse(serde_json::json!({
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "openSubsonic": true,
                "openSubsonicExtensions": [
                    { "name": "songLyrics", "versions": [1, 2] },
                    { "name": "sonicSimilarity", "versions": [1] },
                    { "name": "formPost", "versions": [1] },
                    { "name": "indexBasedQueue", "versions": [1] }
                ]
            }
        }));

        let ext = parse_extensions(&data.open_subsonic_extensions);
        assert!(ext.sonic_similarity);
        assert!(ext.form_post);
        assert!(ext.index_based_queue);
    }

    #[test]
    fn bandcamp_streams_use_the_purchase_id_and_native_format() {
        let client = SubsonicClient::new("https://bandcamp.com/api/subsonic/", "alice", "pw");
        let url = client
            .stream_url_for_quality("track/42", StreamQuality::Low)
            .unwrap();
        let url = reqwest::Url::parse(&url).unwrap();
        assert_eq!(url.path(), "/api/subsonic/rest/stream.view");
        let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(params["id"], "track/42");
        assert_eq!(params["f"], "json");
        assert_eq!(
            params["t"],
            format!("{:x}", md5::compute(format!("pw{}", params["s"])))
        );
        assert!(!params.contains_key("format"));
        assert!(!params.contains_key("maxBitRate"));
        assert!(!SubsonicClient::new("https://example.org/api/subsonic", "alice", "pw").bandcamp);
    }

    #[test]
    fn stream_quality_sets_raw_or_opus_transcode_params() {
        let client = SubsonicClient::new("https://nav.test", "alice", "pw");

        let high = client
            .stream_url_for_quality("s1", StreamQuality::High)
            .expect("high url");
        assert!(high.contains("format=raw"));
        assert!(!high.contains("maxBitRate="));

        let normal = client
            .stream_url_for_quality("s1", StreamQuality::Normal)
            .expect("normal url");
        assert!(normal.contains("maxBitRate=256"));
        assert!(normal.contains("format=opus"));

        let low = client
            .stream_url_for_quality("s1", StreamQuality::Low)
            .expect("low url");
        assert!(low.contains("maxBitRate=128"));
        assert!(low.contains("format=opus"));
    }

    #[test]
    fn reads_the_replay_gain_object() {
        let song: SubsonicSong = serde_json::from_str(
            r#"{
                "id": "1",
                "title": "T",
                "explicitStatus": "explicit",
                "replayGain": {
                    "trackGain": -6.5,
                    "albumGain": -4.2,
                    "trackPeak": 0.95,
                    "albumPeak": 1.0
                }
            }"#,
        )
        .unwrap();

        assert!(song.is_explicit());
        let gain = song.replay_gain();
        assert_eq!(gain.track_gain_db, Some(-6.5));
        assert_eq!(gain.album_gain_db, Some(-4.2));
        assert_eq!(gain.track_peak, Some(0.95));
        assert_eq!(gain.album_peak, Some(1.0));
    }

    #[tokio::test]
    async fn reorder_playlist_without_form_post_appends_before_removing_and_rolls_back_on_error() {
        use std::sync::{Arc, Mutex};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        async fn serve_requests(
            initial_songs: Vec<String>,
            fail_on_update_call: Option<usize>,
        ) -> (
            String,
            Arc<Mutex<Vec<String>>>,
            Arc<Mutex<Vec<String>>>,
            tokio::task::JoinHandle<()>,
        ) {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind");
            let addr = listener.local_addr().expect("addr");
            let recorded = Arc::new(Mutex::new(Vec::<String>::new()));
            let playlist = Arc::new(Mutex::new(initial_songs));
            let recorded_clone = recorded.clone();
            let playlist_clone = playlist.clone();
            let handle = tokio::spawn(async move {
                let mut update_calls = 0usize;
                while let Ok((mut stream, _)) = listener.accept().await {
                    let mut buf = vec![0u8; 16384];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or_default().to_string();
                    let path = first_line
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or_default()
                        .to_string();
                    recorded_clone.lock().unwrap().push(path.clone());

                    let (status, body) = if path.contains("getOpenSubsonicExtensions") {
                        ("404 Not Found", "not found".to_string())
                    } else if path.contains("getPlaylist.view") {
                        let entries: Vec<serde_json::Value> = playlist_clone
                            .lock()
                            .unwrap()
                            .iter()
                            .map(|id| serde_json::json!({ "id": id, "title": id }))
                            .collect();
                        let json = serde_json::json!({
                            "subsonic-response": {
                                "status": "ok",
                                "version": "1.16.1",
                                "playlist": {
                                    "id": "pl-1",
                                    "name": "Test",
                                    "songCount": entries.len(),
                                    "entry": entries
                                }
                            }
                        });
                        ("200 OK", json.to_string())
                    } else if path.contains("updatePlaylist.view") {
                        update_calls += 1;
                        if fail_on_update_call == Some(update_calls) {
                            ("500 Internal Server Error", "boom".to_string())
                        } else {
                            if let Ok(parsed) = reqwest::Url::parse(&format!("http://h{path}")) {
                                let mut pl = playlist_clone.lock().unwrap();
                                let mut removes: Vec<usize> = parsed
                                    .query_pairs()
                                    .filter(|(k, _)| k == "songIndexToRemove")
                                    .filter_map(|(_, v)| v.parse::<usize>().ok())
                                    .collect();
                                removes.sort_unstable_by(|a, b| b.cmp(a));
                                for idx in removes {
                                    if idx < pl.len() {
                                        pl.remove(idx);
                                    }
                                }
                                for (k, v) in parsed.query_pairs() {
                                    if k == "songIdToAdd" {
                                        pl.push(v.into_owned());
                                    }
                                }
                            }
                            (
                                "200 OK",
                                r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#
                                    .to_string(),
                            )
                        }
                    } else {
                        (
                            "200 OK",
                            r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#
                                .to_string(),
                        )
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                }
            });
            (format!("http://{addr}"), recorded, playlist, handle)
        }

        let initial_60: Vec<String> = (0..60).map(|i| format!("orig{i}")).collect();

        // Case 1: Happy path with 60 tracks (total + ordered = 120 > PLAYLIST_ADD_BATCH).
        // Must append new entries BEFORE removing 0..60.
        let (base_url, recorded, playlist, server) = serve_requests(initial_60.clone(), None).await;
        let client = SubsonicClient::new(&base_url, "alice", "pw");
        let ids: Vec<String> = (0..60).map(|i| format!("s{i}")).collect();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        client
            .reorder_playlist("pl-1", &refs, 60)
            .await
            .expect("batched reorder succeeds");
        server.abort();
        assert_eq!(*playlist.lock().unwrap(), ids);
        let updates: Vec<String> = recorded
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.contains("updatePlaylist.view"))
            .cloned()
            .collect();
        assert_eq!(updates.len(), 2);
        assert!(
            updates[0].contains("songIdToAdd=") && !updates[0].contains("songIndexToRemove="),
            "first request must append new songs: {}",
            updates[0]
        );
        assert!(
            updates[1].contains("songIndexToRemove=") && !updates[1].contains("songIdToAdd="),
            "second request must remove old prefix: {}",
            updates[1]
        );

        // Case 2: Second append batch fails (120 new tracks -> 2 append batches).
        // Must roll back appended indices 60..160 and preserve original 0..60.
        let (base_url, recorded, playlist, server) =
            serve_requests(initial_60.clone(), Some(2)).await;
        let client = SubsonicClient::new(&base_url, "alice", "pw");
        let many_ids: Vec<String> = (0..120).map(|i| format!("m{i}")).collect();
        let many_refs: Vec<&str> = many_ids.iter().map(String::as_str).collect();
        assert!(
            client
                .reorder_playlist("pl-1", &many_refs, 60)
                .await
                .is_err()
        );
        server.abort();
        assert_eq!(*playlist.lock().unwrap(), initial_60);
        let updates: Vec<String> = recorded
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.contains("updatePlaylist.view"))
            .cloned()
            .collect();
        assert_eq!(
            updates.len(),
            3,
            "add batch 1, failed add batch 2, rollback"
        );
        assert!(updates[2].contains("songIndexToRemove=60"));
        assert!(!updates[2].contains("songIndexToRemove=0&"));

        // Case 3: Prefix removal fails on call #2; rollback restores original 60,
        // and a subsequent retry converges cleanly to the exact 60 requested songs.
        let (base_url, _recorded, playlist, server) =
            serve_requests(initial_60.clone(), Some(2)).await;
        let client = SubsonicClient::new(&base_url, "alice", "pw");
        assert!(client.reorder_playlist("pl-1", &refs, 60).await.is_err());
        assert_eq!(
            *playlist.lock().unwrap(),
            initial_60,
            "failed prefix removal rolls back appended entries"
        );
        client
            .reorder_playlist("pl-1", &refs, 60)
            .await
            .expect("retry converges cleanly");
        server.abort();
        assert_eq!(*playlist.lock().unwrap(), ids);

        let mut concurrent_61 = initial_60.clone();
        concurrent_61.push("remote-added".to_string());
        let (base_url, _recorded, playlist, server) =
            serve_requests(concurrent_61.clone(), None).await;
        let client = SubsonicClient::new(&base_url, "alice", "pw");
        assert!(client.reorder_playlist("pl-1", &refs, 60).await.is_err());
        server.abort();
        assert_eq!(*playlist.lock().unwrap(), concurrent_61);
    }

    #[tokio::test]
    async fn token_auth_error_41_refuses_legacy_fallback_over_plaintext_http() {
        use std::sync::{Arc, Mutex};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let recorded = Arc::new(Mutex::new(Vec::<String>::new()));
        let recorded_clone = recorded.clone();

        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or_default()
                    .to_string();
                recorded_clone.lock().unwrap().push(path);

                let body = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":41,"message":"Token authentication not supported"}}}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let base_url = format!("http://{addr}");
        let client = SubsonicClient::new(&base_url, "alice", "secret");
        let err = client
            .ping()
            .await
            .expect_err("plaintext http must refuse legacy password fallback");
        server.abort();
        assert!(matches!(err, SourceError::Backend(msg) if msg.contains("(41)")));

        let calls = recorded.lock().unwrap().clone();
        assert_eq!(calls.len(), 1);
        let first_url = reqwest::Url::parse(&format!("http://h{}", calls[0])).unwrap();
        let first_params: HashMap<_, _> = first_url.query_pairs().collect();
        assert!(first_params.contains_key("t") && first_params.contains_key("s"));
        assert!(!first_params.contains_key("p"));

        assert!(!uses_legacy_auth(&base_url));
        let stream_url =
            reqwest::Url::parse(&client.stream_url("song-1").expect("stream")).unwrap();
        let stream_params: HashMap<_, _> = stream_url.query_pairs().collect();
        assert!(stream_params.contains_key("t") && stream_params.contains_key("s"));
        assert!(!stream_params.contains_key("p"));

        let cover_url = reqwest::Url::parse(
            &crate::cover::subsonic_cover_art_url(&base_url, "alice", "secret", "art-1", None)
                .expect("cover"),
        )
        .unwrap();
        let cover_params: HashMap<_, _> = cover_url.query_pairs().collect();
        assert!(cover_params.contains_key("t") && cover_params.contains_key("s"));
        assert!(!cover_params.contains_key("p"));
    }

    #[test]
    fn token_auth_error_41_enables_legacy_auth_over_https_for_existing_and_fresh_clients() {
        assert!(allows_legacy_auth("https://subsonic.example"));
        assert!(allows_legacy_auth("HTTPS://subsonic.example:8443/music"));
        assert!(!allows_legacy_auth("http://subsonic.example"));
        assert!(!allows_legacy_auth("http://127.0.0.1:4533"));
        assert!(!allows_legacy_auth("http://localhost:4533"));

        let http_client = SubsonicClient::new("http://plain.subsonic.test", "alice", "secret");
        assert!(!http_client.should_retry_with_legacy_auth(0, false, "failed", Some(41)));
        assert!(!uses_legacy_auth("http://plain.subsonic.test"));

        let base_url = "https://legacy-https-subsonic.test";
        let expected_p = format!("enc:{}", hex::encode("secret"));

        let preexisting = SubsonicClient::new(base_url, "alice", "secret");
        let before_stream =
            reqwest::Url::parse(&preexisting.stream_url("song-0").expect("stream")).unwrap();
        let before_params: HashMap<_, _> = before_stream.query_pairs().collect();
        assert!(before_params.contains_key("t") && before_params.contains_key("s"));
        assert!(!before_params.contains_key("p"));

        let learner = SubsonicClient::new(base_url, "alice", "secret");
        assert!(learner.should_retry_with_legacy_auth(0, false, "failed", Some(41)));
        assert!(!learner.should_retry_with_legacy_auth(1, true, "failed", Some(41)));
        assert!(uses_legacy_auth(base_url));

        let learner_params: HashMap<_, _> = learner.auth_params().into_iter().collect();
        assert_eq!(learner_params.get("p"), Some(&expected_p));
        assert!(!learner_params.contains_key("t") && !learner_params.contains_key("s"));

        let preexisting_stream = reqwest::Url::parse(
            &preexisting
                .stream_url_for_quality("song-1", StreamQuality::High)
                .expect("preexisting stream"),
        )
        .unwrap();
        let preexisting_params: HashMap<_, _> = preexisting_stream.query_pairs().collect();
        assert_eq!(
            preexisting_params.get("p").map(|v| v.as_ref()),
            Some(expected_p.as_str())
        );
        assert!(!preexisting_params.contains_key("t") && !preexisting_params.contains_key("s"));

        let fresh_client = SubsonicClient::new(base_url, "alice", "secret");
        let fresh_stream =
            reqwest::Url::parse(&fresh_client.stream_url("song-2").expect("fresh stream")).unwrap();
        let fresh_params: HashMap<_, _> = fresh_stream.query_pairs().collect();
        assert_eq!(
            fresh_params.get("p").map(|v| v.as_ref()),
            Some(expected_p.as_str())
        );

        let cover_url = reqwest::Url::parse(
            &crate::cover::subsonic_cover_art_url(base_url, "alice", "secret", "art-1", None)
                .expect("cover"),
        )
        .unwrap();
        let cover_params: HashMap<_, _> = cover_url.query_pairs().collect();
        assert_eq!(
            cover_params.get("p").map(|v| v.as_ref()),
            Some(expected_p.as_str())
        );
        assert!(!cover_params.contains_key("t") && !cover_params.contains_key("s"));
    }
}
