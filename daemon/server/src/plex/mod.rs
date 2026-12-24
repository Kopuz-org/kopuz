//! Clean-room Plex Media Server client (`X-Plex-Token` auth, music library sync,
//! synced/plain lyrics streams, remote/TV timeline playback control, and
//! Plex Smart Playlist rule builder & CRUD).

use std::collections::HashMap;
use std::time::Duration;

use config::MusicService;
use reader::{Album, ArtistCredit, Track, TrackId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::source::SourceError;

/// A single filter predicate in a Plex Smart Playlist URI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlexSmartRule {
    /// Plex track filter key (e.g. `track.genre`, `artist.title`, `track.userRating`, `album.year`).
    pub field: String,
    /// Plex operator suffix (`""` for equals, `"!"` for not-equals, `">>"` for gt, `"<<"` for lt).
    pub op: String,
    pub value: String,
}

/// Specification for creating or editing a Plex Smart Playlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlexSmartPlaylist {
    pub title: String,
    pub section_id: String,
    pub machine_identifier: String,
    pub match_all: bool,
    pub rules: Vec<PlexSmartRule>,
    pub sort: Option<String>,
    pub limit: Option<u32>,
}

impl PlexSmartPlaylist {
    /// Encode into the `server://<machineId>/com.plexapp.plugins.library/library/sections/<id>/all?...`
    /// URI that Plex Media Server stores for smart audio playlists.
    pub fn build_uri(&self) -> String {
        let mut params = vec!["type=10".to_string()];
        if !self.match_all && self.rules.len() > 1 {
            params.push("push=1".to_string());
        }
        for (i, rule) in self.rules.iter().enumerate() {
            if !self.match_all && i > 0 {
                params.push("or=1".to_string());
            }
            let key = format!("{}{}", rule.field, rule.op);
            params.push(format!(
                "{}={}",
                urlencoding::encode(&key),
                urlencoding::encode(&rule.value)
            ));
        }
        if !self.match_all && self.rules.len() > 1 {
            params.push("pop=1".to_string());
        }
        if let Some(sort) = &self.sort {
            params.push(format!("sort={}", urlencoding::encode(sort)));
        }
        if let Some(limit) = self.limit {
            params.push(format!("limit={limit}"));
        }
        format!(
            "server://{}/com.plexapp.plugins.library/library/sections/{}/all?{}",
            urlencoding::encode(&self.machine_identifier),
            urlencoding::encode(&self.section_id),
            params.join("&")
        )
    }
}

/// `type` values of a section listing.
const ARTISTS: u8 = 8;
const ALBUMS: u8 = 9;
const TRACKS: u8 = 10;

/// How many items one listing request asks for, so no answer takes a server long to begin.
const PAGE: usize = 1000;

/// A client that gives up on a server which accepts but never answers.
fn http_client() -> reqwest::Client {
    utils::http::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_else(|_| utils::http::client())
}

/// Everything the music sections of a server hold.
#[derive(Default)]
pub struct PlexLibrary {
    pub albums: Vec<Album>,
    pub tracks: Vec<Track>,
    /// Each artist and the stored reference of its photo.
    pub artists: Vec<(ArtistCredit, Option<String>)>,
    /// The item id each media part is now listed under, for tracks stored under the part itself.
    pub ids_by_part: HashMap<String, String>,
}

pub struct PlexClient {
    http: reqwest::Client,
    base_url: String,
    token: String,
    server_id: tokio::sync::OnceCell<String>,
}

fn text<'a>(item: &'a Value, key: &str) -> Option<&'a str> {
    item.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// An unsigned server-relative cover ref, so `X-Plex-Token` is never persisted in SQLite.
fn cover_ref(path: &str) -> Option<String> {
    (path.starts_with('/') && !path.starts_with("//")).then(|| format!("plex:{path}"))
}

/// The number of the media part `key` names: `/library/parts/{part}/{file time}/file.flac`.
pub fn part_id(key: &str) -> Option<&str> {
    key.strip_prefix("/library/parts/")?.split('/').next()
}

/// A track is known by its rating key, which outlives a change of its file, and by its server, since downloads of every source share one table.
fn item_id(server_id: &str, rating_key: &str) -> String {
    match server_id {
        "" => rating_key.to_string(),
        server_id => format!("{server_id}-{rating_key}"),
    }
}

