use std::fmt;
use std::sync::OnceLock;
use std::time::Duration;

use reqwest::Client;
use serde_json::Value;

use crate::audioscrobbler::{
    AuthTokenResponse, NowPlaying, Scrobble, SessionResponse, TrackMetadata, make_api_sig,
};

const API_URL: &str = "https://libre.fm/2.0/";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// Libre.fm accepts a fixed client identifier without per-app registration.
pub const API_KEY: &str = "kopuz";
pub const API_SECRET: &str = "kopuz";

static HTTP_CLIENT: OnceLock<Client> = OnceLock::new();

fn client() -> Client {
    if utils::http::offline() {
        return utils::http::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .pool_max_idle_per_host(0)
            .build()
            .unwrap_or_else(|_| utils::http::client());
    }
    HTTP_CLIENT
        .get_or_init(|| {
            utils::http::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .timeout(REQUEST_TIMEOUT)
                .build()
                .unwrap_or_else(|_| utils::http::client())
        })
        .clone()
}

#[derive(Debug)]
pub enum LibreFmError {
    Http(reqwest::Error),
    /// Audioscrobbler 2.0 API error payload: `{"error": code, "message": "..."}`.
    Api {
        code: u32,
        message: String,
    },
    /// Scrobble was ignored by the server (`scrobbles.@attr.ignored > 0`).
    Ignored {
        count: u32,
        message: Option<String>,
    },
    /// Response body was not valid Audioscrobbler JSON.
    InvalidResponse(String),
}

impl LibreFmError {
    /// Whether this failure is transient and should be queued for retry.
    /// Audioscrobbler codes 11 (Service Offline), 16 (Temporary error), and 29
    /// (Rate limit exceeded) are transient; code 9 (Invalid session key) and
    /// other client/auth errors are permanent.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Http(error) => crate::queue::is_transient(error),
            Self::Api { code, .. } => matches!(code, 11 | 16 | 29),
            Self::Ignored { .. } | Self::InvalidResponse(_) => false,
        }
    }

    /// Audioscrobbler code 14: the auth token has not yet been approved by the user.
    pub fn is_token_not_authorized(&self) -> bool {
        matches!(self, Self::Api { code: 14, .. })
    }
}

impl fmt::Display for LibreFmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(error) => write!(f, "{error}"),
            Self::Api { code, message } => {
                if message.is_empty() {
                    write!(f, "Libre.fm API error {code}")
                } else {
                    write!(f, "Libre.fm API error {code}: {message}")
                }
            }
            Self::Ignored { count, message } => match message {
                Some(msg) if !msg.is_empty() => {
                    write!(f, "Libre.fm ignored {count} scrobble(s): {msg}")
                }
                _ => write!(f, "Libre.fm ignored {count} scrobble(s)"),
            },
            Self::InvalidResponse(detail) => write!(f, "invalid Libre.fm response: {detail}"),
        }
    }
}

impl std::error::Error for LibreFmError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Http(error) => Some(error),
            _ => None,
        }
    }
}

fn parse_u32_field(value: &Value) -> Option<u32> {
    value
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
}

fn extract_api_error(json: &Value) -> Option<LibreFmError> {
    let code = json.get("error").and_then(parse_u32_field)?;
    let message = json
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    Some(LibreFmError::Api { code, message })
}

