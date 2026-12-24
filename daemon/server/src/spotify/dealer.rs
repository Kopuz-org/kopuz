//! Spotify Connect device naming, Dealer WebSocket frame parsing, Spotify Jam
//! room helpers, and synced color-lyrics parsing.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Spotify Dealer WebSocket gateway.
pub const DEALER_WS_BASE: &str = "wss://dealer.spotify.com/";

/// Spotify synced color-lyrics endpoint (`spclient`).
pub const COLOR_LYRICS_BASE: &str = "https://spclient.wg.spotify.com/color-lyrics/v2/track";

/// Spotify Jam (`social-connect`) base endpoint.
pub const SOCIAL_CONNECT_BASE: &str = "https://gue1-spclient.spotify.com/social-connect/v2";

/// Configurable Spotify Connect device naming template.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectDeviceNaming {
    #[default]
    Kopuz,
    KopuzHostname,
    Hostname,
    Custom(String),
}

impl ConnectDeviceNaming {
    pub fn resolve(&self, hostname: &str) -> String {
        let host = hostname.trim();
        match self {
            Self::Kopuz => "Kopuz".to_string(),
            Self::KopuzHostname => {
                if host.is_empty() {
                    "Kopuz".to_string()
                } else {
                    format!("Kopuz ({host})")
                }
            }
            Self::Hostname => {
                if host.is_empty() {
                    "Kopuz".to_string()
                } else {
                    host.to_string()
                }
            }
            Self::Custom(name) => {
                let trimmed = name.trim();
                if trimmed.is_empty() {
                    "Kopuz".to_string()
                } else {
                    trimmed.to_string()
                }
            }
        }
    }
}

/// Parsed Dealer WebSocket notification frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DealerEvent {
    ConnectionId(String),
    ConnectStateChanged,
    JamUpdated { session_id: Option<String> },
    Pong,
    Other(String),
}

/// Parse a raw JSON text frame received over the Spotify Dealer WebSocket.
pub fn parse_dealer_frame(raw: &str) -> Option<DealerEvent> {
    let val: Value = serde_json::from_str(raw).ok()?;
    let msg_type = val.get("type").and_then(Value::as_str).unwrap_or_default();
    if msg_type == "pong" {
        return Some(DealerEvent::Pong);
    }
    // A command to this device is a request, and names itself in `message_ident`.
    if msg_type == "request" {
        let ident = val.get("message_ident").and_then(Value::as_str);
        return Some(DealerEvent::Other(ident.unwrap_or_default().to_string()));
    }
    let uri = val.get("uri").and_then(Value::as_str).unwrap_or_default();
    if uri.starts_with("hm://pusher/v1/connections/")
        && let Some(cid) = val
            .get("headers")
            .and_then(Value::as_object)
            .and_then(|headers| {
                headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("spotify-connection-id"))
                    .and_then(|(_, v)| v.as_str())
            })
    {
        return Some(DealerEvent::ConnectionId(cid.to_string()));
    }
    if uri.starts_with("hm://connect-state/") {
        return Some(DealerEvent::ConnectStateChanged);
    }
    // Spotify sends this one without the `hm://` the others have.
    if uri
        .strip_prefix("hm://")
        .unwrap_or(uri)
        .starts_with("social-connect/")
    {
        let session_id_in = |update: &Value| {
            let session = update.get("session").unwrap_or(update);
            session
                .get("session_id")
                .or_else(|| session.get("sessionId"))
                .and_then(Value::as_str)
                .map(String::from)
        };
        let session_id = val
            .pointer("/payloads/0")
            .and_then(|payload| match payload {
                Value::String(raw_payload) => {
                    session_id_in(&serde_json::from_str::<Value>(raw_payload).ok()?)
                }
                payload => session_id_in(payload),
            });
        return Some(DealerEvent::JamUpdated { session_id });
    }
    Some(DealerEvent::Other(uri.to_string()))
}

/// A Spotify Jam participant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotifyJamMember {
    pub id: String,
    pub display_name: String,
    pub is_host: bool,
}

/// A Spotify Jam session snapshot (peeked or joined).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotifyJamSession {
    pub session_id: String,
    pub join_url: String,
    pub host_name: String,
    pub members: Vec<SpotifyJamMember>,
}

/// Parse a Spotify `color-lyrics/v2/track/{id}` JSON response into `(Option<start_ms>, text)` lines.
/// Unsynced responses (`syncType == "UNSYNCED"`) emit `None` timestamps rather than fake zeros.
pub fn parse_color_lyrics(json: &Value) -> Vec<(Option<u64>, String)> {
    let Some(lyrics) = json.get("lyrics") else {
        return Vec::new();
    };
    let synced = lyrics
        .get("syncType")
        .and_then(Value::as_str)
        .is_some_and(|s| {
            s.eq_ignore_ascii_case("LINE_SYNCED") || s.eq_ignore_ascii_case("SYLLABLE_SYNCED")
        });
    let Some(lines) = lyrics.get("lines").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let start_ms = if synced {
            line.get("startTimeMs").and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .or_else(|| v.as_u64())
            })
        } else {
            None
        };
        let words = line
            .get("words")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        if !words.is_empty() {
            out.push((start_ms, words));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_device_naming_formats_all_templates() {
        assert_eq!(ConnectDeviceNaming::Kopuz.resolve("studio"), "Kopuz");
        assert_eq!(
            ConnectDeviceNaming::KopuzHostname.resolve("studio"),
            "Kopuz (studio)"
        );
        assert_eq!(ConnectDeviceNaming::Hostname.resolve("studio"), "studio");
        assert_eq!(
            ConnectDeviceNaming::Custom("HiFi Desk".into()).resolve("studio"),
            "HiFi Desk"
        );
    }

    #[test]
    fn dealer_frame_parser_extracts_connection_id_and_jam_events() {
        let conn = r#"{"type":"message","uri":"hm://pusher/v1/connections/abc","headers":{"Spotify-Connection-Id":"conn-42"}}"#;
        assert_eq!(
            parse_dealer_frame(conn),
            Some(DealerEvent::ConnectionId("conn-42".into()))
        );
        let jam = r#"{"type":"message","uri":"hm://social-connect/v2/session_update","payloads":[{"session_id":"jam-9"}]}"#;
        assert_eq!(
            parse_dealer_frame(jam),
            Some(DealerEvent::JamUpdated {
                session_id: Some("jam-9".into())
            })
        );
        let nested = r#"{"type":"message","uri":"social-connect/v2/session_update","payloads":[{"session":{"session_id":"jam-9"},"reason":"USER_JOINED"}]}"#;
        assert_eq!(parse_dealer_frame(nested), parse_dealer_frame(jam));
    }

    #[test]
    fn a_dealer_request_is_named_by_its_ident() {
        let request = r#"{"type":"request","message_ident":"hm://connect-state/v1/player/command","key":"1/2","payload":{"compressed":""}}"#;
        assert_eq!(
            parse_dealer_frame(request),
            Some(DealerEvent::Other(
                "hm://connect-state/v1/player/command".into()
            ))
        );
    }

    #[test]
    fn parses_spotify_color_lyrics_lines() {
        let raw = serde_json::json!({
            "lyrics": {
                "syncType": "LINE_SYNCED",
                "lines": [
                    { "startTimeMs": "12340", "words": "First line" },
                    { "startTimeMs": "18900", "words": "Second line" }
                ]
            }
        });
        assert_eq!(
            parse_color_lyrics(&raw),
            vec![
                (Some(12_340), "First line".into()),
                (Some(18_900), "Second line".into())
            ]
        );
    }
}