/// Library artists by folded name; two of the same name have no id.
fn artist_ids(artists: &[(ArtistCredit, Option<String>)]) -> HashMap<String, Option<String>> {
    let mut ids = HashMap::new();
    for (artist, _) in artists {
        ids.entry(utils::artist::normalize_artist_key(&artist.name))
            .and_modify(|id| *id = None)
            .or_insert_with(|| artist.id.clone());
    }
    ids
}

fn parse_artist(item: &Value) -> Option<(ArtistCredit, Option<String>)> {
    let artist = ArtistCredit::linked(text(item, "title")?, text(item, "ratingKey")?);
    Some((artist, text(item, "thumb").and_then(cover_ref)))
}

fn parse_album(item: &Value) -> Option<Album> {
    let genres: Vec<&str> = item
        .get("Genre")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|genre| text(genre, "tag"))
        .collect();
    Some(Album {
        id: format!("plex:{}", text(item, "ratingKey")?),
        title: text(item, "title").unwrap_or("Unknown").to_string(),
        artist: text(item, "parentTitle").unwrap_or_default().to_string(),
        genre: genres.join(", "),
        year: item
            .get("year")
            .and_then(Value::as_u64)
            .and_then(|year| u16::try_from(year).ok())
            .unwrap_or(0),
        cover_path: text(item, "thumb").and_then(cover_ref).map(Into::into),
        manual_cover: false,
        artist_id: text(item, "parentRatingKey").map(String::from),
        artist_key: None,
    })
}

fn parse_track(
    item: &Value,
    server_id: &str,
    artist_ids: &HashMap<String, Option<String>>,
) -> Option<Track> {
    // Without a media part there is nothing to stream.
    item.pointer("/Media/0/Part/0/key")
        .and_then(Value::as_str)?;
    let rating_key = text(item, "ratingKey")?;
    let album_artist = text(item, "grandparentTitle");
    let artist = text(item, "originalTitle")
        .or(album_artist)
        .unwrap_or("Unknown Artist");
    let same = |other: &str| {
        utils::artist::normalize_artist_key(other) == utils::artist::normalize_artist_key(artist)
    };
    // `grandparentRatingKey` is the album's artist, who need not be the one the track names.
    let credit = match (album_artist, text(item, "grandparentRatingKey")) {
        (Some(name), Some(id)) if same(name) => ArtistCredit::linked(name, id),
        _ => match artist_ids.get(&utils::artist::normalize_artist_key(artist)) {
            Some(Some(id)) => ArtistCredit::linked(artist, id),
            _ => ArtistCredit::unlinked(artist),
        },
    };
    Some(Track {
        id: TrackId::Server {
            service: MusicService::Plex,
            item_id: item_id(server_id, rating_key),
        },
        cover: text(item, "thumb")
            .or_else(|| text(item, "parentThumb"))
            .and_then(cover_ref),
        album_id: text(item, "parentRatingKey")
            .map(|id| format!("plex:{id}"))
            .unwrap_or_default(),
        title: text(item, "title").unwrap_or("Unknown").to_string(),
        artist: artist.to_string(),
        album: text(item, "parentTitle").unwrap_or_default().to_string(),
        duration: item.get("duration").and_then(Value::as_u64).unwrap_or(0) / 1000,
        // A listing does not say either.
        khz: 0,
        bit_depth: 0,
        bitrate: item
            .pointer("/Media/0/bitrate")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u64::from(u16::MAX)) as u16,
        bpm: None,
        track_number: item.get("index").and_then(Value::as_u64).map(|n| n as u32),
        disc_number: item
            .get("parentIndex")
            .and_then(Value::as_u64)
            .map(|n| n as u32),
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        credits: vec![credit],
        artists: vec![artist.to_string()],
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    })
}

