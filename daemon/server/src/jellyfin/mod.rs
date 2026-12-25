//! Jellyfin REST API client.

pub mod remote;

pub use remote::{
    JellyfinGeneralCommand, JellyfinPlayCommand, JellyfinPlaystateCommand, JellyfinRemoteCommand,
    RemoteSession, SessionPlayState,
};

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use base64::Engine as _;
use config::{MusicService, ReplayGainInfo, StreamQuality};
use reader::{ArtistCredit, Track, TrackId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::source::SourceError;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);
const SYNC_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const SYNC_PAGE_SIZE: usize = 500;

fn shared_http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        utils::http::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .unwrap_or_else(|_| utils::http::client())
    })
}

fn enc(segment: &str) -> Cow<'_, str> {
    urlencoding::encode(segment)
}

/// File-based playlists (e.g. `.m3u`) are indexed by Jellyfin with `MediaType` `Unknown` rather than `Audio`.
const PLAYLIST_QUERY: &[(&str, &str)] = &[
    ("IncludeItemTypes", "Playlist"),
    ("Recursive", "true"),
    ("MediaTypes", "Audio,Unknown"),
];

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Valid Jellyfin `ItemFields` enum members requested for track listings.
/// Standard `BaseItemDto` properties (`ImageTags`, `AlbumId`, `AlbumArtist`,
/// `ArtistItems`, `IndexNumber`, `ParentIndexNumber`, `ProductionYear`,
/// `PlaylistItemId`) are always returned by default and fail strict `ItemFields`
/// validation on Jellyfin 10.10+ endpoints such as `/InstantMix`.
const TRACK_FIELDS: &[&str] = &[
    "DateCreated",
    "DateLastMediaAdded",
    "MediaSources",
    "Genres",
    "Overview",
];

const ALBUM_FIELDS: &[&str] = &["DateCreated", "Genres", "ChildCount", "Overview"];

const PLAYLIST_FIELDS: &[&str] = &["DateCreated", "DateLastMediaAdded"];

fn with_fields<'a>(base: &[(&'a str, &'a str)], fields: &[&'a str]) -> Vec<(&'a str, &'a str)> {
    let mut query = Vec::with_capacity(base.len() + fields.len());
    query.extend_from_slice(base);
    for field in fields {
        query.push(("Fields", *field));
    }
    query
}

/// How many item ids a single `POST /Playlists/{id}/Items` call carries.
const PLAYLIST_ADD_BATCH: usize = 100;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct QueueItemPayload {
    pub id: String,
    pub playlist_item_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct PlaybackStateReport {
    pub item_id: String,
    pub position_ticks: u64,
    pub is_paused: bool,
    pub volume_level: Option<u32>,
    pub is_muted: Option<bool>,
    pub repeat_mode: Option<&'static str>,
    pub playlist_item_id: Option<String>,
    pub now_playing_queue: Vec<QueueItemPayload>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct PlaybackProgressRequest<'a> {
    item_id: &'a str,
    position_ticks: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_paused: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    can_seek: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    volume_level: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_muted: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    repeat_mode: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    playlist_item_id: Option<&'a str>,
    #[serde(skip_serializing_if = "slice_is_empty")]
    now_playing_queue: &'a [QueueItemPayload],
}

fn slice_is_empty<T>(slice: &&[T]) -> bool {
    slice.is_empty()
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct CreatePlaylistRequest<'a> {
    name: &'a str,
    user_id: &'a str,
    media_type: &'a str,
    is_public: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ids: Vec<&'a str>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct UpdatePlaylistRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    overview: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is_public: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PlaylistCreationResult {
    id: String,
}

#[derive(Serialize)]
struct LoginRequest<'a> {
    #[serde(rename = "Username")]
    username: &'a str,
    #[serde(rename = "Pw")]
    password: &'a str,
}

#[derive(Deserialize)]
struct LoginResponse {
    #[serde(rename = "AccessToken")]
    access_token: String,
    #[serde(rename = "User")]
    user: UserObj,
}

