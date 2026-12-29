//! Jellyfin remote control: session discovery, remote command dispatch, and the
//! `/socket` WebSocket receiver that lets other Jellyfin clients control Kopuz.

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;

use crate::source::SourceError;

use super::{Item, JellyfinClient, enc};

/// Default interval between WebSocket KeepAlive heartbeats before the server
/// sends `ForceKeepAlive` with its own timeout.
const DEFAULT_KEEPALIVE_SECS: u64 = 30;
const WS_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct ClientCapabilitiesRequest {
    playable_media_types: Vec<&'static str>,
    supported_commands: Vec<&'static str>,
    supports_media_control: bool,
    supports_persistent_identifier: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct GeneralCommandRequest<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    arguments: HashMap<String, String>,
}

/// Another active session reported by `GET /Sessions`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteSession {
    pub id: String,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub client: String,
    #[serde(default)]
    pub supports_remote_control: bool,
    #[serde(default)]
    pub playable_media_types: Vec<String>,
    pub now_playing_item: Option<Item>,
    pub play_state: Option<SessionPlayState>,
}

impl RemoteSession {
    pub fn display_name(&self) -> String {
        match (
            !self.device_name.trim().is_empty(),
            !self.client.trim().is_empty(),
        ) {
            (true, true) if !self.device_name.eq_ignore_ascii_case(&self.client) => {
                format!("{} ({})", self.device_name.trim(), self.client.trim())
            }
            (true, _) => self.device_name.trim().to_string(),
            (false, true) => self.client.trim().to_string(),
            (false, false) => self.id.clone(),
        }
    }