impl PlexClient {
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            http: http_client(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token: token.into().trim().to_string(),
            server_id: tokio::sync::OnceCell::new(),
        }
    }

    async fn get_json(&self, path: &str) -> Result<Value, SourceError> {
        let url = format!("{}{path}", self.base_url);
        let resp = self
            .http
            .get(&url)
            .header("X-Plex-Token", &self.token)
            .header("Accept", "application/json")
            .header("X-Plex-Product", "Kopuz")
            .send()
            .await
            .map_err(SourceError::from_request)?;
        if !resp.status().is_success() {
            return Err(SourceError::from_status(resp.status(), path));
        }
        resp.json().await.map_err(SourceError::from_request)
    }

    /// Check the token and return the server's `machineIdentifier`. The root, not `/identity`, which answers without a token.
    pub async fn ping(&self) -> Result<String, SourceError> {
        let val = self.get_json("/").await?;
        Ok(val
            .pointer("/MediaContainer/machineIdentifier")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string())
    }

    async fn server_id(&self) -> Result<&str, SourceError> {
        self.server_id
            .get_or_try_init(|| self.ping())
            .await
            .map(String::as_str)
    }

    /// Discover music library section keys (`type == "artist"`).
    pub async fn music_sections(&self) -> Result<Vec<String>, SourceError> {
        let val = self.get_json("/library/sections").await?;
        Ok(val
            .pointer("/MediaContainer/Directory")
            .and_then(Value::as_array)
            .map(|dirs| {
                dirs.iter()
                    .filter(|d| d.get("type").and_then(Value::as_str) == Some("artist"))
                    .filter_map(|d| d.get("key").and_then(Value::as_str).map(String::from))
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Every item of `kind` in a library section.
    async fn section_items(&self, section: &str, kind: u8) -> Result<Vec<Value>, SourceError> {
        let mut items = Vec::new();
        loop {
            let mut val = self
                .get_json(&format!(
                    "/library/sections/{section}/all?type={kind}\
                     &X-Plex-Container-Start={}&X-Plex-Container-Size={PAGE}",
                    items.len()
                ))
                .await?;
            // A server that ignored the page answered with everything and no total.
            let total = val
                .pointer("/MediaContainer/totalSize")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let page = match val.pointer_mut("/MediaContainer/Metadata") {
                Some(Value::Array(page)) => std::mem::take(page),
                _ => Vec::new(),
            };
            let last = page.is_empty();
            items.extend(page);
            if last || items.len() as u64 >= total {
                return Ok(items);
            }
        }
    }

    /// Fetch the artists, albums and tracks of every music library section.
    pub async fn library(&self) -> Result<PlexLibrary, SourceError> {
        let server_id = self.server_id().await?;
        let mut library = PlexLibrary::default();
        let mut tracks = Vec::new();
        for section in self.music_sections().await? {
            let artists = self.section_items(&section, ARTISTS).await?;
            library
                .artists
                .extend(artists.iter().filter_map(parse_artist));
            let albums = self.section_items(&section, ALBUMS).await?;
            library.albums.extend(albums.iter().filter_map(parse_album));
            tracks.extend(self.section_items(&section, TRACKS).await?);
        }
        let artist_ids = artist_ids(&library.artists);
        for item in &tracks {
            let Some(track) = parse_track(item, server_id, &artist_ids) else {
                continue;
            };
            if let Some(part) = item
                .pointer("/Media/0/Part/0/key")
                .and_then(Value::as_str)
                .and_then(part_id)
            {
                library
                    .ids_by_part
                    .insert(part.to_string(), track.id.key().into_owned());
            }
            library.tracks.push(track);
        }
        Ok(library)
    }

    /// Search tracks and albums across the Plex server (`/hubs/search`).
    pub async fn search(&self, query: &str) -> Result<(Vec<Track>, Vec<Album>), SourceError> {
        let path = format!("/hubs/search?query={}&limit=30", urlencoding::encode(query));
        let (server_id, val) = tokio::try_join!(self.server_id(), self.get_json(&path))?;
        let hubs = val.pointer("/MediaContainer/Hub").and_then(Value::as_array);
        let items = |kind: &'static str| {
            hubs.into_iter()
                .flatten()
                .filter(move |hub| text(hub, "type") == Some(kind))
                .filter_map(|hub| hub.get("Metadata").and_then(Value::as_array))
                .flatten()
        };
        Ok((
            items("track")
                .filter_map(|item| parse_track(item, server_id, &HashMap::new()))
                .collect(),
            items("album").filter_map(parse_album).collect(),
        ))
    }

    /// Fetch synced (`.lrc`) or plain (`.txt`) lyrics attached to a Plex track stream.
    pub async fn fetch_lyrics(&self, stream_key: &str) -> Result<String, SourceError> {
        if !stream_key.starts_with('/') || stream_key.starts_with("//") {
            return Err(SourceError::InvalidInput(
                "Plex lyrics stream_key must be a server-relative path".into(),
            ));
        }
        let url = format!("{}{stream_key}", self.base_url);
        let resp = self
            .http
            .get(&url)
            .header("X-Plex-Token", &self.token)
            .send()
            .await
            .map_err(SourceError::from_request)?;
        if !resp.status().is_success() {
            return Err(SourceError::from_status(resp.status(), "plex lyrics"));
        }
        resp.text()
            .await
            .map_err(|e| SourceError::Backend(e.to_string()))
    }

    /// Create a Plex Smart Playlist from a [`PlexSmartPlaylist`] rule specification.
    pub async fn create_smart_playlist(
        &self,
        spec: &PlexSmartPlaylist,
    ) -> Result<String, SourceError> {
        let uri = spec.build_uri();
        let url = format!("{}/playlists", self.base_url);
        let resp = self
            .http
            .post(&url)
            .header("X-Plex-Token", &self.token)
            .header("Accept", "application/json")
            .query(&[
                ("type", "audio"),
                ("title", spec.title.as_str()),
                ("smart", "1"),
                ("uri", uri.as_str()),
            ])
            .send()
            .await
            .map_err(SourceError::from_request)?;
        if !resp.status().is_success() {
            return Err(SourceError::from_status(
                resp.status(),
                "plex create smart playlist",
            ));
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| SourceError::Backend(e.to_string()))?;
        val.pointer("/MediaContainer/Metadata/0/ratingKey")
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| SourceError::Backend("missing ratingKey in smart playlist reply".into()))
    }

    /// Issue a Plex remote/TV player control command (`play`, `pause`, `skipNext`, `skipPrevious`).
    pub async fn remote_control_command(
        &self,
        target_client_id: &str,
        action: &str,
        command_id: u64,
    ) -> Result<(), SourceError> {
        if !matches!(
            action,
            "play"
                | "pause"
                | "stop"
                | "skipNext"
                | "skipPrevious"
                | "stepForward"
                | "stepBack"
                | "seekTo"
                | "setParameters"
        ) {
            return Err(SourceError::InvalidInput(format!(
                "unsupported Plex remote control action '{action}'"
            )));
        }
        let url = format!("{}/player/playback/{action}", self.base_url);
        let resp = self
            .http
            .get(&url)
            .header("X-Plex-Token", &self.token)
            .header("X-Plex-Target-Client-Identifier", target_client_id)
            .query(&[("commandID", command_id.to_string())])
            .send()
            .await
            .map_err(SourceError::from_request)?;
        if !resp.status().is_success() {
            return Err(SourceError::from_status(
                resp.status(),
                "plex remote control",
            ));
        }
        Ok(())
    }

    /// Direct-play stream URL for a track, by the media part it has right now.
    pub async fn track_stream_url(&self, item_id: &str) -> Result<String, SourceError> {
        // A queue or library saved before tracks went by rating key names the part itself.
        if item_id.starts_with('/') {
            return Ok(self.stream_url(item_id));
        }
        let rating_key = item_id.rsplit('-').next().unwrap_or(item_id);
        let val = self
            .get_json(&format!(
                "/library/metadata/{}",
                urlencoding::encode(rating_key)
            ))
            .await?;
        val.pointer("/MediaContainer/Metadata/0/Media/0/Part/0/key")
            .and_then(Value::as_str)
            .map(|part| self.stream_url(part))
            .ok_or_else(|| SourceError::Backend("the track has no media file".into()))
    }

    /// Direct-play stream URL for a Plex media part key.
    fn stream_url(&self, part: &str) -> String {
        format!("{}{part}?X-Plex-Token={}", self.base_url, self.token)
    }
}

/// Official Plex.tv PIN OAuth sign-in (`POST /api/v2/pins?strong=true` → `app.plex.tv/auth`).
/// Requires no developer client secret; opens the Plex sign-in page in the user's browser and
/// polls until Plex returns an `authToken`, then answers with the token the server itself takes.
pub mod signin {
    use std::time::{Duration, Instant};

    use serde_json::Value;

    const PINS_URL: &str = "https://plex.tv/api/v2/pins";
    const AUTH_BASE: &str = "https://app.plex.tv/auth#?";
    const RESOURCES_URL: &str = "https://plex.tv/api/v2/resources";

    #[cfg(not(target_os = "android"))]
    pub async fn launch_signin_and_extract(
        server_url: &str,
        timeout: Duration,
    ) -> Result<String, String> {
        authorize_with(server_url, timeout, |url| {
            crate::open_url::open_url(url)
                .map_err(|err| format!("couldn't open the browser: {err}"))
        })
        .await
    }

    pub async fn authorize_with(
        server_url: &str,
        timeout: Duration,
        open: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<String, String> {
        let http = super::http_client();
        let client_id = uuid::Uuid::new_v4().to_string();
        let resp = http
            .post(PINS_URL)
            .query(&[("strong", "true")])
            .header("Accept", "application/json")
            .header("X-Plex-Product", "Kopuz")
            .header("X-Plex-Client-Identifier", &client_id)
            .header("X-Plex-Platform", std::env::consts::OS)
            .header("X-Plex-Device", "Kopuz")
            .send()
            .await
            .map_err(|e| format!("plex PIN request failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("plex PIN request failed: HTTP {}", resp.status()));
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| format!("invalid plex PIN response: {e}"))?;
        let pin_id = val
            .get("id")
            .and_then(Value::as_u64)
            .ok_or_else(|| "plex PIN response missing id".to_string())?;
        let code = val
            .get("code")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "plex PIN response missing code".to_string())?
            .to_string();

        let auth_url = format!(
            "{AUTH_BASE}clientID={}&code={}&context%5Bdevice%5D%5Bproduct%5D=Kopuz",
            urlencoding::encode(&client_id),
            urlencoding::encode(&code),
        );
        open(&auth_url)?;

        let deadline = Instant::now() + timeout;
        let poll_url = format!("{PINS_URL}/{pin_id}");
        loop {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            if Instant::now() > deadline {
                return Err(format!(
                    "Plex sign-in timed out after {}s — complete sign-in in your browser and try again",
                    timeout.as_secs()
                ));
            }
            let Ok(reply) = http
                .get(&poll_url)
                .query(&[("code", code.as_str())])
                .header("Accept", "application/json")
                .header("X-Plex-Product", "Kopuz")
                .header("X-Plex-Client-Identifier", &client_id)
                .send()
                .await
            else {
                continue;
            };
            if !reply.status().is_success() {
                continue;
            }
            let Ok(body) = reply.json::<Value>().await else {
                continue;
            };
            if let Some(token) = body
                .get("authToken")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty())
            {
                return Ok(server_token(&http, server_url, &client_id, token)
                    .await
                    .unwrap_or_else(|| token.to_string()));
            }
        }
    }

    /// The token of `server_url` for this account: a server someone else shared takes only the one plex.tv lists for it.
    async fn server_token(
        http: &reqwest::Client,
        server_url: &str,
        client_id: &str,
        account_token: &str,
    ) -> Option<String> {
        let json = async |request: reqwest::RequestBuilder| -> Result<Value, reqwest::Error> {
            request
                .header("Accept", "application/json")
                .send()
                .await?
                .error_for_status()?
                .json()
                .await
        };
        let failed = |error: reqwest::Error| {
            tracing::warn!(error = %error.without_url(), "could not look up the Plex server's own token");
        };
        let identity = format!("{}/identity", server_url.trim_end_matches('/'));
        let identity = json(http.get(identity)).await.map_err(failed).ok()?;
        let machine_id = identity
            .pointer("/MediaContainer/machineIdentifier")?
            .as_str()?;
        let resources = json(
            http.get(RESOURCES_URL)
                .query(&[("includeHttps", "1")])
                .header("X-Plex-Product", "Kopuz")
                .header("X-Plex-Client-Identifier", client_id)
                .header("X-Plex-Token", account_token),
        )
        .await
        .map_err(failed)
        .ok()?;
        access_token(&resources, machine_id)
    }

    pub(super) fn access_token(resources: &Value, machine_id: &str) -> Option<String> {
        resources
            .as_array()?
            .iter()
            .find(|resource| super::text(resource, "clientIdentifier") == Some(machine_id))
            .and_then(|resource| super::text(resource, "accessToken"))
            .map(str::to_string)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_plex_smart_playlist_filter_uri() {
        let spec = PlexSmartPlaylist {
            title: "90s Rock".into(),
            section_id: "3".into(),
            machine_identifier: "abc123def".into(),
            match_all: true,
            rules: vec![
                PlexSmartRule {
                    field: "track.genre".into(),
                    op: String::new(),
                    value: "Rock".into(),
                },
                PlexSmartRule {
                    field: "album.year".into(),
                    op: ">>".into(),
                    value: "1989".into(),
                },
            ],
            sort: Some("viewCount:desc".into()),
            limit: Some(100),
        };
        let uri = spec.build_uri();
        assert!(uri.starts_with(
            "server://abc123def/com.plexapp.plugins.library/library/sections/3/all?type=10"
        ));
        assert!(uri.contains("track.genre=Rock"));
        assert!(uri.contains("album.year%3E%3E=1989"));
        assert!(uri.contains("limit=100"));
    }

    fn track_item(original: Value, album_artist: &str) -> Value {
        serde_json::json!({
            "ratingKey": "4201",
            "title": "Paranoid Android",
            "originalTitle": original,
            "grandparentTitle": album_artist,
            "grandparentRatingKey": "900",
            "parentTitle": "OK Computer",
            "parentRatingKey": "901",
            "thumb": "/library/metadata/901/thumb/1",
            "duration": 383000,
            "index": 2,
            "parentIndex": 1,
            "Media": [{ "bitrate": 1024, "Part": [{ "key": "/library/parts/77/1690000000/file.flac" }] }]
        })
    }

    #[test]
    fn a_track_is_known_by_its_rating_key() {
        let item = track_item(Value::Null, "Radiohead");
        let track = parse_track(&item, "machine", &HashMap::new()).expect("track");
        assert_eq!(track.title, "Paranoid Android");
        assert_eq!(track.id.key(), "machine-4201");
        assert_eq!(
            track.cover.as_deref(),
            Some("plex:/library/metadata/901/thumb/1")
        );
        assert_eq!((track.bitrate, track.khz, track.bit_depth), (1024, 0, 0));
        assert_eq!(
            part_id("/library/parts/77/1690000000/file.flac"),
            Some("77")
        );
    }

    #[tokio::test]
    async fn a_track_stored_by_its_part_still_streams() {
        let client = PlexClient::new("http://192.168.1.5:32400/", "secret-tok");
        let url = client
            .track_stream_url("/library/parts/77/1/file.flac")
            .await;
        assert_eq!(
            url.unwrap(),
            "http://192.168.1.5:32400/library/parts/77/1/file.flac?X-Plex-Token=secret-tok"
        );
    }

    #[test]
    fn a_guest_never_takes_the_album_artists_id() {
        let known = artist_ids(&[
            (ArtistCredit::linked("Guest", "7"), None),
            (ArtistCredit::linked("Twin", "8"), None),
            (ArtistCredit::linked("twin", "9"), None),
        ]);
        for (original, name, id) in [
            (Value::Null, "Radiohead", Some("900")),
            ("".into(), "Radiohead", Some("900")),
            ("radiohead".into(), "Radiohead", Some("900")),
            ("Someone Else".into(), "Someone Else", None),
            ("Guest".into(), "Guest", Some("7")),
            ("Twin".into(), "Twin", None),
        ] {
            let item = track_item(original, "Radiohead");
            let track = parse_track(&item, "machine", &known).expect("track");
            let credit = &track.credits[0];
            assert_eq!((credit.name.as_str(), credit.id.as_deref()), (name, id));
        }
    }

    #[test]
    fn an_album_keeps_its_own_artist_year_and_genres() {
        let album = parse_album(&serde_json::json!({
            "ratingKey": "901",
            "title": "Hits",
            "parentTitle": "Various Artists",
            "parentRatingKey": "1",
            "year": 2001,
            "thumb": "/library/metadata/901/thumb/2",
            "Genre": [{ "tag": "Rock" }, { "tag": "Pop" }]
        }))
        .expect("album");
        assert_eq!(album.id, "plex:901");
        assert_eq!(album.artist, "Various Artists");
        assert_eq!(album.artist_id.as_deref(), Some("1"));
        assert_eq!((album.year, album.genre.as_str()), (2001, "Rock, Pop"));
    }

    #[test]
    fn a_shared_server_signs_in_with_its_own_token() {
        let resources = serde_json::json!([
            { "clientIdentifier": "mine", "accessToken": "a", "owned": true },
            { "clientIdentifier": "shared", "accessToken": "b", "owned": false },
            { "clientIdentifier": "phone", "accessToken": null }
        ]);
        let token = |machine_id| signin::access_token(&resources, machine_id);
        assert_eq!(token("shared").as_deref(), Some("b"));
        assert_eq!(token("phone"), None);
        assert_eq!(token("unknown"), None);
    }
}