fn extract_ignored_message(scrobbles: &Value) -> Option<String> {
    let entry = match scrobbles.get("scrobble")? {
        Value::Array(items) => items.first()?,
        obj => obj,
    };
    entry
        .get("ignoredMessage")
        .and_then(|m| m.get("#text").or(Some(m)))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn parse_scrobble_response(body: &str) -> Result<String, LibreFmError> {
    let json: Value = serde_json::from_str(body)
        .map_err(|error| LibreFmError::InvalidResponse(error.to_string()))?;
    if let Some(err) = extract_api_error(&json) {
        return Err(err);
    }
    if let Some(scrobbles) = json.get("scrobbles")
        && let Some(ignored) = scrobbles
            .get("@attr")
            .and_then(|attr| attr.get("ignored"))
            .and_then(parse_u32_field)
        && ignored > 0
    {
        return Err(LibreFmError::Ignored {
            count: ignored,
            message: extract_ignored_message(scrobbles),
        });
    }
    Ok(body.to_string())
}

fn parse_now_playing_response(body: &str) -> Result<String, LibreFmError> {
    let json: Value = serde_json::from_str(body)
        .map_err(|error| LibreFmError::InvalidResponse(error.to_string()))?;
    if let Some(err) = extract_api_error(&json) {
        return Err(err);
    }
    Ok(body.to_string())
}

async fn read_checked_body(resp: reqwest::Response) -> Result<String, LibreFmError> {
    let status_err = resp
        .error_for_status_ref()
        .err()
        .map(reqwest::Error::without_url);
    let body = match resp.text().await {
        Ok(body) => body,
        Err(error) => {
            if let Some(http_err) = status_err {
                return Err(LibreFmError::Http(http_err));
            }
            return Err(LibreFmError::Http(error.without_url()));
        }
    };
    // Audioscrobbler can return JSON `{"error": ...}` with either HTTP 200 or 4xx.
    if let Ok(json) = serde_json::from_str::<Value>(&body)
        && let Some(api_err) = extract_api_error(&json)
    {
        return Err(api_err);
    }
    if let Some(http_err) = status_err {
        return Err(LibreFmError::Http(http_err));
    }
    Ok(body)
}

pub fn auth_url(api_key: &str, token: &str) -> String {
    format!("https://libre.fm/api/auth/?api_key={api_key}&token={token}")
}

pub async fn get_auth_token(api_key: &str) -> Result<String, LibreFmError> {
    let resp = client()
        .get(API_URL)
        .query(&[
            ("method", "auth.getToken"),
            ("api_key", api_key),
            ("format", "json"),
        ])
        .send()
        .await
        .map_err(|error| LibreFmError::Http(error.without_url()))?;

    let text = read_checked_body(resp).await?;
    let body: AuthTokenResponse = serde_json::from_str(&text)
        .map_err(|error| LibreFmError::InvalidResponse(error.to_string()))?;

    Ok(body.token)
}

pub async fn get_session_key(
    api_key: &str,
    api_secret: &str,
    token: &str,
) -> Result<String, LibreFmError> {
    let params = [
        ("api_key", api_key),
        ("method", "auth.getSession"),
        ("token", token),
    ];

    let api_sig = make_api_sig(&params, api_secret);

    let resp = client()
        .post(API_URL)
        .form(&[
            ("method", "auth.getSession"),
            ("api_key", api_key),
            ("token", token),
            ("api_sig", &api_sig),
            ("format", "json"),
        ])
        .send()
        .await
        .map_err(|error| LibreFmError::Http(error.without_url()))?;

    let text = read_checked_body(resp).await?;
    let body: SessionResponse = serde_json::from_str(&text)
        .map_err(|error| LibreFmError::InvalidResponse(error.to_string()))?;

    Ok(body.session.key)
}

pub async fn submit_scrobble(
    api_key: &str,
    api_secret: &str,
    session_key: &str,
    scrobble: &Scrobble<'_>,
) -> Result<String, LibreFmError> {
    let artist = scrobble.track_metadata.artist_name.trim();
    let track = scrobble.track_metadata.track_name.trim();
    let timestamp = scrobble.timestamp.to_string();
    let api_key = api_key.trim();
    let session_key = session_key.trim();

    let mut params: Vec<(&str, &str)> = vec![
        ("api_key", api_key),
        ("artist", artist),
        ("method", "track.scrobble"),
        ("sk", session_key),
        ("timestamp", &timestamp),
        ("track", track),
    ];

    if let Some(album) = scrobble.track_metadata.release_name {
        let album_trimmed = album.trim();
        if !album_trimmed.is_empty() {
            params.push(("album", album_trimmed));
        }
    }

    let api_sig = make_api_sig(&params, api_secret.trim());

    let mut form = params.clone();
    form.push(("api_sig", &api_sig));

    let url = format!("{API_URL}?format=json");

    let resp = client()
        .post(url)
        .form(&form)
        .send()
        .await
        .map_err(|error| LibreFmError::Http(error.without_url()))?;
    let body = read_checked_body(resp).await?;
    parse_scrobble_response(&body)
}

pub async fn submit_now_playing(
    api_key: &str,
    api_secret: &str,
    session_key: &str,
    now_playing: &NowPlaying<'_>,
) -> Result<String, LibreFmError> {
    let artist = now_playing.track_metadata.artist_name.trim();
    let track = now_playing.track_metadata.track_name.trim();
    let api_key = api_key.trim();
    let session_key = session_key.trim();

    let mut params: Vec<(&str, &str)> = vec![
        ("api_key", api_key),
        ("artist", artist),
        ("method", "track.updateNowPlaying"),
        ("sk", session_key),
        ("track", track),
    ];

    if let Some(album) = now_playing.track_metadata.release_name {
        let album_trimmed = album.trim();
        if !album_trimmed.is_empty() {
            params.push(("album", album_trimmed));
        }
    }

    let api_sig = make_api_sig(&params, api_secret.trim());

    let mut form = params.clone();
    form.push(("api_sig", &api_sig));

    let url = format!("{API_URL}?format=json");

    let resp = client()
        .post(url)
        .form(&form)
        .send()
        .await
        .map_err(|error| LibreFmError::Http(error.without_url()))?;
    let body = read_checked_body(resp).await?;
    parse_now_playing_response(&body)
}

/// A scrobble listened to at `timestamp`, so a queued offline one keeps its
/// original time.
pub fn make_scrobble_at<'a>(
    artist: &'a str,
    track: &'a str,
    release: Option<&'a str>,
    timestamp: i64,
) -> Scrobble<'a> {
    Scrobble {
        timestamp,
        track_metadata: TrackMetadata {
            artist_name: artist,
            track_name: track,
            release_name: release.filter(|s| !s.is_empty()),
        },
    }
}