    pub fn can_play_audio(&self) -> bool {
        self.playable_media_types.is_empty()
            || self
                .playable_media_types
                .iter()
                .any(|media| media.eq_ignore_ascii_case("Audio"))
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SessionPlayState {
    pub position_ticks: Option<u64>,
    #[serde(default)]
    pub is_paused: bool,
    pub volume_level: Option<u32>,
    #[serde(default)]
    pub is_muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JellyfinPlayCommand {
    PlayNow,
    PlayNext,
    PlayLast,
    PlayInstantMix,
    PlayShuffle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JellyfinPlaystateCommand {
    Stop,
    Pause,
    Unpause,
    NextTrack,
    PreviousTrack,
    Seek,
    PlayPause,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JellyfinGeneralCommand {
    SetVolume(u8),
    Mute,
    Unmute,
    ToggleMute,
    VolumeUp,
    VolumeDown,
    SetRepeatMode(String),
    SetShuffleQueue(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JellyfinRemoteCommand {
    Play {
        item_ids: Vec<String>,
        play_command: JellyfinPlayCommand,
        start_index: Option<usize>,
        start_position_ticks: Option<u64>,
    },
    Playstate {
        command: JellyfinPlaystateCommand,
        seek_position_ticks: Option<u64>,
    },
    General(JellyfinGeneralCommand),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum WsMessage {
    KeepAlive,
    ForceKeepAlive(u64),
    Command(JellyfinRemoteCommand),
    Ignored,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawWsEnvelope {
    message_type: String,
    #[serde(default)]
    data: serde_json::Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawPlayRequest {
    #[serde(default)]
    item_ids: Vec<String>,
    start_position_ticks: Option<u64>,
    #[serde(default)]
    play_command: String,
    start_index: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawPlaystateRequest {
    #[serde(default)]
    command: String,
    seek_position_ticks: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawGeneralCommand {
    #[serde(default)]
    name: String,
    #[serde(default)]
    arguments: HashMap<String, serde_json::Value>,
}

fn arg_str(args: &HashMap<String, serde_json::Value>, key: &str) -> Option<String> {
    let value = args
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v)?;
    match value {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn parse_ws_message(raw: &str) -> WsMessage {
    let Ok(envelope) = serde_json::from_str::<RawWsEnvelope>(raw) else {
        return WsMessage::Ignored;
    };
    match envelope.message_type.as_str() {
        "KeepAlive" => WsMessage::KeepAlive,
        "ForceKeepAlive" => {
            let secs = envelope.data.as_u64().unwrap_or(DEFAULT_KEEPALIVE_SECS * 2);
            WsMessage::ForceKeepAlive(secs)
        }
        "Play" => {
            let Ok(req) = serde_json::from_value::<RawPlayRequest>(envelope.data) else {
                return WsMessage::Ignored;
            };
            if req.item_ids.is_empty() {
                return WsMessage::Ignored;
            }
            let play_command = match req.play_command.as_str() {
                "PlayNext" => JellyfinPlayCommand::PlayNext,
                "PlayLast" => JellyfinPlayCommand::PlayLast,
                "PlayInstantMix" => JellyfinPlayCommand::PlayInstantMix,
                "PlayShuffle" => JellyfinPlayCommand::PlayShuffle,
                _ => JellyfinPlayCommand::PlayNow,
            };
            WsMessage::Command(JellyfinRemoteCommand::Play {
                item_ids: req.item_ids,
                play_command,
                start_index: req.start_index,
                start_position_ticks: req.start_position_ticks,
            })
        }
        "Playstate" => {
            let Ok(req) = serde_json::from_value::<RawPlaystateRequest>(envelope.data) else {
                return WsMessage::Ignored;
            };
            let command = match req.command.as_str() {
                "Stop" => JellyfinPlaystateCommand::Stop,
                "Pause" => JellyfinPlaystateCommand::Pause,
                "Unpause" => JellyfinPlaystateCommand::Unpause,
                "NextTrack" => JellyfinPlaystateCommand::NextTrack,
                "PreviousTrack" => JellyfinPlaystateCommand::PreviousTrack,
                "Seek" => JellyfinPlaystateCommand::Seek,
                "PlayPause" => JellyfinPlaystateCommand::PlayPause,
                _ => return WsMessage::Ignored,
            };
            WsMessage::Command(JellyfinRemoteCommand::Playstate {
                command,
                seek_position_ticks: req.seek_position_ticks,
            })
        }
        "GeneralCommand" => {
            let Ok(req) = serde_json::from_value::<RawGeneralCommand>(envelope.data) else {
                return WsMessage::Ignored;
            };
            let cmd = match req.name.as_str() {
                "SetVolume" => {
                    let Some(vol) = arg_str(&req.arguments, "Volume")
                        .and_then(|s| s.parse::<f32>().ok())
                        .map(|v| v.round().clamp(0.0, 100.0) as u8)
                    else {
                        return WsMessage::Ignored;
                    };
                    JellyfinGeneralCommand::SetVolume(vol)
                }
                "Mute" => JellyfinGeneralCommand::Mute,
                "Unmute" => JellyfinGeneralCommand::Unmute,
                "ToggleMute" => JellyfinGeneralCommand::ToggleMute,
                "VolumeUp" => JellyfinGeneralCommand::VolumeUp,
                "VolumeDown" => JellyfinGeneralCommand::VolumeDown,
                "SetRepeatMode" => {
                    let Some(mode) = arg_str(&req.arguments, "RepeatMode") else {
                        return WsMessage::Ignored;
                    };
                    JellyfinGeneralCommand::SetRepeatMode(mode)
                }
                "SetShuffleQueue" => {
                    let Some(mode) = arg_str(&req.arguments, "ShuffleMode") else {
                        return WsMessage::Ignored;
                    };
                    JellyfinGeneralCommand::SetShuffleQueue(mode)
                }
                _ => return WsMessage::Ignored,
            };
            WsMessage::Command(JellyfinRemoteCommand::General(cmd))
        }
        _ => WsMessage::Ignored,
    }
}

impl JellyfinClient {
    /// Announce Kopuz's remote-control capabilities so other Jellyfin clients
    /// (web, phone apps, other Kopuz instances) can cast to and control it.
    pub async fn report_capabilities(&self) -> Result<(), SourceError> {
        let body = ClientCapabilitiesRequest {
            playable_media_types: vec!["Audio"],
            // Only valid Jellyfin `GeneralCommandType` enum values: Jellyfin
            // 10.10+ rejects unknown entries with HTTP 400. `Play` and
            // `Playstate` commands are enabled by `supports_media_control`.
            supported_commands: vec![
                "SetVolume",
                "Mute",
                "Unmute",
                "ToggleMute",
                "VolumeUp",
                "VolumeDown",
                "SetRepeatMode",
                "SetShuffleQueue",
                "PlayNext",
                "PlayMediaSource",
            ],
            supports_media_control: true,
            supports_persistent_identifier: true,
        };
        Self::send(
            self.authorized(reqwest::Method::POST, "/Sessions/Capabilities/Full")?
                .json(&body),
            "Failed to register Jellyfin session capabilities",
        )
        .await?;
        Ok(())
    }

    /// Active Jellyfin sessions this account can remotely control, excluding
    /// this Kopuz instance itself.
    pub async fn controllable_sessions(&self) -> Result<Vec<RemoteSession>, SourceError> {
        let query = match self.user_id.as_deref() {
            Some(uid) => vec![("ControllableByUserId", uid)],
            None => Vec::new(),
        };
        let sessions: Vec<RemoteSession> = self.get("/Sessions", &query).await?;
        Ok(sessions
            .into_iter()
            .filter(|session| {
                session.supports_remote_control
                    && session.device_id != self.device_id
                    && session.can_play_audio()
            })
            .collect())
    }

    pub async fn session_by_id(
        &self,
        session_id: &str,
    ) -> Result<Option<RemoteSession>, SourceError> {
        let query = match self.user_id.as_deref() {
            Some(uid) => vec![("ControllableByUserId", uid)],
            None => Vec::new(),
        };
        let sessions: Vec<RemoteSession> = self.get("/Sessions", &query).await?;
        Ok(sessions.into_iter().find(|s| s.id == session_id))
    }

    pub async fn send_play(
        &self,
        session_id: &str,
        item_ids: &[String],
        play_command: &str,
    ) -> Result<(), SourceError> {
        let path = format!("/Sessions/{}/Playing", enc(session_id));
        let joined = item_ids.join(",");
        Self::send(
            self.authorized(reqwest::Method::POST, &path)?
                .query(&[("PlayCommand", play_command), ("ItemIds", joined.as_str())]),
            "Failed to send Jellyfin play command",
        )
        .await?;
        Ok(())
    }

    pub async fn send_playstate(
        &self,
        session_id: &str,
        command: &str,
        seek_position_ticks: Option<u64>,
    ) -> Result<(), SourceError> {
        let path = format!("/Sessions/{}/Playing/{}", enc(session_id), enc(command));
        let mut req = self.authorized(reqwest::Method::POST, &path)?;
        if let Some(ticks) = seek_position_ticks {
            let value = ticks.to_string();
            req = req.query(&[("SeekPositionTicks", value.as_str())]);
        }
        Self::send(req, "Failed to send Jellyfin playstate command").await?;
        Ok(())
    }

    pub async fn send_general_command(
        &self,
        session_id: &str,
        name: &str,
        arguments: HashMap<String, String>,
    ) -> Result<(), SourceError> {
        let path = format!("/Sessions/{}/Command", enc(session_id));
        let body = GeneralCommandRequest { name, arguments };
        Self::send(
            self.authorized(reqwest::Method::POST, &path)?.json(&body),
            "Failed to send Jellyfin general command",
        )
        .await?;
        Ok(())
    }

    /// Build the Jellyfin WebSocket URL for `/socket` with `api_key` and `deviceId`.
    pub fn ws_url(&self) -> Result<String, SourceError> {
        let token = self.access_token.as_deref().ok_or(SourceError::Auth)?;
        let mut url = reqwest::Url::parse(&self.base_url).map_err(|_| {
            SourceError::InvalidInput(format!(
                "invalid Jellyfin WebSocket URL for {}",
                self.base_url
            ))
        })?;
        let ws_scheme = match url.scheme() {
            "https" => "wss",
            "http" => "ws",
            _ => {
                return Err(SourceError::InvalidInput(format!(
                    "unsupported Jellyfin URL scheme: {}",
                    self.base_url
                )));
            }
        };
        url.set_scheme(ws_scheme).map_err(|()| {
            SourceError::InvalidInput(format!(
                "invalid Jellyfin WebSocket URL for {}",
                self.base_url
            ))
        })?;
        let socket_path = format!("{}/socket", url.path().trim_end_matches('/'));
        url.set_path(&socket_path);
        url.set_query(None);
        url.query_pairs_mut()
            .append_pair("api_key", token)
            .append_pair("deviceId", &self.device_id);
        Ok(url.to_string())
    }

    /// Open a Jellyfin WebSocket session, maintain KeepAlive heartbeats, and
    /// forward incoming remote-control commands to `on_command` until the
    /// connection closes or errors.
    pub async fn run_remote_socket<F, Fut>(&self, on_command: F) -> Result<(), SourceError>
    where
        F: FnMut(JellyfinRemoteCommand) -> Fut,
        Fut: Future<Output = ()>,
    {
        self.run_remote_socket_with_timeouts(
            WS_CONNECT_TIMEOUT,
            Duration::from_secs(DEFAULT_KEEPALIVE_SECS),
            on_command,
        )
        .await
    }

    async fn run_remote_socket_with_timeouts<F, Fut>(
        &self,
        connect_timeout: Duration,
        initial_keepalive: Duration,
        mut on_command: F,
    ) -> Result<(), SourceError>
    where
        F: FnMut(JellyfinRemoteCommand) -> Fut,
        Fut: Future<Output = ()>,
    {
        let url = self.ws_url()?;
        let mut request = url
            .into_client_request()
            .map_err(|e| SourceError::InvalidInput(e.to_string()))?;
        if let Ok(header) = HeaderValue::from_str(&self.auth_header(self.access_token.as_deref())) {
            request.headers_mut().insert("Authorization", header);
        }

        let (ws, _) =
            tokio::time::timeout(connect_timeout, tokio_tungstenite::connect_async(request))
                .await
                .map_err(|_| SourceError::Backend("Jellyfin WebSocket connect timed out".into()))?
                .map_err(|e| {
                    SourceError::Backend(format!("Jellyfin WebSocket connect failed: {e}"))
                })?;
        let (mut sink, mut stream) = ws.split();

        let mut keepalive_interval = initial_keepalive;
        let mut heartbeat = tokio::time::interval(keepalive_interval);
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // Consume the immediate first tick so we don't spam KeepAlive on connect.
        heartbeat.tick().await;
        let mut last_activity = tokio::time::Instant::now();

        loop {
            let liveness_timeout = keepalive_interval.saturating_mul(3);
            let liveness_deadline = last_activity + liveness_timeout;
            tokio::select! {
                _ = tokio::time::sleep_until(liveness_deadline) => {
                    return Err(SourceError::Backend("Jellyfin WebSocket read liveness timed out".into()));
                }
                _ = heartbeat.tick() => {
                    if let Err(e) = sink.send(Message::text(r#"{"MessageType":"KeepAlive"}"#)).await {
                        return Err(SourceError::Backend(format!("Jellyfin WebSocket keepalive failed: {e}")));
                    }
                }
                next = stream.next() => {
                    let Some(frame) = next else {
                        return Ok(());
                    };
                    last_activity = tokio::time::Instant::now();
                    match frame {
                        Ok(Message::Text(text)) => match parse_ws_message(text.as_str()) {
                            // The server's KeepAlive answers ours; replying to it starts
                            // an echo loop, so only the heartbeat sends KeepAlive.
                            WsMessage::KeepAlive => {}
                            WsMessage::ForceKeepAlive(server_secs) => {
                                let next_interval = Duration::from_secs((server_secs / 2).clamp(10, 60));
                                if next_interval != keepalive_interval {
                                    keepalive_interval = next_interval;
                                    heartbeat = tokio::time::interval(keepalive_interval);
                                    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                                    heartbeat.tick().await;
                                }
                                let _ = sink.send(Message::text(r#"{"MessageType":"KeepAlive"}"#)).await;
                            }
                            WsMessage::Command(cmd) => {
                                on_command(cmd).await;
                            }
                            WsMessage::Ignored => {}
                        },
                        Ok(Message::Ping(payload)) => {
                            let _ = sink.send(Message::Pong(payload)).await;
                        }
                        Ok(Message::Close(_)) => return Ok(()),
                        Ok(_) => {}
                        Err(e) => {
                            return Err(SourceError::Backend(format!("Jellyfin WebSocket read failed: {e}")));
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_websocket_url_preserving_subpath_and_scheme() {
        let http = JellyfinClient::new(
            "http://192.168.1.5:8096/jf/",
            Some("tok"),
            "dev-1",
            Some("u1"),
        );
        assert_eq!(
            http.ws_url().expect("ws url"),
            "ws://192.168.1.5:8096/jf/socket?api_key=tok&deviceId=dev-1"
        );

        let https = JellyfinClient::new(
            "https://media.example.com",
            Some("tok"),
            "dev-2",
            Some("u1"),
        );
        assert_eq!(
            https.ws_url().expect("wss url"),
            "wss://media.example.com/socket?api_key=tok&deviceId=dev-2"
        );

        let upper_https = JellyfinClient::new(
            "HTTPS://media.example.com/jf/",
            Some("tok"),
            "dev-3",
            Some("u1"),
        );
        assert_eq!(
            upper_https.ws_url().expect("uppercase https"),
            "wss://media.example.com/jf/socket?api_key=tok&deviceId=dev-3"
        );

        let upper_http =
            JellyfinClient::new("HTTP://127.0.0.1:8096", Some("tok"), "dev-4", Some("u1"));
        assert_eq!(
            upper_http.ws_url().expect("uppercase http"),
            "ws://127.0.0.1:8096/socket?api_key=tok&deviceId=dev-4"
        );

        let unsupported =
            JellyfinClient::new("ftp://media.example.com", Some("tok"), "dev-5", Some("u1"));
        assert!(unsupported.ws_url().is_err());
    }

    #[tokio::test]
    async fn run_remote_socket_times_out_on_stalled_handshake_and_silent_server() {
        // Silent TCP accept that never answers the HTTP upgrade -> connect timeout.
        let stalled_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let stalled_addr = stalled_listener.local_addr().expect("addr");
        let _hold = tokio::spawn(async move {
            let (_stream, _) = stalled_listener.accept().await.expect("accept");
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let client = JellyfinClient::new(
            &format!("http://{stalled_addr}"),
            Some("tok"),
            "dev-1",
            Some("u1"),
        );
        let err = client
            .run_remote_socket_with_timeouts(
                Duration::from_millis(50),
                Duration::from_secs(1),
                |_| async {},
            )
            .await
            .expect_err("stalled connect must time out");
        assert!(
            err.to_string().contains("connect timed out"),
            "unexpected error: {err}"
        );

        // Connected WebSocket that never sends any frame -> read liveness timeout.
        let silent_listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let silent_addr = silent_listener.local_addr().expect("addr");
        let _silent = tokio::spawn(async move {
            let (stream, _) = silent_listener.accept().await.expect("accept");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("accept ws");
            tokio::time::sleep(Duration::from_secs(5)).await;
            let _ = ws.close(None).await;
        });
        let client = JellyfinClient::new(
            &format!("http://{silent_addr}"),
            Some("tok"),
            "dev-1",
            Some("u1"),
        );
        let err = client
            .run_remote_socket_with_timeouts(
                Duration::from_secs(1),
                Duration::from_millis(30),
                |_| async {},
            )
            .await
            .expect_err("silent server must trigger liveness timeout");
        assert!(
            err.to_string().contains("liveness timed out"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn parses_play_playstate_and_general_commands() {
        assert_eq!(
            parse_ws_message(
                r#"{"MessageType":"Play","Data":{"ItemIds":["a","b"],"PlayCommand":"PlayNext","StartIndex":1,"StartPositionTicks":50000000}}"#
            ),
            WsMessage::Command(JellyfinRemoteCommand::Play {
                item_ids: vec!["a".into(), "b".into()],
                play_command: JellyfinPlayCommand::PlayNext,
                start_index: Some(1),
                start_position_ticks: Some(50_000_000),
            })
        );

        assert_eq!(
            parse_ws_message(
                r#"{"MessageType":"Playstate","Data":{"Command":"Seek","SeekPositionTicks":120000000}}"#
            ),
            WsMessage::Command(JellyfinRemoteCommand::Playstate {
                command: JellyfinPlaystateCommand::Seek,
                seek_position_ticks: Some(120_000_000),
            })
        );

        assert_eq!(
            parse_ws_message(
                r#"{"MessageType":"GeneralCommand","Data":{"Name":"SetVolume","Arguments":{"Volume":"65"}}}"#
            ),
            WsMessage::Command(JellyfinRemoteCommand::General(
                JellyfinGeneralCommand::SetVolume(65)
            ))
        );

        assert_eq!(
            parse_ws_message(r#"{"MessageType":"ForceKeepAlive","Data":60}"#),
            WsMessage::ForceKeepAlive(60)
        );
    }

    #[tokio::test]
    async fn run_remote_socket_receives_commands_and_does_not_echo_keepalive() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            let mut ws = tokio_tungstenite::accept_async(stream)
                .await
                .expect("accept ws");
            ws.send(Message::text(
                r#"{"MessageType":"ForceKeepAlive","Data":40}"#,
            ))
            .await
            .expect("send keepalive");
            let reply = ws.next().await.expect("reply").expect("text");
            assert!(reply.to_text().unwrap().contains("KeepAlive"));

            ws.send(Message::text(r#"{"MessageType":"KeepAlive"}"#))
                .await
                .expect("send server keepalive");
            ws.send(Message::text(
                r#"{"MessageType":"Playstate","Data":{"Command":"PlayPause"}}"#,
            ))
            .await
            .expect("send playpause");
            ws.send(Message::Close(None)).await.expect("close");
            while let Some(Ok(frame)) = ws.next().await {
                assert!(!frame.is_text(), "client echoed a server frame: {frame:?}");
            }
        });

        let client =
            JellyfinClient::new(&format!("http://{addr}"), Some("tok"), "dev-1", Some("u1"));
        let mut received = Vec::new();
        client
            .run_remote_socket(|cmd| {
                received.push(cmd);
                async {}
            })
            .await
            .expect("ws loop");
        server.await.expect("server");

        assert_eq!(
            received,
            vec![JellyfinRemoteCommand::Playstate {
                command: JellyfinPlaystateCommand::PlayPause,
                seek_position_ticks: None,
            }]
        );
    }
}
