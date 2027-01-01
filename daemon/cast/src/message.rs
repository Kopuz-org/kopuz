//! The JSON payloads of the four namespaces a media sender speaks.

use serde::Deserialize;
use serde_json::{Value, json};

pub(crate) const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
pub(crate) const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
pub(crate) const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
pub(crate) const MEDIA: &str = "urn:x-cast:com.google.cast.media";

/// This end of every virtual connection.
pub(crate) const SENDER: &str = "sender-0";
/// The receiver's own platform, which launches and stops apps.
pub(crate) const PLATFORM: &str = "receiver-0";
/// The Default Media Receiver, which plays a URL with no app of Kopuz's own registered.
pub(crate) const MEDIA_RECEIVER: &str = "CC1AD845";

/// What the receiver shows for the stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Metadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The cover, served by the stream's own server.
    pub image: Option<String>,
}

impl Metadata {
    /// A music track (`MUSIC_TRACK`), or the app's name while nothing is known.
    fn json(metadata: Option<&Self>) -> Value {
        let Some(metadata) = metadata.filter(|metadata| !metadata.title.is_empty()) else {
            return json!({ "metadataType": 3, "title": "Kopuz" });
        };
        let mut value = json!({ "metadataType": 3, "title": metadata.title });
        for (key, text) in [("artist", &metadata.artist), ("albumName", &metadata.album)] {
            if !text.is_empty() {
                value[key] = json!(text);
            }
        }
        if let Some(image) = &metadata.image {
            value["images"] = json!([{ "url": image }]);
        }
        value
    }
}

/// One message to send.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Out {
    pub destination: String,
    pub namespace: &'static str,
    pub payload: Value,
}

impl Out {
    fn new(destination: &str, namespace: &'static str, payload: Value) -> Self {
        Self {
            destination: destination.to_string(),
            namespace,
            payload,
        }
    }

    pub(crate) fn connect(destination: &str) -> Self {
        Self::new(
            destination,
            CONNECTION,
            json!({ "type": "CONNECT", "userAgent": "Kopuz" }),
        )
    }

    pub(crate) fn close(destination: &str) -> Self {
        Self::new(destination, CONNECTION, json!({ "type": "CLOSE" }))
    }

    pub(crate) fn ping() -> Self {
        Self::new(PLATFORM, HEARTBEAT, json!({ "type": "PING" }))
    }

    pub(crate) fn pong(destination: &str) -> Self {
        Self::new(destination, HEARTBEAT, json!({ "type": "PONG" }))
    }

    pub(crate) fn launch(request: i64) -> Self {
        Self::new(
            PLATFORM,
            RECEIVER,
            json!({ "type": "LAUNCH", "requestId": request, "appId": MEDIA_RECEIVER }),
        )
    }

    pub(crate) fn stop(request: i64, session: &str) -> Self {
        Self::new(
            PLATFORM,
            RECEIVER,
            json!({ "type": "STOP", "requestId": request, "sessionId": session }),
        )
    }

    /// A live stream, so the receiver neither seeks in it nor waits for its end.
    pub(crate) fn load(
        request: i64,
        app: &Application,
        url: &str,
        content_type: &str,
        metadata: Option<&Metadata>,
    ) -> Self {
        Self::new(
            &app.transport_id,
            MEDIA,
            json!({
                "type": "LOAD",
                "requestId": request,
                "sessionId": app.session_id,
                "media": {
                    "contentId": url,
                    "contentUrl": url,
                    "streamType": "LIVE",
                    "contentType": content_type,
                    "metadata": Metadata::json(metadata),
                },
                "autoplay": true,
                "currentTime": 0,
            }),
        )
    }

    pub(crate) fn media_status(request: i64, app: &Application, media_session: i64) -> Self {
        Self::new(
            &app.transport_id,
            MEDIA,
            json!({ "type": "GET_STATUS", "requestId": request, "mediaSessionId": media_session }),
        )
    }

