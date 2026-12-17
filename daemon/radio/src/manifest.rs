use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

fn default_icon() -> String {
    "fa-solid fa-radio".to_string()
}

fn default_poll_secs() -> u64 {
    5
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StationManifest {
    pub schema_version: String,
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub streams: Vec<StreamDef>,
    /// How to fetch now-playing metadata for this station
    pub metadata: Option<MetadataSourceDef>,
}

impl StationManifest {
    /// True when the station has a live now-playing source (REST or WebSocket).
    /// Stations without one can fall back to ICY metadata.
    pub fn has_live_metadata(&self) -> bool {
        matches!(
            self.metadata,
            Some(MetadataSourceDef::Rest(_)) | Some(MetadataSourceDef::WebSocket(_))
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamDef {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub codec: Option<String>,
    #[serde(default)]
    pub bitrate: Option<u32>,
    #[serde(default)]
    pub icon: Option<String>,
}

/// WebSocket, REST, or Static metadata source
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum MetadataSourceDef {
    #[serde(rename = "websocket")]
    WebSocket(WebSocketSourceDef),
    #[serde(rename = "rest")]
    Rest(RestSourceDef),
    #[serde(rename = "static")]
    Static(StaticSourceDef),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebSocketSourceDef {
    /// URL template, e.g. "wss://listen.moe/{stream_key}/gateway_v2"
    pub url: String,
    #[serde(default)]
    pub stream_url_map: HashMap<String, String>,
    #[serde(default)]
    pub message_filter: Option<WsMessageFilter>,
    #[serde(default)]
    pub heartbeat: Option<WsHeartbeat>,
    pub mapping: FieldMapping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsMessageFilter {
    pub op_field: String,
    pub op_value: u64,
    pub type_field: Option<String>,
    pub type_value: Option<String>,
    pub data_field: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsHeartbeat {
    pub message: String,
    pub interval_field: String,
    pub default_interval_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestSourceDef {
    /// default metadata URL; used when stream_url_map has no override.
    pub url: String,
    /// per-stream metadata URL overrides (stream_id → full URL).
    /// when present, the matching URL is used instead of `url`.
    #[serde(default)]
    pub stream_url_map: HashMap<String, String>,
    #[serde(default = "default_poll_secs")]
    pub poll_interval_secs: u64,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    /// when the API returns an array with entries for multiple channels,
    /// use this to select the correct entry for the active stream.
    #[serde(default)]
    pub entry_selector: Option<EntrySelector>,
    /// Maps stream IDs to display names for entry_selector matching
    /// when match_value_from is StreamName.
    #[serde(default)]
    pub stream_name_map: HashMap<String, String>,
    pub mapping: FieldMapping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaticSourceDef {
    /// Fallback title shown for all streams that have no override.
    pub title: String,
    /// Fallback artist shown for all streams that have no override.
    pub artist: String,
    /// Optional fallback cover art URL (must be https://).
    #[serde(default)]
    pub cover_url: Option<String>,
    /// Per-stream metadata overrides keyed by stream id.
    #[serde(default)]
    pub stream_overrides: HashMap<String, StaticStreamMeta>,
}

/// Per-stream static metadata override.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaticStreamMeta {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub cover_url: Option<String>,
}

impl StaticSourceDef {
    /// Resolve the effective metadata for a given stream_id.
    /// Returns the stream-specific override if present, otherwise falls back
    /// to the top-level fields.
    pub fn resolve(&self, stream_id: &str) -> (&str, &str, Option<&str>) {
        if let Some(ov) = self.stream_overrides.get(stream_id) {
            (
                ov.title.as_str(),
                ov.artist.as_str(),
                ov.cover_url.as_deref().or(self.cover_url.as_deref()),
            )
        } else {
            (
                self.title.as_str(),
                self.artist.as_str(),
                self.cover_url.as_deref(),
            )
        }
    }
}

/// User-defined paths to extract metadata from JSON responses
/// Uses dot-notation: "song.title", "song.artists.0.name"
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldMapping {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub artwork_url: Option<String>,
    #[serde(default)]
    pub artwork_url_template: Option<String>,
    #[serde(default)]
    pub artist_separator: Option<String>,
    #[serde(default)]
    pub artist_array_field: Option<String>,
}

/// Source station ids start with this, so none can be a registry's or the directory's.
pub const SOURCE_STATION_PREFIX: &str = "server-";

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("Unsupported schema version: {0}")]
    UnsupportedSchemaVersion(String),
    #[error(
        "Manifest ID must contain only alphanumeric characters, underscores, and dashes, and not start with \"server-\""
    )]
    InvalidId,
    #[error("Manifest name cannot be empty")]
    EmptyName,
    #[error("Manifest description cannot be empty")]
    EmptyDescription,
    #[error("Stream URLs must use https:// or wss:// scheme. Invalid URL: {0}")]
    InsecureUrl(String),
    #[error("Manifest must contain at least one stream")]
    NoStreams,
    #[error("Stream ID cannot be empty")]
    EmptyStreamId,
    #[error("Duplicate stream ID: {0}")]
    DuplicateStreamId(String),
    #[error("Static metadata title cannot be empty")]
    EmptyStaticTitle,
    #[error("Static metadata artist cannot be empty")]
    EmptyStaticArtist,
    #[error("Static metadata cover_url must use https://. Invalid URL: {0}")]
    InsecureStaticCoverUrl(String),
}

impl StationManifest {
    pub fn validate(&self) -> Result<(), ManifestError> {
        if !matches!(self.schema_version.as_str(), "1" | "1.0") {
            return Err(ManifestError::UnsupportedSchemaVersion(
                self.schema_version.clone(),
            ));
        }

        if self.id.trim().is_empty()
            || self.id.starts_with(SOURCE_STATION_PREFIX)
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(ManifestError::InvalidId);
        }

        if self.name.trim().is_empty() {
            return Err(ManifestError::EmptyName);
        }

        if self.description.trim().is_empty() {
            return Err(ManifestError::EmptyDescription);
        }

        if self.streams.is_empty() {
            return Err(ManifestError::NoStreams);
        }

        let mut seen_stream_ids: HashSet<String> = HashSet::new();

        for stream in &self.streams {
            if stream.id.trim().is_empty() {
                return Err(ManifestError::EmptyStreamId);
            }
            if !seen_stream_ids.insert(stream.id.clone()) {
                return Err(ManifestError::DuplicateStreamId(stream.id.clone()));
            }
            if !stream.url.starts_with("https://")
                && !stream.url.starts_with("http://")
                && !stream.url.starts_with("wss://")
            {
                return Err(ManifestError::InsecureUrl(stream.url.clone()));
            }
        }

        if let Some(meta) = &self.metadata {
            match meta {
                MetadataSourceDef::WebSocket(ws) => {
                    if !ws.url.starts_with("wss://") {
                        return Err(ManifestError::InsecureUrl(ws.url.clone()));
                    }
                    for url in ws.stream_url_map.values() {
                        if !url.starts_with("wss://") {
                            return Err(ManifestError::InsecureUrl(url.clone()));
                        }
                    }
                }
                MetadataSourceDef::Rest(rest) => {
                    if !rest.url.starts_with("https://") {
                        return Err(ManifestError::InsecureUrl(rest.url.clone()));
                    }
                    for url in rest.stream_url_map.values() {
                        if !url.starts_with("https://") {
                            return Err(ManifestError::InsecureUrl(url.clone()));
                        }
                    }
                }
                MetadataSourceDef::Static(static_def) => {
                    if static_def.title.trim().is_empty() {
                        return Err(ManifestError::EmptyStaticTitle);
                    }
                    if static_def.artist.trim().is_empty() {
                        return Err(ManifestError::EmptyStaticArtist);
                    }
                    if let Some(url) = &static_def.cover_url
                        && !url.starts_with("https://")
                    {
                        return Err(ManifestError::InsecureStaticCoverUrl(url.clone()));
                    }
                    for ov in static_def.stream_overrides.values() {
                        if ov.title.trim().is_empty() {
                            return Err(ManifestError::EmptyStaticTitle);
                        }
                        if ov.artist.trim().is_empty() {
                            return Err(ManifestError::EmptyStaticArtist);
                        }
                        if let Some(url) = &ov.cover_url
                            && !url.starts_with("https://")
                        {
                            return Err(ManifestError::InsecureStaticCoverUrl(url.clone()));
                        }
                    }
                }
            }
        }

        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum MatchValueFrom {
    /// match against the stream's display name from stream_name_map (e.g. "J1 HITS")
    #[default]
    StreamName,
    /// match against the raw stream id (e.g. "J1HITS")
    StreamId,
}

/// selects one entry from an array by matching a field value.
/// used when a single API response contains data for multiple streams/channels.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntrySelector {
    /// Dot-path to the array within the response (e.g. "station")
    pub array_path: String,
    /// Field within each array element to match against (e.g. "name")
    pub match_field: String,
    #[serde(default)]
    pub match_value_from: MatchValueFrom,
}

#[cfg(test)]
mod tests;