#[derive(Deserialize)]
struct UserObj {
    #[serde(rename = "Id")]
    id: String,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct UserProfile {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub primary_image_tag: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct PublicServerInfo {
    #[serde(default)]
    pub server_name: String,
    #[serde(default)]
    pub version: String,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct ViewItemsResponse {
    items: Vec<ViewItem>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct ViewItem {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub collection_type: Option<String>,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct ItemsResponse {
    items: Vec<Item>,
    #[serde(default)]
    total_record_count: Option<usize>,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "PascalCase")]
pub struct UserData {
    pub play_count: Option<u64>,
    pub is_favorite: Option<bool>,
    pub last_played_date: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct Item {
    pub name: String,
    pub id: String,
    #[serde(rename = "PlaylistItemId")]
    pub playlist_item_id: Option<String>,
    pub run_time_ticks: Option<u64>,
    pub album: Option<String>,
    pub album_id: Option<String>,
    pub artists: Option<Vec<String>>,
    /// Absent unless the request's `Fields` asked for `ArtistItems`.
    pub artist_items: Option<Vec<NamedItem>>,
    pub album_artist: Option<String>,
    pub album_artists: Option<Vec<NamedItem>>,
    pub overview: Option<String>,
    pub genres: Option<Vec<String>>,
    pub production_year: Option<u32>,
    pub image_tags: Option<HashMap<String, String>>,
    pub index_number: Option<u32>,
    pub parent_index_number: Option<u32>,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub normalization_gain: Option<f32>,
    pub album_normalization_gain: Option<f32>,
    pub user_data: Option<UserData>,
    /// Absent unless the request's `Fields` asked for `MediaSources`.
    pub media_sources: Option<Vec<MediaSource>>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct MediaSource {
    pub bitrate: Option<u32>,
    pub media_streams: Option<Vec<MediaStream>>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct MediaStream {
    #[serde(rename = "Type")]
    pub kind: Option<String>,
    pub sample_rate: Option<u32>,
    /// Absent for lossy codecs.
    pub bit_depth: Option<u32>,
}

impl Item {
    fn audio_stream(&self) -> Option<&MediaStream> {
        self.media_sources
            .iter()
            .flatten()
            .flat_map(|source| source.media_streams.iter().flatten())
            .find(|stream| stream.kind.as_deref() == Some("Audio"))
    }

    pub fn audio_sample_rate(&self) -> Option<u32> {
        self.sample_rate
            .or_else(|| self.audio_stream().and_then(|stream| stream.sample_rate))
    }

    pub fn audio_bit_depth(&self) -> Option<u8> {
        self.audio_stream()
            .and_then(|stream| stream.bit_depth)
            .and_then(|bits| u8::try_from(bits).ok())
    }

    pub fn audio_bitrate(&self) -> Option<u32> {
        self.bitrate.or_else(|| {
            self.media_sources
                .iter()
                .flatten()
                .find_map(|source| source.bitrate)
        })
    }

    /// Jellyfin derives these from LUFS and publishes no peak, so clip
    /// prevention has nothing to work with on a Jellyfin-supplied gain.
    pub fn replay_gain(&self) -> ReplayGainInfo {
        ReplayGainInfo {
            track_gain_db: self.normalization_gain.filter(|db| db.is_finite()),
            album_gain_db: self.album_normalization_gain.filter(|db| db.is_finite()),
            ..ReplayGainInfo::default()
        }
    }

    pub fn primary_image(&self) -> Option<String> {
        self.image_tags.as_ref()?.get("Primary").cloned()
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct NamedItem {
    pub name: String,
    pub id: String,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct AlbumItem {
    pub name: String,
    pub id: String,
    pub album_artist: Option<String>,
    pub album_artists: Option<Vec<NamedItem>>,
    pub artists: Option<Vec<String>>,
    pub production_year: Option<u32>,
    pub genres: Option<Vec<String>>,
    pub overview: Option<String>,
    pub image_tags: Option<HashMap<String, String>>,
}

impl AlbumItem {
    pub fn primary_image(&self) -> Option<String> {
        self.image_tags.as_ref()?.get("Primary").cloned()
    }

    pub fn display_artist(&self) -> String {
        self.album_artist
            .clone()
            .or_else(|| self.artists.as_ref().map(|x| x.join(", ")))
            .unwrap_or_default()
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct AlbumsResponse {
    items: Vec<AlbumItem>,
}

#[derive(Clone)]
pub struct JellyfinClient {
    http: reqwest::Client,
    base_url: String,
    device_id: String,
    user_id: Option<String>,
    access_token: Option<String>,
}

impl JellyfinClient {
    pub fn new(
        base_url: &str,
        access_token: Option<&str>,
        device_id: &str,
        user_id: Option<&str>,
    ) -> Self {
        Self {
            http: shared_http().clone(),
            base_url: base_url.trim_end_matches('/').to_string(),
            device_id: device_id.to_string(),
            user_id: user_id.filter(|id| !id.is_empty()).map(str::to_string),
            access_token: access_token
                .filter(|token| !token.is_empty())
                .map(str::to_string),
        }
    }

    fn user_id(&self) -> Result<&str, SourceError> {
        self.user_id.as_deref().ok_or(SourceError::Auth)
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Identifies the remote Jellyfin server and user this client reports to.
    pub fn target_key(&self) -> (&str, Option<&str>) {
        (&self.base_url, self.user_id.as_deref())
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn token(&self) -> Option<&str> {
        self.access_token.as_deref()
    }

    pub fn auth_header(&self, token: Option<&str>) -> String {
        authorization_header(&self.device_id, token)
    }

    fn authorized(
        &self,
        method: reqwest::Method,
        path: &str,
    ) -> Result<reqwest::RequestBuilder, SourceError> {
        self.authorized_with_timeout(method, path, DEFAULT_TIMEOUT)
    }

    fn authorized_with_timeout(
        &self,
        method: reqwest::Method,
        path: &str,
        timeout: Duration,
    ) -> Result<reqwest::RequestBuilder, SourceError> {
        let token = self.access_token.as_deref().ok_or(SourceError::Auth)?;
        Ok(self
            .http
            .request(method, format!("{}{path}", self.base_url))
            .timeout(timeout)
            .header("Authorization", self.auth_header(Some(token))))
    }

    async fn send(
        request: reqwest::RequestBuilder,
        context: &str,
    ) -> Result<reqwest::Response, SourceError> {
        let response = request.send().await.map_err(SourceError::from_request)?;
        if response.status().is_success() {
            return Ok(response);
        }
        let status = response.status();
        if matches!(status.as_u16(), 401 | 403) {
            return Err(SourceError::Auth);
        }
        let text = response.text().await.unwrap_or_default();
        Err(SourceError::Backend(if text.is_empty() {
            format!("{context}: HTTP {status}")
        } else {
            format!("{context}: HTTP {status} - {text}")
        }))
    }

    async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, SourceError> {
        self.get_with_timeout(path, query, DEFAULT_TIMEOUT).await
    }

    async fn get_with_timeout<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<T, SourceError> {
        let response = Self::send(
            self.authorized_with_timeout(reqwest::Method::GET, path, timeout)?
                .query(query),
            &format!("Request failed for {path}"),
        )
        .await?;
        response
            .json()
            .await
            .map_err(|error| SourceError::Backend(error.to_string()))
    }

    async fn get_items_paginated(
        &self,
        path: &str,
        base_query: &[(&str, &str)],
    ) -> Result<Vec<Item>, SourceError> {
        let mut all = Vec::new();
        let mut start = 0usize;
        let limit_str = SYNC_PAGE_SIZE.to_string();
        loop {
            let start_str = start.to_string();
            let mut query = Vec::with_capacity(base_query.len() + 2);
            query.extend_from_slice(base_query);
            query.push(("StartIndex", start_str.as_str()));
            query.push(("Limit", limit_str.as_str()));

            let page = self
                .get_with_timeout::<ItemsResponse>(path, &query, SYNC_TIMEOUT)
                .await?;
            let count = page.items.len();
            if count == 0 {
                break;
            }
            all.extend(page.items);
            start += count;
            if count < SYNC_PAGE_SIZE
                || page
                    .total_record_count
                    .is_some_and(|total| total > 0 && all.len() >= total)
            {
                break;
            }
        }
        Ok(all)
    }

    pub async fn public_info(&self) -> Result<PublicServerInfo, SourceError> {
        let response = Self::send(
            self.http
                .get(format!("{}/System/Info/Public", self.base_url))
                .timeout(DEFAULT_TIMEOUT),
            "Jellyfin server probe",
        )
        .await?;
        response
            .json()
            .await
            .map_err(|error| SourceError::Backend(error.to_string()))
    }

    pub async fn current_user(&self) -> Result<UserProfile, SourceError> {
        self.get("/Users/Me", &[]).await
    }

    pub fn user_avatar_url(&self, user_id: &str, tag: &str) -> String {
        let path = format!("{}/Users/{}/Images/Primary", self.base_url, enc(user_id));
        if let Ok(mut url) = reqwest::Url::parse(&path) {
            {
                let mut pairs = url.query_pairs_mut();
                pairs
                    .append_pair("maxWidth", "256")
                    .append_pair("quality", "90")
                    .append_pair("tag", tag);
                if let Some(token) = &self.access_token {
                    pairs.append_pair("api_key", token);
                }
            }
            return url.to_string();
        }
        let mut params = vec![
            "maxWidth=256".to_string(),
            "quality=90".to_string(),
            format!("tag={}", enc(tag)),
        ];
        if let Some(token) = &self.access_token {
            params.push(format!("api_key={}", enc(token)));
        }
        format!("{path}?{}", params.join("&"))
    }

    pub async fn login(
        &self,
        username: &str,
        password: &str,
    ) -> Result<(String, String), SourceError> {
        let response = self
            .http
            .post(format!("{}/Users/AuthenticateByName", self.base_url))
            .timeout(DEFAULT_TIMEOUT)
            .header("Authorization", self.auth_header(None))
            .json(&LoginRequest { username, password })
            .send()
            .await
            .map_err(SourceError::from_request)?;
        if !response.status().is_success() {
            return Err(SourceError::from_status(
                response.status(),
                "Jellyfin login",
            ));
        }
        let login: LoginResponse = response
            .json()
            .await
            .map_err(|error| SourceError::Backend(error.to_string()))?;
        Ok((login.access_token, login.user.id))
    }

    pub async fn get_music_libraries(&self) -> Result<Vec<ViewItem>, SourceError> {
        let path = format!("/Users/{}/Views", enc(self.user_id()?));
        Ok(self
            .get_with_timeout::<ViewItemsResponse>(&path, &[], SYNC_TIMEOUT)
            .await?
            .items
            .into_iter()
            .filter(|view| view.collection_type.as_deref() == Some("music"))
            .collect())
    }

    pub async fn get_music_library_items_paginated(
        &self,
        parent_id: &str,
        start_index: usize,
        limit: usize,
    ) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let start = start_index.to_string();
        let limit = limit.to_string();
        let query = with_fields(
            &[
                ("ParentId", parent_id),
                ("Recursive", "true"),
                ("IncludeItemTypes", "Audio"),
                ("SortBy", "SortName"),
                ("SortOrder", "Ascending"),
                ("StartIndex", start.as_str()),
                ("Limit", limit.as_str()),
            ],
            TRACK_FIELDS,
        );
        Ok(self
            .get_with_timeout::<ItemsResponse>(&path, &query, SYNC_TIMEOUT)
            .await?
            .items)
    }

    pub async fn get_albums_paginated(
        &self,
        parent_id: &str,
        start_index: usize,
        limit: usize,
    ) -> Result<Vec<AlbumItem>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let start = start_index.to_string();
        let limit = limit.to_string();
        let query = with_fields(
            &[
                ("ParentId", parent_id),
                ("Recursive", "true"),
                ("IncludeItemTypes", "MusicAlbum"),
                ("SortBy", "SortName"),
                ("SortOrder", "Ascending"),
                ("StartIndex", start.as_str()),
                ("Limit", limit.as_str()),
            ],
            ALBUM_FIELDS,
        );
        Ok(self
            .get_with_timeout::<AlbumsResponse>(&path, &query, SYNC_TIMEOUT)
            .await?
            .items)
    }

    pub async fn get_item(&self, item_id: &str) -> Result<Item, SourceError> {
        let path = format!("/Users/{}/Items/{}", enc(self.user_id()?), enc(item_id));
        let query = with_fields(&[], TRACK_FIELDS);
        self.get(&path, &query).await
    }

    pub async fn get_album_tracks(&self, album_id: &str) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let query = with_fields(
            &[
                ("ParentId", album_id),
                ("IncludeItemTypes", "Audio"),
                ("SortBy", "ParentIndexNumber,IndexNumber,SortName"),
                ("SortOrder", "Ascending"),
            ],
            TRACK_FIELDS,
        );
        Ok(self.get::<ItemsResponse>(&path, &query).await?.items)
    }

    pub async fn get_artist_albums(&self, artist_id: &str) -> Result<Vec<AlbumItem>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let query = with_fields(
            &[
                ("ArtistIds", artist_id),
                ("Recursive", "true"),
                ("IncludeItemTypes", "MusicAlbum"),
                ("SortBy", "ProductionYear,SortName"),
                ("SortOrder", "Descending"),
            ],
            ALBUM_FIELDS,
        );
        Ok(self.get::<AlbumsResponse>(&path, &query).await?.items)
    }

    pub async fn get_artist_top_tracks(
        &self,
        artist_id: &str,
        limit: usize,
    ) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let limit = limit.to_string();
        let query = with_fields(
            &[
                ("ArtistIds", artist_id),
                ("Recursive", "true"),
                ("IncludeItemTypes", "Audio"),
                ("SortBy", "PlayCount,CommunityRating,SortName"),
                ("SortOrder", "Descending"),
                ("Limit", limit.as_str()),
            ],
            TRACK_FIELDS,
        );
        Ok(self.get::<ItemsResponse>(&path, &query).await?.items)
    }

    pub async fn get_similar_items(
        &self,
        item_id: &str,
        limit: usize,
    ) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Items/{}/Similar", enc(item_id));
        let limit = limit.to_string();
        let query = with_fields(
            &[("UserId", self.user_id()?), ("Limit", limit.as_str())],
            TRACK_FIELDS,
        );
        Ok(self.get::<ItemsResponse>(&path, &query).await?.items)
    }

    pub async fn get_similar_artists(
        &self,
        artist_id: &str,
        limit: usize,
    ) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Artists/{}/Similar", enc(artist_id));
        let limit = limit.to_string();
        let query = [("UserId", self.user_id()?), ("Limit", limit.as_str())];
        Ok(self.get::<ItemsResponse>(&path, &query).await?.items)
    }

    pub async fn get_instant_mix(
        &self,
        item_id: &str,
        limit: usize,
    ) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Items/{}/InstantMix", enc(item_id));
        let limit = limit.to_string();
        let query = with_fields(
            &[("UserId", self.user_id()?), ("Limit", limit.as_str())],
            TRACK_FIELDS,
        );
        Ok(self.get::<ItemsResponse>(&path, &query).await?.items)
    }

    pub async fn get_latest_albums(&self, limit: usize) -> Result<Vec<AlbumItem>, SourceError> {
        let path = format!("/Users/{}/Items/Latest", enc(self.user_id()?));
        let limit = limit.to_string();
        let query = with_fields(
            &[
                ("IncludeItemTypes", "MusicAlbum"),
                ("Limit", limit.as_str()),
            ],
            ALBUM_FIELDS,
        );
        self.get(&path, &query).await
    }

    pub async fn get_albums_sorted(
        &self,
        sort_by: &str,
        sort_order: &str,
        limit: usize,
    ) -> Result<Vec<AlbumItem>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let limit = limit.to_string();
        let query = with_fields(
            &[
                ("Recursive", "true"),
                ("IncludeItemTypes", "MusicAlbum"),
                ("SortBy", sort_by),
                ("SortOrder", sort_order),
                ("Limit", limit.as_str()),
            ],
            ALBUM_FIELDS,
        );
        Ok(self.get::<AlbumsResponse>(&path, &query).await?.items)
    }

    pub async fn get_tracks_sorted(
        &self,
        sort_by: &str,
        sort_order: &str,
        limit: usize,
    ) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let limit = limit.to_string();
        let query = with_fields(
            &[
                ("Recursive", "true"),
                ("IncludeItemTypes", "Audio"),
                ("SortBy", sort_by),
                ("SortOrder", sort_order),
                ("Limit", limit.as_str()),
            ],
            TRACK_FIELDS,
        );
        Ok(self.get::<ItemsResponse>(&path, &query).await?.items)
    }

    pub async fn get_music_genres(&self, limit: usize) -> Result<Vec<Item>, SourceError> {
        let limit = limit.to_string();
        let query = [
            ("UserId", self.user_id()?),
            ("SortBy", "SortName"),
            ("SortOrder", "Ascending"),
            ("Limit", limit.as_str()),
        ];
        Ok(self
            .get::<ItemsResponse>("/MusicGenres", &query)
            .await?
            .items)
    }

    pub async fn get_genre_albums(
        &self,
        genre_id: &str,
        limit: usize,
    ) -> Result<Vec<AlbumItem>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let limit = limit.to_string();
        let query = with_fields(
            &[
                ("GenreIds", genre_id),
                ("Recursive", "true"),
                ("IncludeItemTypes", "MusicAlbum"),
                ("SortBy", "SortName"),
                ("SortOrder", "Ascending"),
                ("Limit", limit.as_str()),
            ],
            ALBUM_FIELDS,
        );
        Ok(self.get::<AlbumsResponse>(&path, &query).await?.items)
    }

    pub async fn get_genre_tracks(
        &self,
        genre_id: &str,
        limit: usize,
    ) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let limit = limit.to_string();
        let query = with_fields(
            &[
                ("GenreIds", genre_id),
                ("Recursive", "true"),
                ("IncludeItemTypes", "Audio"),
                ("SortBy", "PlayCount,SortName"),
                ("SortOrder", "Descending"),
                ("Limit", limit.as_str()),
            ],
            TRACK_FIELDS,
        );
        Ok(self.get::<ItemsResponse>(&path, &query).await?.items)
    }

    pub async fn get_playlists(&self) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let mut query = with_fields(PLAYLIST_QUERY, PLAYLIST_FIELDS);
        query.push(("SortBy", "SortName"));
        query.push(("SortOrder", "Ascending"));
        self.get_items_paginated(&path, &query).await
    }

    pub async fn get_playlist_items(&self, playlist_id: &str) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Playlists/{}/Items", enc(playlist_id));
        let query = with_fields(&[("UserId", self.user_id()?)], TRACK_FIELDS);
        self.get_items_paginated(&path, &query).await
    }

