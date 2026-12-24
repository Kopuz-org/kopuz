//! Clean-room Plex Media Server client (`X-Plex-Token` auth, music library sync,
//! synced/plain lyrics streams, remote/TV timeline playback control, and
//! Plex Smart Playlist rule builder & CRUD).

use std::time::Duration;

use config::MusicService;
use reader::{ArtistCredit, Track, TrackId};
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

/// A client that gives up on a server which accepts but never answers.
fn http_client() -> reqwest::Client {
    utils::http::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_else(|_| utils::http::client())
}

pub struct PlexClient {
    http: reqwest::Client,
    base_url: String,
    token: String,
}

impl PlexClient {
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            http: http_client(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token: token.into().trim().to_string(),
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

    /// Fetch all audio tracks across every music library section (`type=10`).
    pub async fn all_tracks(&self) -> Result<Vec<Track>, SourceError> {
        let sections = self.music_sections().await?;
        let mut tracks = Vec::new();
        for section in sections {
            let val = self
                .get_json(&format!("/library/sections/{section}/all?type=10"))
                .await?;
            if let Some(arr) = val
                .pointer("/MediaContainer/Metadata")
                .and_then(Value::as_array)
            {
                for item in arr {
                    if let Some(t) = self.parse_track(item) {
                        tracks.push(t);
                    }
                }
            }
        }
        Ok(tracks)
    }

    /// Search tracks across the Plex server (`/hubs/search`).
    pub async fn search_tracks(&self, query: &str) -> Result<Vec<Track>, SourceError> {
        let encoded = urlencoding::encode(query);
        let val = self
            .get_json(&format!("/hubs/search?query={encoded}&limit=30"))
            .await?;
        let mut tracks = Vec::new();
        if let Some(hubs) = val.pointer("/MediaContainer/Hub").and_then(Value::as_array) {
            for hub in hubs {
                if hub.get("type").and_then(Value::as_str) == Some("track")
                    && let Some(items) = hub.get("Metadata").and_then(Value::as_array)
                {
                    tracks.extend(items.iter().filter_map(|item| self.parse_track(item)));
                }
            }
        }
        Ok(tracks)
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

    /// Direct-play stream URL for a Plex track part key (or `/library/metadata/{ratingKey}`).
    pub fn stream_url(&self, part_or_key: &str) -> String {
        let path = if part_or_key.starts_with('/') {
            part_or_key.to_string()
        } else {
            format!("/library/parts/{part_or_key}/file")
        };
        format!("{}{path}?X-Plex-Token={}", self.base_url, self.token)
    }

    pub fn parse_track(&self, item: &Value) -> Option<Track> {
        // Without a media part there is nothing to stream.
        let part_key = item
            .pointer("/Media/0/Part/0/key")
            .and_then(Value::as_str)?;
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("Unknown")
            .to_string();
        let artist = item
            .get("originalTitle")
            .or_else(|| item.get("grandparentTitle"))
            .and_then(Value::as_str)
            .unwrap_or("Unknown Artist")
            .to_string();
        let artist_id = item
            .get("grandparentRatingKey")
            .and_then(Value::as_str)
            .map(String::from);
        let album = item
            .get("parentTitle")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let album_id = item
            .get("parentRatingKey")
            .and_then(Value::as_str)
            .map(|id| format!("plex:{id}"))
            .unwrap_or_default();
        // Store an unsigned server-relative cover ref so `X-Plex-Token` is never persisted in SQLite.
        let thumb = item
            .get("thumb")
            .or_else(|| item.get("parentThumb"))
            .and_then(Value::as_str)
            .filter(|t| t.starts_with('/') && !t.starts_with("//"))
            .map(|t| format!("plex:{t}"));
        let duration = item
            .get("duration")
            .and_then(Value::as_u64)
            .map(|ms| ms / 1000)
            .unwrap_or(0);
        let bitrate = item
            .pointer("/Media/0/bitrate")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u64::from(u16::MAX)) as u16;
        let credits = vec![match artist_id {
            Some(aid) => ArtistCredit::linked(&artist, aid),
            None => ArtistCredit::unlinked(&artist),
        }];
        Some(Track {
            id: TrackId::Server {
                service: MusicService::Plex,
                item_id: part_key.to_string(),
            },
            cover: thumb,
            album_id,
            title,
            artist: artist.clone(),
            album,
            duration,
            khz: 44_100,
            bitrate,
            bit_depth: 16,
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
            credits,
            artists: vec![artist],
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        })
    }
}

/// Official Plex.tv PIN OAuth sign-in (`POST /api/v2/pins?strong=true` → `app.plex.tv/auth`).
/// Requires no developer client secret; opens the Plex sign-in page in the user's browser and
/// polls until Plex returns an `authToken` (`X-Plex-Token`).
pub mod signin {
    use std::time::{Duration, Instant};

    use serde_json::Value;

    const PINS_URL: &str = "https://plex.tv/api/v2/pins";
    const AUTH_BASE: &str = "https://app.plex.tv/auth#?";

    #[cfg(not(target_os = "android"))]
    pub async fn launch_signin_and_extract(timeout: Duration) -> Result<String, String> {
        authorize_with(timeout, |url| {
            crate::open_url::open_url(url)
                .map_err(|err| format!("couldn't open the browser: {err}"))
        })
        .await
    }

    pub async fn authorize_with(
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
                return Ok(token.to_string());
            }
        }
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

    #[test]
    fn parses_plex_track_with_direct_stream_url() {
        let client = PlexClient::new("http://192.168.1.5:32400", "secret-tok");
        let item = serde_json::json!({
            "ratingKey": "4201",
            "title": "Paranoid Android",
            "grandparentTitle": "Radiohead",
            "grandparentRatingKey": "900",
            "parentTitle": "OK Computer",
            "parentRatingKey": "901",
            "thumb": "/library/metadata/901/thumb/1",
            "duration": 383000,
            "index": 2,
            "parentIndex": 1,
            "Media": [{ "bitrate": 1024, "Part": [{ "key": "/library/parts/77/file.flac" }] }]
        });
        let track = client.parse_track(&item).expect("track");
        assert_eq!(track.title, "Paranoid Android");
        assert_eq!(track.artist, "Radiohead");
        assert_eq!(track.bitrate, 1024);
        assert_eq!(
            client.stream_url("/library/parts/77/file.flac"),
            "http://192.168.1.5:32400/library/parts/77/file.flac?X-Plex-Token=secret-tok"
        );
    }
}