    pub(crate) fn play(request: i64, app: &Application, media_session: i64) -> Self {
        Self::new(
            &app.transport_id,
            MEDIA,
            json!({ "type": "PLAY", "requestId": request, "mediaSessionId": media_session }),
        )
    }

    pub(crate) fn pause(request: i64, app: &Application, media_session: i64) -> Self {
        Self::new(
            &app.transport_id,
            MEDIA,
            json!({ "type": "PAUSE", "requestId": request, "mediaSessionId": media_session }),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Application {
    pub app_id: String,
    pub session_id: String,
    pub transport_id: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MediaStatus {
    pub media_session_id: i64,
    pub player_state: String,
    #[serde(default)]
    pub idle_reason: Option<String>,
    #[serde(default)]
    pub current_time: f64,
    /// Left out of the periodic statuses that only report the position.
    #[serde(default)]
    pub media: Option<MediaInfo>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MediaInfo {
    pub content_id: String,
}

/// What a received payload means to the sender.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Incoming {
    Ping,
    Close,
    /// The apps running now, from a `RECEIVER_STATUS`.
    Receiver(Vec<Application>),
    /// The statuses, and the request they answer: 0 for one the receiver sent unasked.
    Media(i64, Vec<MediaStatus>),
    /// The receiver refused request `.0` (0 when it names none): `LAUNCH_ERROR`, `LOAD_FAILED`,
    /// `INVALID_REQUEST` and the like.
    Refused(i64, String),
    Other,
}

pub(crate) fn parse(namespace: &str, payload: &str) -> Incoming {
    let Ok(value) = serde_json::from_str::<Value>(payload) else {
        return Incoming::Other;
    };
    let kind = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match (namespace, kind) {
        (HEARTBEAT, "PING") => Incoming::Ping,
        (CONNECTION, "CLOSE") => Incoming::Close,
        (RECEIVER, "RECEIVER_STATUS") => Incoming::Receiver(
            value
                .pointer("/status/applications")
                .cloned()
                .and_then(|apps| serde_json::from_value(apps).ok())
                .unwrap_or_default(),
        ),
        (MEDIA, "MEDIA_STATUS") => Incoming::Media(
            value
                .get("requestId")
                .and_then(Value::as_i64)
                .unwrap_or_default(),
            value
                .get("status")
                .cloned()
                .and_then(|status| serde_json::from_value(status).ok())
                .unwrap_or_default(),
        ),
        (
            RECEIVER | MEDIA,
            "LAUNCH_ERROR"
            | "LOAD_FAILED"
            | "LOAD_CANCELLED"
            | "INVALID_REQUEST"
            | "INVALID_PLAYER_STATE",
        ) => {
            let reason = value
                .get("reason")
                .and_then(Value::as_str)
                .map_or_else(|| kind.to_string(), |reason| format!("{kind}: {reason}"));
            let request = value
                .get("requestId")
                .and_then(Value::as_i64)
                .unwrap_or_default();
            Incoming::Refused(request, reason)
        }
        _ => Incoming::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receiver_status_lists_its_apps() {
        let payload = r#"{"requestId":2,"status":{"applications":[{"appId":"CC1AD845","displayName":"Default Media Receiver","isIdleScreen":false,"namespaces":[{"name":"urn:x-cast:com.google.cast.media"}],"sessionId":"7E2FF513","statusText":"Ready To Cast","transportId":"web-5"}],"volume":{"level":0.5,"muted":false}},"type":"RECEIVER_STATUS"}"#;
        assert_eq!(
            parse(RECEIVER, payload),
            Incoming::Receiver(vec![Application {
                app_id: "CC1AD845".into(),
                session_id: "7E2FF513".into(),
                transport_id: "web-5".into(),
            }])
        );
    }

    #[test]
    fn an_idle_receiver_lists_no_apps() {
        let payload = r#"{"requestId":0,"status":{"volume":{"level":1.0,"muted":false}},"type":"RECEIVER_STATUS"}"#;
        assert_eq!(parse(RECEIVER, payload), Incoming::Receiver(Vec::new()));
    }

    #[test]
    fn a_media_status_reads_its_state_and_position() {
        let payload = r#"{"type":"MEDIA_STATUS","status":[{"mediaSessionId":1,"playbackRate":1,"playerState":"IDLE","idleReason":"ERROR","currentTime":12.5,"supportedMediaCommands":15}],"requestId":0}"#;
        assert_eq!(
            parse(MEDIA, payload),
            Incoming::Media(
                0,
                vec![MediaStatus {
                    media_session_id: 1,
                    player_state: "IDLE".into(),
                    idle_reason: Some("ERROR".into()),
                    current_time: 12.5,
                    media: None,
                }]
            )
        );
    }

    #[test]
    fn a_load_reply_names_its_request_and_the_stream() {
        let payload = r#"{"type":"MEDIA_STATUS","requestId":3,"status":[{"mediaSessionId":2,"playerState":"BUFFERING","media":{"contentId":"http://h/s.wav","streamType":"LIVE"}}]}"#;
        let Incoming::Media(request, statuses) = parse(MEDIA, payload) else {
            panic!("not a media status");
        };
        assert_eq!(request, 3);
        assert_eq!(
            statuses[0].media,
            Some(MediaInfo {
                content_id: "http://h/s.wav".into()
            })
        );
    }

    #[test]
    fn refusals_carry_their_reason() {
        let payload = r#"{"type":"LAUNCH_ERROR","requestId":1,"reason":"NOT_FOUND"}"#;
        assert_eq!(
            parse(RECEIVER, payload),
            Incoming::Refused(1, "LAUNCH_ERROR: NOT_FOUND".into())
        );
        assert_eq!(
            parse(MEDIA, r#"{"type":"LOAD_FAILED","requestId":3}"#),
            Incoming::Refused(3, "LOAD_FAILED".into())
        );
    }

    #[test]
    fn heartbeats_and_closes_are_told_apart_by_namespace() {
        assert_eq!(parse(HEARTBEAT, r#"{"type":"PING"}"#), Incoming::Ping);
        assert_eq!(parse(CONNECTION, r#"{"type":"CLOSE"}"#), Incoming::Close);
        assert_eq!(parse(MEDIA, r#"{"type":"PING"}"#), Incoming::Other);
        assert_eq!(parse(MEDIA, "not json"), Incoming::Other);
    }

    #[test]
    fn a_load_names_a_live_stream_on_the_app_transport() {
        let app = Application {
            app_id: MEDIA_RECEIVER.into(),
            session_id: "s".into(),
            transport_id: "web-5".into(),
        };
        let out = Out::load(4, &app, "http://10.0.0.2:4000/a.wav", "audio/wav", None);
        assert_eq!(out.destination, "web-5");
        assert_eq!(out.namespace, MEDIA);
        assert_eq!(out.payload["media"]["streamType"], "LIVE");
        assert_eq!(out.payload["sessionId"], "s");
        assert_eq!(
            out.payload["media"]["metadata"],
            json!({ "metadataType": 3, "title": "Kopuz" })
        );
    }

    #[test]
    fn a_load_names_the_track_as_music_with_its_cover() {
        let app = Application {
            app_id: MEDIA_RECEIVER.into(),
            session_id: "s".into(),
            transport_id: "web-5".into(),
        };
        let metadata = Metadata {
            title: "Song".into(),
            artist: "Artist".into(),
            album: String::new(),
            image: Some("http://10.0.0.2:4000/c.img".into()),
        };
        let out = Out::load(4, &app, "http://h/a.wav", "audio/wav", Some(&metadata));
        assert_eq!(
            out.payload["media"]["metadata"],
            json!({
                "metadataType": 3,
                "title": "Song",
                "artist": "Artist",
                "images": [{ "url": "http://10.0.0.2:4000/c.img" }],
            })
        );
    }
}