pub fn make_playing_now<'a>(
    artist: &'a str,
    track: &'a str,
    release: Option<&'a str>,
) -> NowPlaying<'a> {
    NowPlaying {
        track_metadata: TrackMetadata {
            artist_name: artist,
            track_name: track,
            release_name: release.filter(|s| !s.is_empty()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scrobble_api_errors_and_transient_classification() {
        let permanent = parse_scrobble_response(
            r#"{"error": 9, "message": "Invalid session key - Please re-authenticate"}"#,
        )
        .unwrap_err();
        assert!(matches!(permanent, LibreFmError::Api { code: 9, .. }));
        assert!(!permanent.is_transient());
        assert!(!permanent.is_token_not_authorized());

        for code in [11u32, 16, 29] {
            let body = format!(r#"{{"error": {code}, "message": "Temporary failure"}}"#);
            let transient = parse_scrobble_response(&body).unwrap_err();
            assert!(matches!(transient, LibreFmError::Api { code: c, .. } if c == code));
            assert!(transient.is_transient(), "code {code} must be transient");
        }

        let not_auth = parse_now_playing_response(
            r#"{"error": "14", "message": "This token has not been authorized"}"#,
        )
        .unwrap_err();
        assert!(not_auth.is_token_not_authorized());
        assert!(!not_auth.is_transient());
    }

    #[test]
    fn rejects_ignored_scrobbles_with_numeric_or_string_counts() {
        let numeric = r##"{
            "scrobbles": {
                "@attr": { "accepted": 0, "ignored": 1 },
                "scrobble": {
                    "ignoredMessage": { "code": "1", "#text": "Artist was ignored" }
                }
            }
        }"##;
        let err = parse_scrobble_response(numeric).unwrap_err();
        assert!(matches!(
            err,
            LibreFmError::Ignored {
                count: 1,
                message: Some(ref msg)
            } if msg == "Artist was ignored"
        ));
        assert!(!err.is_transient());

        let string_count = r##"{
            "scrobbles": {
                "@attr": { "accepted": "0", "ignored": "2" },
                "scrobble": [
                    { "ignoredMessage": { "code": "2", "#text": "Track too short" } }
                ]
            }
        }"##;
        let err = parse_scrobble_response(string_count).unwrap_err();
        assert!(matches!(err, LibreFmError::Ignored { count: 2, .. }));
    }

    #[test]
    fn accepts_valid_scrobble_and_now_playing_responses() {
        let accepted = r#"{"scrobbles":{"@attr":{"accepted":1,"ignored":0}}}"#;
        assert!(parse_scrobble_response(accepted).is_ok());

        let now_playing = r##"{"nowplaying":{"track":{"#text":"Song"}}}"##;
        assert!(parse_now_playing_response(now_playing).is_ok());

        let invalid = parse_scrobble_response("<html>502 Bad Gateway</html>").unwrap_err();
        assert!(matches!(invalid, LibreFmError::InvalidResponse(_)));
    }
}