    pub async fn get_artists(&self) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let query = [
            ("IncludeItemTypes", "MusicArtist"),
            ("Recursive", "true"),
            ("SortBy", "SortName"),
            ("SortOrder", "Ascending"),
        ];
        self.get_items_paginated(&path, &query).await
    }

    pub async fn get_favorite_items(&self) -> Result<Vec<Item>, SourceError> {
        let path = format!("/Users/{}/Items", enc(self.user_id()?));
        let query = with_fields(
            &[
                ("Filters", "IsFavorite"),
                ("IncludeItemTypes", "Audio"),
                ("Recursive", "true"),
                ("SortBy", "SortName"),
                ("SortOrder", "Ascending"),
            ],
            TRACK_FIELDS,
        );
        self.get_items_paginated(&path, &query).await
    }

    /// Direct progressive stream URL for lossless / original quality.
    pub fn stream_url(&self, item_id: &str) -> String {
        let path = format!("{}/Audio/{}/stream", self.base_url, enc(item_id));
        if let Ok(mut url) = reqwest::Url::parse(&path) {
            {
                let mut pairs = url.query_pairs_mut();
                pairs.append_pair("static", "true");
                if let Some(token) = &self.access_token {
                    pairs.append_pair("api_key", token);
                }
            }
            return url.to_string();
        }
        let mut url = format!("{path}?static=true");
        if let Some(token) = &self.access_token {
            url.push_str(&format!("&api_key={}", enc(token)));
        }
        url
    }

    /// Quality-aware stream URL: `High` plays the original file untouched, while
    /// `Normal` and `Low` ask Jellyfin's universal audio endpoint for an Opus
    /// transcode capped at the requested bitrate.
    pub fn stream_url_for_quality(&self, item_id: &str, quality: StreamQuality) -> String {
        let max_bitrate = match quality {
            StreamQuality::High => return self.stream_url(item_id),
            StreamQuality::Normal => 256_000,
            StreamQuality::Low => 128_000,
        };
        let mut params = vec![
            format!("maxStreamingBitrate={max_bitrate}"),
            "audioCodec=opus".to_string(),
            "container=opus,ogg,aac,mp3,flac,m4a".to_string(),
            "transcodingContainer=ogg".to_string(),
            "transcodingProtocol=http".to_string(),
            format!("deviceId={}", enc(&self.device_id)),
        ];
        if let Some(user_id) = &self.user_id {
            params.push(format!("userId={}", enc(user_id)));
        }
        if let Some(token) = &self.access_token {
            params.push(format!("api_key={}", enc(token)));
        }
        format!(
            "{}/Audio/{}/universal?{}",
            self.base_url,
            enc(item_id),
            params.join("&")
        )
    }

    pub fn web_item_url(&self, item_id: &str) -> String {
        format!("{}/web/#/details?id={}", self.base_url, enc(item_id))
    }

    pub async fn create_playlist(
        &self,
        name: &str,
        item_ids: &[String],
    ) -> Result<String, SourceError> {
        let body = CreatePlaylistRequest {
            name,
            user_id: self.user_id()?,
            media_type: "Audio",
            is_public: true,
            ids: item_ids.iter().map(String::as_str).collect(),
        };
        let response = Self::send(
            self.authorized(reqwest::Method::POST, "/Playlists")?
                .json(&body),
            "Failed to create playlist",
        )
        .await?;
        let created: PlaylistCreationResult = response
            .json()
            .await
            .map_err(|error| SourceError::Backend(error.to_string()))?;
        Ok(created.id)
    }

    pub async fn update_playlist(
        &self,
        playlist_id: &str,
        name: Option<&str>,
        overview: Option<&str>,
        is_public: Option<bool>,
    ) -> Result<(), SourceError> {
        let body = UpdatePlaylistRequest {
            name,
            overview,
            is_public,
        };
        let response = self
            .authorized(
                reqwest::Method::POST,
                &format!("/Playlists/{}", enc(playlist_id)),
            )?
            .json(&body)
            .send()
            .await
            .map_err(SourceError::from_request)?;
        status_only(&response, "Jellyfin: update playlist")
    }

    pub async fn delete_item(&self, item_id: &str) -> Result<(), SourceError> {
        let response = self
            .authorized(reqwest::Method::DELETE, &format!("/Items/{}", enc(item_id)))?
            .send()
            .await
            .map_err(SourceError::from_request)?;
        status_only(&response, "Jellyfin: delete item")
    }

    pub async fn add_to_playlist(
        &self,
        playlist_id: &str,
        item_ids: &[String],
    ) -> Result<Vec<String>, SourceError> {
        let user_id = self.user_id()?;
        let mut added = Vec::with_capacity(item_ids.len());
        let path = format!("/Playlists/{}/Items", enc(playlist_id));
        for chunk in item_ids.chunks(PLAYLIST_ADD_BATCH) {
            let joined = chunk.join(",");
            let response = self
                .authorized(reqwest::Method::POST, &path)?
                .query(&[("Ids", joined.as_str()), ("UserId", user_id)])
                .send()
                .await
                .map_err(SourceError::from_request)?;
            status_only(&response, "Jellyfin: add items to playlist")?;
            added.extend(chunk.iter().cloned());
        }
        Ok(added)
    }

    pub async fn remove_from_playlist(
        &self,
        playlist_id: &str,
        entry_id: &str,
    ) -> Result<(), SourceError> {
        let response = self
            .authorized(
                reqwest::Method::DELETE,
                &format!("/Playlists/{}/Items", enc(playlist_id)),
            )?
            .query(&[("EntryIds", entry_id)])
            .send()
            .await
            .map_err(SourceError::from_request)?;
        status_only(&response, "Jellyfin: remove item from playlist")
    }

    pub async fn move_playlist_item(
        &self,
        playlist_id: &str,
        entry_id: &str,
        new_index: u32,
    ) -> Result<(), SourceError> {
        let response = self
            .authorized(
                reqwest::Method::POST,
                &format!(
                    "/Playlists/{}/Items/{}/Move/{new_index}",
                    enc(playlist_id),
                    enc(entry_id)
                ),
            )?
            .header("Content-Length", "0")
            .send()
            .await
            .map_err(SourceError::from_request)?;
        status_only(&response, "Jellyfin: move playlist item")
    }

    /// Jellyfin's `ImageController.SetItemImage` decodes the request body via
    /// `FromBase64Transform`, so the image bytes must be standard base64 text.
    pub async fn set_playlist_image(
        &self,
        playlist_id: &str,
        image: &[u8],
        content_type: &str,
    ) -> Result<(), SourceError> {
        let encoded = base64::engine::general_purpose::STANDARD.encode(image);
        Self::send(
            self.authorized_with_timeout(
                reqwest::Method::POST,
                &format!("/Items/{}/Images/Primary", enc(playlist_id)),
                SYNC_TIMEOUT,
            )?
            .header("Content-Type", content_type)
            .body(encoded),
            "Failed to upload playlist image",
        )
        .await
        .map(|_| ())
    }

    async fn report(
        &self,
        path: &str,
        body: &PlaybackProgressRequest<'_>,
        what: &str,
    ) -> Result<(), SourceError> {
        let response = self
            .authorized(reqwest::Method::POST, path)?
            .json(body)
            .send()
            .await
            .map_err(SourceError::from_request)?;
        status_only(&response, what)
    }

    pub async fn report_playback_start(&self, item_id: &str) -> Result<(), SourceError> {
        self.report_playback_start_full(&PlaybackStateReport {
            item_id: item_id.to_string(),
            ..Default::default()
        })
        .await
    }

    pub async fn report_playback_start_full(
        &self,
        state: &PlaybackStateReport,
    ) -> Result<(), SourceError> {
        self.report(
            "/Sessions/Playing",
            &PlaybackProgressRequest {
                item_id: &state.item_id,
                position_ticks: state.position_ticks,
                is_paused: Some(state.is_paused),
                can_seek: Some(true),
                volume_level: state.volume_level,
                is_muted: state.is_muted,
                repeat_mode: state.repeat_mode,
                playlist_item_id: state.playlist_item_id.as_deref(),
                now_playing_queue: &state.now_playing_queue,
            },
            "Jellyfin: report playback start",
        )
        .await
    }

    pub async fn report_playback_progress(
        &self,
        item_id: &str,
        position_ticks: u64,
        is_paused: bool,
    ) -> Result<(), SourceError> {
        self.report_playback_progress_full(&PlaybackStateReport {
            item_id: item_id.to_string(),
            position_ticks,
            is_paused,
            ..Default::default()
        })
        .await
    }

    pub async fn report_playback_progress_full(
        &self,
        state: &PlaybackStateReport,
    ) -> Result<(), SourceError> {
        self.report(
            "/Sessions/Playing/Progress",
            &PlaybackProgressRequest {
                item_id: &state.item_id,
                position_ticks: state.position_ticks,
                is_paused: Some(state.is_paused),
                can_seek: Some(true),
                volume_level: state.volume_level,
                is_muted: state.is_muted,
                repeat_mode: state.repeat_mode,
                playlist_item_id: state.playlist_item_id.as_deref(),
                now_playing_queue: &state.now_playing_queue,
            },
            "Jellyfin: report playback progress",
        )
        .await
    }

    pub async fn report_playback_stopped(
        &self,
        item_id: &str,
        position_ticks: u64,
    ) -> Result<(), SourceError> {
        self.report(
            "/Sessions/Playing/Stopped",
            &PlaybackProgressRequest {
                item_id,
                position_ticks,
                is_paused: None,
                can_seek: None,
                volume_level: None,
                is_muted: None,
                repeat_mode: None,
                playlist_item_id: None,
                now_playing_queue: &[],
            },
            "Jellyfin: report playback stopped",
        )
        .await
    }

    /// Validate the connection + token. Hits `GET /Users/Me` (token-gated, present
    /// on every Jellyfin) rather than `POST /Sessions/Ping`, which 404s on 10.11+.
    pub async fn ping(&self) -> Result<(), SourceError> {
        self.current_user().await.map(|_| ())
    }

    pub async fn set_favorite(&self, item_id: &str, on: bool) -> Result<(), SourceError> {
        let path = format!(
            "/Users/{}/FavoriteItems/{}",
            enc(self.user_id()?),
            enc(item_id)
        );
        let (method, what) = if on {
            (reqwest::Method::POST, "Jellyfin: mark favorite")
        } else {
            (reqwest::Method::DELETE, "Jellyfin: unmark favorite")
        };
        let response = self
            .authorized(method, &path)?
            .send()
            .await
            .map_err(SourceError::from_request)?;
        status_only(&response, what)
    }

    /// Record a play in Jellyfin's user activity/play-count store.
    pub async fn mark_played(
        &self,
        item_id: &str,
        played_at_unix: Option<i64>,
    ) -> Result<(), SourceError> {
        let path = format!(
            "/Users/{}/PlayedItems/{}",
            enc(self.user_id()?),
            enc(item_id)
        );
        let mut request = self.authorized(reqwest::Method::POST, &path)?;
        if let Some(ts) = played_at_unix {
            let formatted = crate::source::format_rfc3339_utc(ts);
            request = request.query(&[("datePlayed", formatted.as_str())]);
        }
        let response = request.send().await.map_err(SourceError::from_request)?;
        status_only(&response, "Jellyfin: mark played")
    }
}

