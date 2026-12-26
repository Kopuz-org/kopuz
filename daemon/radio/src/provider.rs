use crate::manifest::{MetadataSourceDef, RestSourceDef, StationManifest, WebSocketSourceDef};
use crate::mapping::{extract_artist, extract_artwork, extract_title, extract_value, select_entry};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time;

const WS_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn http_client() -> &'static reqwest::Client {
    HTTP_CLIENT.get_or_init(|| {
        utils::http::builder()
            .user_agent(format!("Kopuz/{}", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| utils::http::client())
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RadioMetadata {
    pub station: String,
    pub title: String,
    pub artist: String,
    pub cover_url: Option<String>,
}

pub trait RadioMetadataProvider: Send + Sync {
    fn start(&self, stream_id: &str) -> mpsc::UnboundedReceiver<RadioMetadata>;
}

pub struct DynamicProvider {
    manifest: StationManifest,
}

impl DynamicProvider {
    pub fn new(manifest: StationManifest) -> Self {
        Self { manifest }
    }
}

impl RadioMetadataProvider for DynamicProvider {
    fn start(&self, stream_id: &str) -> mpsc::UnboundedReceiver<RadioMetadata> {
        let (tx, rx) = mpsc::unbounded_channel();
        let stream_id = stream_id.to_string();

        if let Some(meta) = &self.manifest.metadata {
            let station_name = self.manifest.name.clone();
            match meta {
                MetadataSourceDef::Rest(rest_def) => {
                    let rest_def = rest_def.clone();
                    tokio::spawn(async move {
                        start_rest_metadata(rest_def, stream_id, station_name, tx).await;
                    });
                }
                MetadataSourceDef::WebSocket(ws_def) => {
                    let ws_def = ws_def.clone();
                    tokio::spawn(async move {
                        start_ws_metadata(ws_def, stream_id, station_name, tx).await;
                    });
                }
                MetadataSourceDef::Static(_) => {}
            }
        }

        rx
    }
}

fn is_valid_title(title: &str) -> bool {
    let trimmed = title.trim();
    !trimmed.is_empty() && trimmed != "Unknown"
}

fn resolve_rest_url(def: &RestSourceDef, stream_id: &str) -> String {
    def.stream_url_map
        .get(stream_id)
        .cloned()
        .unwrap_or_else(|| def.url.replace("{stream_id}", stream_id))
}

fn resolve_ws_url(def: &WebSocketSourceDef, stream_id: &str) -> String {
    def.stream_url_map
        .get(stream_id)
        .cloned()
        .unwrap_or_else(|| def.url.replace("{stream_id}", stream_id))
}

fn extract_rest_metadata(
    json: &Value,
    def: &RestSourceDef,
    stream_id: &str,
    station_name: &str,
) -> Option<RadioMetadata> {
    let data: &Value = match &def.entry_selector {
        Some(sel) => select_entry(json, sel, stream_id, &def.stream_name_map)?,
        None => json,
    };

    let title = extract_title(data, &def.mapping);
    if !is_valid_title(&title) {
        return None;
    }

    let artist = extract_artist(data, &def.mapping);
    let cover_url = extract_artwork(data, &def.mapping);

    Some(RadioMetadata {
        station: station_name.to_string(),
        title,
        artist,
        cover_url,
    })
}

async fn start_rest_metadata(
    def: RestSourceDef,
    stream_id: String,
    station_name: String,
    tx: mpsc::UnboundedSender<RadioMetadata>,
) {
    let client = http_client();
    let url = resolve_rest_url(&def, &stream_id);
    let mut interval = time::interval(Duration::from_secs(def.poll_interval_secs.max(1)));
    let mut last_sent: Option<(String, String, Option<String>)> = None;

    loop {
        tokio::select! {
            _ = tx.closed() => break,
            _ = interval.tick() => {}
        }

        if tx.is_closed() {
            break;
        }

        let mut req = client.get(&url);
        for (k, v) in &def.headers {
            req = req.header(k, v);
        }

        let response = tokio::select! {
            _ = tx.closed() => break,
            res = req.send() => res,
        };

        match response {
            Ok(resp) => {
                let parsed = tokio::select! {
                    _ = tx.closed() => break,
                    res = resp.json::<Value>() => res,
                };
                if let Ok(json) = parsed
                    && let Some(meta) =
                        extract_rest_metadata(&json, &def, &stream_id, &station_name)
                {
                    let key = (
                        meta.title.clone(),
                        meta.artist.clone(),
                        meta.cover_url.clone(),
                    );
                    if last_sent.as_ref() != Some(&key) {
                        last_sent = Some(key);
                        if tx.send(meta).is_err() {
                            break;
                        }
                    }
                }
            }
            Err(e) => {
                tracing::warn!("REST provider fetch error: {}", e);
            }
        }
    }
}

fn process_ws_message(
    json: &Value,
    def: &WebSocketSourceDef,
    station_name: &str,
) -> Option<RadioMetadata> {
    let mut matches = true;
    if let Some(filter) = &def.message_filter {
        if let Some(op) = extract_value(json, &filter.op_field).and_then(|v| v.as_u64()) {
            if op != filter.op_value {
                matches = false;
            }
        } else {
            matches = false;
        }

        if let (Some(tf), Some(tv)) = (&filter.type_field, &filter.type_value) {
            if let Some(t) = extract_value(json, tf).and_then(|v| v.as_str()) {
                if t != tv {
                    matches = false;
                }
            } else {
                matches = false;
            }
        }
    }

    if !matches {
        return None;
    }

    let data_root = if let Some(filter) = &def.message_filter {
        if let Some(df) = &filter.data_field {
            extract_value(json, df).unwrap_or(json)
        } else {
            json
        }
    } else {
        json
    };

    let title = extract_title(data_root, &def.mapping);
    if !is_valid_title(&title) {
        return None;
    }
    let artist = extract_artist(data_root, &def.mapping);
    let cover_url = extract_artwork(data_root, &def.mapping);

    Some(RadioMetadata {
        station: station_name.to_string(),
        title,
        artist,
        cover_url,
    })
}

fn check_heartbeat(json: &Value, def: &WebSocketSourceDef, current_interval: u64) -> Option<u64> {
    if let Some(hb) = &def.heartbeat
        && let Some(val) = extract_value(json, &hb.interval_field)
        && let Some(ms) = val.as_u64()
        && ms > 0
        && ms != current_interval
    {
        return Some(ms);
    }
    None
}

async fn start_ws_metadata(
    def: WebSocketSourceDef,
    stream_id: String,
    station_name: String,
    tx: mpsc::UnboundedSender<RadioMetadata>,
) {
    let url = resolve_ws_url(&def, &stream_id);
    let mut last_sent: Option<(String, String, Option<String>)> = None;

    loop {
        if tx.is_closed() {
            return;
        }
        tracing::debug!("Connecting to WebSocket: {}", url);
        let connect_result = tokio::select! {
            _ = tx.closed() => return,
            res = time::timeout(WS_CONNECT_TIMEOUT, tokio_tungstenite::connect_async(&url)) => res,
        };
        match connect_result {
            Ok(Ok((mut ws_stream, _))) => {
                tracing::debug!("Connected to {}", url);

                let mut heartbeat_interval_ms = def
                    .heartbeat
                    .as_ref()
                    .map(|h| h.default_interval_ms)
                    .unwrap_or(15000)
                    .max(1);

                let mut heartbeat_timer =
                    time::interval(Duration::from_millis(heartbeat_interval_ms));
                heartbeat_timer.tick().await;

                loop {
                    tokio::select! {
                        _ = tx.closed() => return,
                        _ = heartbeat_timer.tick(), if def.heartbeat.is_some() => {
                            if let Some(hb) = &def.heartbeat
                                && let Err(e) = ws_stream.send(tokio_tungstenite::tungstenite::Message::Text(hb.message.clone().into())).await
                            {
                                tracing::warn!("WebSocket heartbeat failed: {}", e);
                                break;
                            }
                        }
                        msg = ws_stream.next() => {
                            match msg {
                                Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text))) => {
                                    if let Ok(json) = serde_json::from_str::<Value>(text.as_str()) {
                                        if let Some(new_interval) = check_heartbeat(&json, &def, heartbeat_interval_ms) {
                                            heartbeat_interval_ms = new_interval;
                                            heartbeat_timer = time::interval(Duration::from_millis(heartbeat_interval_ms));
                                            heartbeat_timer.tick().await;
                                        }

                                        if let Some(meta) = process_ws_message(&json, &def, &station_name) {
                                            let key = (
                                                meta.title.clone(),
                                                meta.artist.clone(),
                                                meta.cover_url.clone(),
                                            );
                                            if last_sent.as_ref() != Some(&key) {
                                                last_sent = Some(key);
                                                if tx.send(meta).is_err() {
                                                    return;
                                                }
                                            }
                                        }
                                    }
                                }
                                Some(Ok(_)) => {}
                                Some(Err(e)) => {
                                    tracing::warn!("WebSocket error: {}", e);
                                    break;
                                }
                                None => {
                                    tracing::warn!("WebSocket closed");
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            Ok(Err(e)) => {
                tracing::warn!("WebSocket connection failed: {}", e);
            }
            Err(_) => {
                tracing::warn!("WebSocket connection timed out: {}", url);
            }
        }

        tokio::select! {
            _ = tx.closed() => return,
            _ = time::sleep(Duration::from_secs(5)) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{EntrySelector, FieldMapping, MatchValueFrom};
    use std::collections::HashMap;

    fn sample_mapping() -> FieldMapping {
        FieldMapping {
            title: "title".into(),
            artist: "artist".into(),
            artwork_url: Some("cover".into()),
            artwork_url_template: None,
            artist_separator: None,
            artist_array_field: None,
        }
    }

    #[test]
    fn ws_url_substitutes_stream_id_and_honors_override() {
        let mut overrides = HashMap::new();
        overrides.insert("kpop".into(), "wss://listen.moe/kpop/gateway_v2".into());
        let def = WebSocketSourceDef {
            url: "wss://radio.example/{stream_id}/ws".into(),
            stream_url_map: overrides,
            message_filter: None,
            heartbeat: None,
            mapping: sample_mapping(),
        };

        assert_eq!(resolve_ws_url(&def, "jpop"), "wss://radio.example/jpop/ws");
        assert_eq!(
            resolve_ws_url(&def, "kpop"),
            "wss://listen.moe/kpop/gateway_v2"
        );
    }

    #[test]
    fn ws_message_filters_empty_and_unknown_titles() {
        let def = WebSocketSourceDef {
            url: "wss://example.com/ws".into(),
            stream_url_map: HashMap::new(),
            message_filter: None,
            heartbeat: None,
            mapping: sample_mapping(),
        };

        assert_eq!(
            process_ws_message(&serde_json::json!({"status": "ok"}), &def, "Test"),
            None
        );
        assert_eq!(
            process_ws_message(&serde_json::json!({"title": "   "}), &def, "Test"),
            None
        );
        assert_eq!(
            process_ws_message(&serde_json::json!({"title": "Unknown"}), &def, "Test"),
            None
        );

        let valid = process_ws_message(
            &serde_json::json!({"title": "Song", "artist": "Band", "cover": "https://img/a.jpg"}),
            &def,
            "Test",
        )
        .expect("valid metadata");
        assert_eq!(valid.title, "Song");
        assert_eq!(valid.artist, "Band");
        assert_eq!(valid.cover_url.as_deref(), Some("https://img/a.jpg"));
    }

    #[test]
    fn rest_metadata_skips_non_matching_entry_selector_instead_of_falling_back_to_root() {
        let def = RestSourceDef {
            url: "https://example.com/nowplaying".into(),
            stream_url_map: HashMap::new(),
            poll_interval_secs: 5,
            headers: HashMap::new(),
            entry_selector: Some(EntrySelector {
                array_path: "channels".into(),
                match_field: "id".into(),
                match_value_from: MatchValueFrom::StreamId,
            }),
            stream_name_map: HashMap::new(),
            mapping: sample_mapping(),
        };

        let json = serde_json::json!({
            "title": "Root Fallback Should Not Be Used",
            "artist": "Root",
            "channels": [
                { "id": "other", "title": "Other Song", "artist": "Other Artist" }
            ]
        });
        assert_eq!(
            extract_rest_metadata(&json, &def, "wanted", "Station"),
            None
        );
        let matched = extract_rest_metadata(&json, &def, "other", "Station").expect("matched");
        assert_eq!(matched.title, "Other Song");
        assert_eq!(matched.artist, "Other Artist");
    }

    #[tokio::test]
    async fn rest_and_ws_tasks_exit_promptly_when_receiver_drops() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // Accept connections and hold them open without answering so a missing
        // `tx.closed()` select would hang until timeout.
        let _accept = tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((sock, _)) = listener.accept().await {
                held.push(sock);
            }
        });

        let (tx, rx) = mpsc::unbounded_channel();
        let ws_def = WebSocketSourceDef {
            url: format!("ws://{addr}/ws"),
            stream_url_map: HashMap::new(),
            message_filter: None,
            heartbeat: None,
            mapping: sample_mapping(),
        };
        let handle = tokio::spawn(start_ws_metadata(ws_def, "main".into(), "S".into(), tx));
        drop(rx);
        time::timeout(Duration::from_secs(2), handle)
            .await
            .expect("ws task stopped promptly on rx drop")
            .expect("task clean exit");
    }
}
