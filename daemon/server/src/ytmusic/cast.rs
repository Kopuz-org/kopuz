//! Clean-room Google Cast (`_googlecast._tcp.local.`) and YouTube Lounge
//! casting protocol primitives for TV and smart-speaker playback.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// mDNS service type advertised by Chromecast and Google Cast audio receivers.
pub const GOOGLE_CAST_MDNS_SERVICE: &str = "_googlecast._tcp.local.";

/// Default Media Receiver Cast application ID.
pub const DEFAULT_MEDIA_RECEIVER_APP_ID: &str = "CC1AD845";

/// YouTube Lounge bind endpoint for smart TVs and consoles.
pub const YOUTUBE_LOUNGE_BIND_URL: &str = "https://www.youtube.com/api/lounge/bc/bind";

/// Standard Cast V2 namespaces.
pub mod namespaces {
    pub const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
    pub const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
    pub const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
    pub const MEDIA: &str = "urn:x-cast:com.google.cast.media";
}

/// Discovered Cast receiver parsed from mDNS SRV + TXT records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastDevice {
    pub id: String,
    pub friendly_name: String,
    pub model_name: String,
    pub host: String,
    pub port: u16,
    pub supports_audio_only: bool,
}

impl CastDevice {
    /// Parse a `_googlecast._tcp.local.` mDNS TXT key=value map into a `CastDevice`.
    pub fn from_mdns_txt<'a>(
        host: impl Into<String>,
        port: u16,
        txt: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Option<Self> {
        let mut id = None;
        let mut fn_name = None;
        let mut model = String::new();
        let mut capabilities: u32 = 0;
        for (k, v) in txt {
            match k {
                "id" => id = Some(v.to_string()),
                "fn" => fn_name = Some(v.to_string()),
                "md" => model = v.to_string(),
                "ca" => capabilities = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        Some(Self {
            id: id?,
            friendly_name: fn_name?,
            model_name: model,
            host: host.into(),
            port,
            // Bit 2 (0x04) in Cast capabilities indicates audio output support; bit 0 (0x01) is video.
            supports_audio_only: (capabilities & 0x04) != 0 && (capabilities & 0x01) == 0,
        })
    }
}

/// Build a Cast V2 `LOAD` media JSON payload for streaming an audio URL to a receiver.
pub fn cast_load_payload(
    request_id: u64,
    stream_url: &str,
    content_type: &str,
    title: &str,
    artist: &str,
    artwork_url: Option<&str>,
    start_secs: f64,
) -> Value {
    let mut metadata = json!({
        "metadataType": 3, // MusicTrackMediaMetadata
        "title": title,
        "artist": artist,
    });
    if let Some(art) = artwork_url.filter(|s| !s.is_empty()) {
        metadata["images"] = json!([{ "url": art }]);
    }
    json!({
        "type": "LOAD",
        "requestId": request_id,
        "autoplay": true,
        "currentTime": start_secs.max(0.0),
        "media": {
            "contentId": stream_url,
            "streamType": "BUFFERED",
            "contentType": content_type,
            "metadata": metadata,
        }
    })
}

/// Build a Cast V2 transport control `(namespace, payload)` pair
/// (`PLAY`, `PAUSE`, `SEEK` on `MEDIA`; `SET_VOLUME` on `RECEIVER`).
pub fn cast_transport_payload(
    request_id: u64,
    media_session_id: i64,
    command: CastCommand,
) -> (&'static str, Value) {
    match command {
        CastCommand::Play => (
            namespaces::MEDIA,
            json!({
                "type": "PLAY",
                "requestId": request_id,
                "mediaSessionId": media_session_id,
            }),
        ),
        CastCommand::Pause => (
            namespaces::MEDIA,
            json!({
                "type": "PAUSE",
                "requestId": request_id,
                "mediaSessionId": media_session_id,
            }),
        ),
        CastCommand::Seek(seconds) => (
            namespaces::MEDIA,
            json!({
                "type": "SEEK",
                "requestId": request_id,
                "mediaSessionId": media_session_id,
                "currentTime": seconds.max(0.0),
            }),
        ),
        CastCommand::Volume(level) => (
            namespaces::RECEIVER,
            json!({
                "type": "SET_VOLUME",
                "requestId": request_id,
                "volume": { "level": level.clamp(0.0, 1.0) },
            }),
        ),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CastCommand {
    Play,
    Pause,
    Seek(f64),
    Volume(f32),
}

/// YouTube Lounge paired TV/speaker session state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoungeSession {
    pub screen_id: String,
    pub lounge_token: String,
    pub screen_name: String,
    pub sid: Option<String>,
    pub gsession_id: Option<String>,
}

impl LoungeSession {
    /// Query parameters for binding or posting to the YouTube Lounge endpoint.
    pub fn bind_params(&self) -> Vec<(String, String)> {
        let mut params = vec![
            ("device".into(), "REMOTE_CONTROL".into()),
            ("id".into(), self.screen_id.clone()),
            ("name".into(), self.screen_name.clone()),
            ("loungeIdToken".into(), self.lounge_token.clone()),
            ("VER".into(), "8".into()),
            ("v".into(), "2".into()),
        ];
        if let Some(sid) = self.sid.as_deref().filter(|s| !s.is_empty()) {
            params.push(("SID".into(), sid.to_string()));
        }
        if let Some(gs) = self.gsession_id.as_deref().filter(|s| !s.is_empty()) {
            params.push(("gsessionid".into(), gs.to_string()));
        }
        params
    }

    /// Form parameters for sending a Lounge remote playback command (`setPlaylist`, `play`, `pause`, `seekTo`).
    pub fn command_params(&self, req_id: u64, command: LoungeCommand<'_>) -> Vec<(String, String)> {
        let mut params = vec![
            ("count".into(), "1".into()),
            ("ofs".into(), req_id.to_string()),
        ];
        match command {
            LoungeCommand::SetPlaylist {
                video_id,
                video_ids,
                current_time_secs,
            } => {
                params.push(("req0__sc".into(), "setPlaylist".into()));
                params.push(("req0_videoId".into(), video_id.to_string()));
                params.push(("req0_videoIds".into(), video_ids.join(",")));
                params.push((
                    "req0_currentTime".into(),
                    format!("{:.1}", current_time_secs.max(0.0)),
                ));
            }
            LoungeCommand::Play => {
                params.push(("req0__sc".into(), "play".into()));
            }
            LoungeCommand::Pause => {
                params.push(("req0__sc".into(), "pause".into()));
            }
            LoungeCommand::SeekTo(secs) => {
                params.push(("req0__sc".into(), "seekTo".into()));
                params.push(("req0_newTime".into(), format!("{:.1}", secs.max(0.0))));
            }
        }
        params
    }
}

#[derive(Debug, Clone, Copy)]
pub enum LoungeCommand<'a> {
    SetPlaylist {
        video_id: &'a str,
        video_ids: &'a [&'a str],
        current_time_secs: f64,
    },
    Play,
    Pause,
    SeekTo(f64),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_google_cast_mdns_txt_records() {
        let dev = CastDevice::from_mdns_txt(
            "192.168.1.42",
            8009,
            [
                ("id", "abc123"),
                ("fn", "Living Room Speaker"),
                ("md", "Nest Audio"),
                ("ca", "4"),
            ],
        )
        .expect("cast device");
        assert_eq!(dev.friendly_name, "Living Room Speaker");
        assert!(dev.supports_audio_only);
        assert_eq!(dev.port, 8009);
    }

    #[test]
    fn builds_cast_load_and_lounge_set_playlist_payloads() {
        let load = cast_load_payload(
            7,
            "https://example.com/audio.flac",
            "audio/flac",
            "Time",
            "Pink Floyd",
            Some("https://example.com/cover.jpg"),
            12.5,
        );
        assert_eq!(load["type"], "LOAD");
        assert_eq!(load["media"]["metadata"]["title"], "Time");

        let session = LoungeSession {
            screen_id: "scr-1".into(),
            lounge_token: "tok-1".into(),
            screen_name: "Living Room TV".into(),
            sid: Some("sid-1".into()),
            gsession_id: Some("gs-1".into()),
        };
        let params = session.command_params(
            3,
            LoungeCommand::SetPlaylist {
                video_id: "dQw4w9WgXcQ",
                video_ids: &["dQw4w9WgXcQ", "kJQP7kiw5Fk"],
                current_time_secs: 45.0,
            },
        );
        assert!(
            params
                .iter()
                .any(|(k, v)| k == "req0__sc" && v == "setPlaylist")
        );
        assert!(
            params
                .iter()
                .any(|(k, v)| k == "req0_videoId" && v == "dQw4w9WgXcQ")
        );
    }
}