/// Convert a Jellyfin `Item` into a Kopuz `Track`. The cover holds the bare
/// image tag so the cover resolver expands it against the item itself.
pub fn item_to_track(item: Item) -> Track {
    let artists: Vec<String> = item
        .artists
        .clone()
        .map(|list| {
            list.into_iter()
                .map(|artist| artist.trim().to_string())
                .filter(|artist| !artist.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|list| !list.is_empty())
        .unwrap_or_else(|| {
            item.album_artist
                .as_deref()
                .map(str::trim)
                .filter(|artist| !artist.is_empty())
                .map(str::to_string)
                .into_iter()
                .collect()
        });
    let artist = if !artists.is_empty() {
        artists.join(", ")
    } else {
        item.album_artist
            .as_deref()
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    };
    let sample_rate = item.audio_sample_rate().unwrap_or(0);
    let bit_depth = item.audio_bit_depth().unwrap_or(0);
    let bitrate_kbps = item.audio_bitrate().unwrap_or(0) / 1000;
    let replay_gain = item.replay_gain();
    let cover = item.primary_image();
    let credits = item
        .artist_items
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter(|artist| !artist.name.trim().is_empty())
        .map(|artist| match artist.id.is_empty() {
            true => ArtistCredit::unlinked(&artist.name),
            false => ArtistCredit::linked(&artist.name, &artist.id),
        })
        .collect();
    let plays = item
        .user_data
        .as_ref()
        .and_then(|data| data.play_count)
        .filter(|count| *count > 0)
        .map(|count| count.to_string());
    Track {
        id: TrackId::Server {
            service: MusicService::Jellyfin,
            item_id: item.id,
        },
        cover,
        album_id: item
            .album_id
            .as_deref()
            .map(|id| format!("jellyfin:{id}"))
            .unwrap_or_default(),
        title: item.name,
        artist,
        album: item.album.unwrap_or_default(),
        duration: item.run_time_ticks.unwrap_or(0) / 10_000_000,
        khz: sample_rate,
        bitrate: bitrate_kbps.min(u16::MAX as u32) as u16,
        bit_depth,
        bpm: None,
        track_number: item.index_number,
        disc_number: item.parent_index_number,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: item.playlist_item_id,
        artists,
        credits,
        replay_gain,
        explicit: false,
        plays,
        counterpart: None,
    }
}

fn escape_auth_param(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if ch.is_control() {
            continue;
        }
        if ch == '\\' || ch == '"' {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Standard `MediaBrowser` authorization header for Jellyfin 10.9+ endpoints.
pub fn authorization_header(device_id: &str, token: Option<&str>) -> String {
    let device_id = escape_auth_param(device_id);
    let mut header = format!(
        "MediaBrowser Client=\"Kopuz\", Device=\"Kopuz\", DeviceId=\"{device_id}\", Version=\"{APP_VERSION}\""
    );
    if let Some(token) = token {
        let token = escape_auth_param(token);
        header.push_str(&format!(", Token=\"{token}\""));
    }
    header
}

fn status_only(response: &reqwest::Response, what: &str) -> Result<(), SourceError> {
    if response.status().is_success() {
        Ok(())
    } else {
        Err(SourceError::from_status(response.status(), what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_normalization_gains() {
        let item: Item = serde_json::from_str(
            r#"{
                "Name": "T",
                "Id": "1",
                "Type": "Audio",
                "NormalizationGain": -7.5,
                "AlbumNormalizationGain": -5.25
            }"#,
        )
        .unwrap();

        let gain = item.replay_gain();
        assert_eq!(gain.track_gain_db, Some(-7.5));
        assert_eq!(gain.album_gain_db, Some(-5.25));
        assert_eq!(gain.track_peak, None);
        assert_eq!(gain.album_peak, None);
    }

    #[test]
    fn an_item_from_an_older_server_reports_nothing() {
        let item: Item =
            serde_json::from_str(r#"{"Name": "T", "Id": "1", "Type": "Audio"}"#).unwrap();
        assert_eq!(item.replay_gain(), ReplayGainInfo::default());
    }

    #[test]
    fn a_stream_url_carries_the_token_only_when_signed_in() {
        let signed_in = JellyfinClient::new("https://jf.test/", Some("tok"), "dev", Some("u"));
        assert_eq!(
            signed_in.stream_url("i1"),
            "https://jf.test/Audio/i1/stream?static=true&api_key=tok"
        );
        let anonymous = JellyfinClient::new("https://jf.test", None, "dev", None);
        assert_eq!(
            anonymous.stream_url("i1"),
            "https://jf.test/Audio/i1/stream?static=true"
        );
    }

    #[test]
    fn stream_quality_switches_between_direct_play_and_universal_transcoding() {
        let client = JellyfinClient::new("https://jf.test", Some("tok"), "dev-1", Some("u-1"));

        let high = client.stream_url_for_quality("i1", StreamQuality::High);
        assert_eq!(
            high,
            "https://jf.test/Audio/i1/stream?static=true&api_key=tok"
        );

        let normal = client.stream_url_for_quality("i1", StreamQuality::Normal);
        assert!(normal.starts_with("https://jf.test/Audio/i1/universal?"));
        assert!(normal.contains("maxStreamingBitrate=256000"));
        assert!(normal.contains("audioCodec=opus"));
        assert!(normal.contains("userId=u-1"));
        assert!(normal.contains("api_key=tok"));

        let low = client.stream_url_for_quality("i1", StreamQuality::Low);
        assert!(low.contains("maxStreamingBitrate=128000"));
    }

    #[test]
    fn authorization_header_formats_standard_mediabrowser_scheme() {
        let header = authorization_header("dev-42", Some("secret"));
        assert!(header.starts_with("MediaBrowser Client=\"Kopuz\""));
        assert!(header.contains("DeviceId=\"dev-42\""));
        assert!(header.contains("Token=\"secret\""));

        let unauthenticated = authorization_header("dev-42", None);
        assert!(!unauthenticated.contains("Token="));
    }

    #[test]
    fn authorization_header_escapes_quotes_and_strips_crlf() {
        let header = authorization_header("dev\"\\\r\nEvil", Some("tok\"1\r\nX-Inject: 1"));
        assert!(!header.contains('\r'));
        assert!(!header.contains('\n'));
        assert!(header.contains(r#"DeviceId="dev\"\\Evil""#));
        assert!(header.contains(r#"Token="tok\"1X-Inject: 1""#));
        reqwest::header::HeaderValue::from_str(&header)
            .expect("sanitized auth header must be a valid HTTP header value");
    }

    #[test]
    fn item_to_track_prefers_track_artists_over_album_artist() {
        let compilation: Item = serde_json::from_value(serde_json::json!({
            "Name": "Track A",
            "Id": "t1",
            "Type": "Audio",
            "AlbumArtist": "Various Artists",
            "Artists": ["Performer One", "Performer Two"]
        }))
        .unwrap();
        let track = item_to_track(compilation);
        assert_eq!(track.artist, "Performer One, Performer Two");
        assert_eq!(track.artists, ["Performer One", "Performer Two"]);

        let fallback: Item = serde_json::from_value(serde_json::json!({
            "Name": "Track B",
            "Id": "t2",
            "Type": "Audio",
            "AlbumArtist": "Solo Artist",
            "Artists": []
        }))
        .unwrap();
        let track = item_to_track(fallback);
        assert_eq!(track.artist, "Solo Artist");
        assert_eq!(track.artists, ["Solo Artist"]);
    }

    #[test]
    fn url_builders_percent_encode_segments_and_query_params() {
        let client = JellyfinClient::new(
            "https://jf.test/sub/",
            Some("tok&x=1+2"),
            "dev 1",
            Some("u/1"),
        );
        let stream = client.stream_url("item/1?a=b");
        assert!(
            stream.starts_with("https://jf.test/sub/Audio/item%2F1%3Fa%3Db/stream?"),
            "got: {stream}"
        );
        let parsed = reqwest::Url::parse(&stream).unwrap();
        let api_key = parsed
            .query_pairs()
            .find_map(|(k, v)| (k == "api_key").then(|| v.into_owned()));
        assert_eq!(api_key.as_deref(), Some("tok&x=1+2"));

        let avatar = client.user_avatar_url("user/1", "tag&z=9");
        assert!(
            avatar.starts_with("https://jf.test/sub/Users/user%2F1/Images/Primary?"),
            "got: {avatar}"
        );
        let parsed_avatar = reqwest::Url::parse(&avatar).unwrap();
        let tag = parsed_avatar
            .query_pairs()
            .find_map(|(k, v)| (k == "tag").then(|| v.into_owned()));
        assert_eq!(tag.as_deref(), Some("tag&z=9"));
    }

    #[tokio::test]
    async fn set_playlist_image_uploads_standard_base64_body() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let raw_png = b"\x89PNG\r\n\x1a\n\x00\x01\x02\xff";
        let expected_b64 = base64::engine::general_purpose::STANDARD.encode(raw_png);

        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            loop {
                let n = stream.read(&mut tmp).await.expect("read");
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                    let cl: usize = head
                        .lines()
                        .find_map(|line| {
                            let (k, v) = line.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    if buf.len() >= pos + 4 + cl {
                        break;
                    }
                }
            }
            let pos = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            let head = String::from_utf8_lossy(&buf[..pos]).to_string();
            let body = String::from_utf8(buf[pos + 4..].to_vec()).expect("base64 utf-8");
            let reply = "HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(reply.as_bytes()).await;
            (head, body)
        });

        let client = JellyfinClient::new(&format!("http://{addr}"), Some("tok"), "dev", Some("u1"));
        client
            .set_playlist_image("pl-1", raw_png, "image/png")
            .await
            .expect("upload succeeds");

        let (head, body) = server.await.expect("server");
        assert!(head.starts_with("POST /Items/pl-1/Images/Primary "));
        assert!(
            head.to_ascii_lowercase()
                .contains("content-type: image/png")
        );
        assert_eq!(body, expected_b64);
    }

    #[tokio::test]
    async fn track_pagination_sends_stable_sort_and_artists_paginate_all_pages() {
        use std::sync::{Arc, Mutex};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_srv = Arc::clone(&seen);

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let raw = String::from_utf8_lossy(&buf[..n]);
                let target = raw
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or_default()
                    .to_string();
                seen_srv.lock().unwrap().push(target.clone());

                let parsed = reqwest::Url::parse(&format!("http://localhost{target}")).unwrap();
                let start: usize = parsed
                    .query_pairs()
                    .find_map(|(k, v)| (k == "StartIndex").then(|| v.parse().ok()).flatten())
                    .unwrap_or(0);
                let is_artist = parsed
                    .query_pairs()
                    .any(|(k, v)| k == "IncludeItemTypes" && v == "MusicArtist");

                let body = if is_artist {
                    if start == 0 {
                        let items: Vec<_> = (0..SYNC_PAGE_SIZE)
                            .map(|i| serde_json::json!({ "Id": format!("ar-{i}"), "Name": format!("Artist {i}") }))
                            .collect();
                        serde_json::json!({ "Items": items, "TotalRecordCount": SYNC_PAGE_SIZE + 2 })
                            .to_string()
                    } else {
                        serde_json::json!({
                            "Items": [
                                { "Id": "ar-500", "Name": "Artist 500" },
                                { "Id": "ar-501", "Name": "Artist 501" }
                            ],
                            "TotalRecordCount": SYNC_PAGE_SIZE + 2
                        })
                        .to_string()
                    }
                } else {
                    serde_json::json!({ "Items": [{ "Id": "t1", "Name": "Song" }] }).to_string()
                };
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        });

        let client = JellyfinClient::new(&format!("http://{addr}"), Some("tok"), "dev", Some("u1"));
        let tracks = client
            .get_music_library_items_paginated("lib-1", 0, 50)
            .await
            .expect("tracks");
        assert_eq!(tracks.len(), 1);

        let artists = client.get_artists().await.expect("artists");
        assert_eq!(artists.len(), SYNC_PAGE_SIZE + 2);

        let requests = seen.lock().unwrap().clone();
        assert!(
            requests[0].contains("SortBy=SortName")
                && !requests[0].contains("SortBy=SortName%2CId")
                && requests[0].contains("SortOrder=Ascending"),
            "track pagination must use valid ItemSortBy enum values: {}",
            requests[0]
        );
        assert!(
            requests
                .iter()
                .any(|r| r.contains("IncludeItemTypes=MusicArtist") && r.contains("StartIndex=0")),
            "expected first artist page: {requests:?}"
        );
        assert!(
            requests.iter().any(|r| r.contains("IncludeItemTypes=MusicArtist") && r.contains("StartIndex=500")),
            "expected second artist page: {requests:?}"
        );
    }

    #[test]
    fn item_fields_only_use_valid_jellyfin_enum_values() {
        let valid = [
            "DateCreated",
            "DateLastMediaAdded",
            "MediaSources",
            "Genres",
            "Overview",
            "ChildCount",
        ];
        for list in [TRACK_FIELDS, ALBUM_FIELDS, PLAYLIST_FIELDS] {
            for field in list {
                assert!(
                    valid.contains(field),
                    "unexpected ItemFields value: {field}"
                );
            }
        }
        let query = with_fields(&[("UserId", "u1")], TRACK_FIELDS);
        assert_eq!(query[0], ("UserId", "u1"));
        assert_eq!(
            query.iter().filter(|(k, _)| *k == "Fields").count(),
            TRACK_FIELDS.len()
        );
    }

    #[test]
    fn playlist_query_includes_file_based_unknown_media_type() {
        let media_types = PLAYLIST_QUERY
            .iter()
            .find_map(|(k, v)| (*k == "MediaTypes").then_some(*v))
            .expect("MediaTypes query param");
        let types: Vec<&str> = media_types.split(',').collect();
        assert!(types.contains(&"Audio"));
        assert!(types.contains(&"Unknown"));
        assert!(!types.contains(&"Video"));
    }
}
