use crate::manifest::{ManifestError, SOURCE_STATION_PREFIX, StationManifest};
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

const MANIFEST_FETCH_CONCURRENCY: usize = 8;

static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn http_client() -> Result<&'static reqwest::Client, RegistryError> {
    if let Some(client) = HTTP_CLIENT.get() {
        return Ok(client);
    }
    let client = utils::http::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| RegistryError::Network(e.to_string()))?;
    Ok(HTTP_CLIENT.get_or_init(|| client))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistryIndex {
    pub registry_name: String,
    pub description: String,
    pub stations: Vec<RegistryStationRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistryStationRef {
    pub id: String,
    pub manifest_url: String,
}

#[derive(Debug, Clone, Default)]
pub struct StationRegistry {
    stations: HashMap<String, StationManifest>,
    /// Runtime inserts; kept out of the curated listing.
    runtime_ids: std::collections::HashSet<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("Registry name cannot be empty")]
    EmptyName,
    #[error("Registry description cannot be empty")]
    EmptyDescription,
    #[error("Registry must contain at least one station")]
    NoStations,
    #[error(
        "Station ID must contain only alphanumeric characters, underscores, and dashes, and not start with \"server-\": {0}"
    )]
    InvalidStationId(String),
    #[error("Manifest URL cannot be empty for station: {0}")]
    InvalidManifestUrl(String),
}

impl RegistryIndex {
    pub fn validate(&self) -> Result<(), IndexError> {
        if self.registry_name.trim().is_empty() {
            return Err(IndexError::EmptyName);
        }
        if self.description.trim().is_empty() {
            return Err(IndexError::EmptyDescription);
        }
        if self.stations.is_empty() {
            return Err(IndexError::NoStations);
        }
        for station in &self.stations {
            if station.id.trim().is_empty()
                || station.id.starts_with(SOURCE_STATION_PREFIX)
                || !station
                    .id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Err(IndexError::InvalidStationId(station.id.clone()));
            }
            if station.manifest_url.trim().is_empty() {
                return Err(IndexError::InvalidManifestUrl(station.id.clone()));
            }
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("JSON parsing error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Registry index validation error: {0}")]
    InvalidIndex(#[from] IndexError),
    #[error("Manifest validation error: {0}")]
    Validation(#[from] ManifestError),
    #[error("Network error: {0}")]
    Network(String),
    #[error("Station errors: {0}")]
    StationErrors(String),
}

fn is_http(s: &str) -> bool {
    s.starts_with("http://") || s.starts_with("https://")
}

/// Resolve a relative HTTP manifest URL against its index URL using RFC 3986
/// URL joining so pathless origins (`https://example.com`) work properly.
fn resolve_http_url(
    url_or_path: &str,
    base_url: Option<&str>,
) -> Result<reqwest::Url, RegistryError> {
    let parsed = if is_http(url_or_path) {
        reqwest::Url::parse(url_or_path)
            .map_err(|e| RegistryError::Network(format!("invalid URL '{url_or_path}': {e}")))?
    } else if let Some(base) = base_url.filter(|s| is_http(s)) {
        let base_parsed = reqwest::Url::parse(base)
            .map_err(|e| RegistryError::Network(format!("invalid base URL '{base}': {e}")))?;
        base_parsed.join(url_or_path).map_err(|e| {
            RegistryError::Network(format!(
                "failed to resolve '{url_or_path}' against '{base}': {e}"
            ))
        })?
    } else {
        return Err(RegistryError::Network(format!(
            "unsupported URL '{url_or_path}'"
        )));
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(RegistryError::Network(format!(
            "unsupported URL scheme: {}",
            parsed.scheme()
        )));
    }
    Ok(parsed)
}

/// Resolve a local registry manifest path safely underneath `base_dir`,
/// rejecting absolute paths and `..` parent traversals.
fn resolve_local_path(url_or_path: &str, base_dir: Option<&str>) -> Result<PathBuf, RegistryError> {
    let Some(base) = base_dir else {
        return Ok(PathBuf::from(url_or_path));
    };
    let rel = Path::new(url_or_path);
    if rel.is_absolute() {
        return Err(RegistryError::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("manifest path must be relative to registry directory: {url_or_path}"),
        )));
    }
    let mut joined = PathBuf::from(base);
    for component in rel.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => joined.push(part),
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(RegistryError::Io(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("manifest path cannot escape registry directory: {url_or_path}"),
                )));
            }
        }
    }
    Ok(joined)
}

async fn fetch_content(
    url_or_path: &str,
    base_url_or_dir: Option<&str>,
) -> Result<(String, String), RegistryError> {
    let use_http = is_http(url_or_path) || base_url_or_dir.is_some_and(is_http);

    if use_http {
        let url = resolve_http_url(url_or_path, base_url_or_dir)?;
        let client = http_client()?;

        let text = client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| RegistryError::Network(e.to_string()))?
            .error_for_status()
            .map_err(|e| RegistryError::Network(e.to_string()))?
            .text()
            .await
            .map_err(|e| RegistryError::Network(e.to_string()))?;

        Ok((text, url.to_string()))
    } else {
        let path = resolve_local_path(url_or_path, base_url_or_dir)?;
        let text = tokio::fs::read_to_string(&path).await?;
        let parent = path
            .parent()
            .unwrap_or(Path::new(""))
            .to_string_lossy()
            .to_string();

        Ok((text, parent))
    }
}

impl StationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn import_registry(&mut self, url_or_path: &str) -> Result<(), RegistryError> {
        let (index_content, base_url_or_dir) = match fetch_content(url_or_path, None).await {
            Ok(res) => res,
            Err(e) => {
                tracing::error!("Failed to fetch registry index from {}: {}", url_or_path, e);
                return Err(e);
            }
        };

        let index: RegistryIndex = match serde_json::from_str(&index_content) {
            Ok(idx) => idx,
            Err(e) => {
                tracing::error!("Failed to parse registry index from {}: {}", url_or_path, e);
                return Err(RegistryError::Json(e));
            }
        };

        if let Err(e) = index.validate() {
            tracing::error!("Invalid registry index from {}: {}", url_or_path, e);
            return Err(RegistryError::InvalidIndex(e));
        }

        let fetched = stream::iter(index.stations.into_iter().map(|station_ref| {
            let base = base_url_or_dir.clone();
            async move {
                let res = fetch_content(&station_ref.manifest_url, Some(&base)).await;
                (station_ref, res)
            }
        }))
        .buffered(MANIFEST_FETCH_CONCURRENCY)
        .collect::<Vec<_>>()
        .await;

        let mut station_errors = Vec::new();

        for (station_ref, res) in fetched {
            match res {
                Ok((manifest_content, _)) => {
                    match serde_json::from_str::<StationManifest>(&manifest_content) {
                        Ok(manifest) => {
                            if manifest.id != station_ref.id {
                                let msg = format!(
                                    "Station id mismatch: index id={} manifest id={}",
                                    station_ref.id, manifest.id
                                );
                                tracing::warn!("{}", msg);
                                station_errors.push(msg);
                                continue;
                            }
                            if let Err(e) = manifest.validate() {
                                let msg = format!(
                                    "Imported station '{}' failed validation: {}",
                                    station_ref.id, e
                                );
                                tracing::warn!("{}", msg);
                                station_errors.push(msg);
                            } else {
                                self.runtime_ids.remove(&manifest.id);
                                self.stations.insert(manifest.id.clone(), manifest);
                            }
                        }
                        Err(e) => {
                            let msg =
                                format!("Failed to parse station for '{}': {}", station_ref.id, e);
                            tracing::warn!("{}", msg);
                            station_errors.push(msg);
                        }
                    }
                }
                Err(e) => {
                    let msg = format!("Failed to fetch station '{}': {}", station_ref.id, e);
                    tracing::warn!("{}", msg);
                    station_errors.push(msg);
                }
            }
        }

        if !station_errors.is_empty() {
            let mut combined = station_errors[0].clone();
            if station_errors.len() > 1 {
                combined.push_str(&format!(" (and {} more errors)", station_errors.len() - 1));
            }
            return Err(RegistryError::StationErrors(combined));
        }

        Ok(())
    }

    /// Insert a built manifest; bypassing registry JSON validation.
    pub fn insert_manifest(&mut self, manifest: StationManifest) {
        self.runtime_ids.insert(manifest.id.clone());
        self.stations.insert(manifest.id.clone(), manifest);
    }

    /// Insert a manifest as a curated station (shown in the Selected list).
    pub fn pin_manifest(&mut self, manifest: StationManifest) {
        self.runtime_ids.remove(&manifest.id);
        self.stations.insert(manifest.id.clone(), manifest);
    }

    /// Forget a station, wherever it came from.
    pub fn remove(&mut self, id: &str) {
        self.runtime_ids.remove(id);
        self.stations.remove(id);
    }

    /// True when the station shows in the curated (Selected) list.
    pub fn is_registry_station(&self, id: &str) -> bool {
        self.stations.contains_key(id) && !self.runtime_ids.contains(id)
    }

    pub fn all_stations(&self) -> Vec<&StationManifest> {
        let mut vec: Vec<_> = self.stations.values().collect();
        vec.sort_by(|a, b| a.name.cmp(&b.name));
        vec
    }

    pub fn get(&self, id: &str) -> Option<&StationManifest> {
        self.stations.get(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn resolves_relative_http_urls_including_pathless_origins() {
        assert_eq!(
            resolve_http_url("./stations/a.json", Some("https://example.com"))
                .unwrap()
                .as_str(),
            "https://example.com/stations/a.json"
        );
        assert_eq!(
            resolve_http_url(
                "./stations/a.json",
                Some("https://example.com/reg/index.json")
            )
            .unwrap()
            .as_str(),
            "https://example.com/reg/stations/a.json"
        );
        assert_eq!(
            resolve_http_url(
                "https://cdn.example.com/b.json",
                Some("https://example.com")
            )
            .unwrap()
            .as_str(),
            "https://cdn.example.com/b.json"
        );
    }

    #[test]
    fn local_manifest_path_rejects_traversal_and_absolute_paths() {
        assert!(resolve_local_path("../secret.json", Some("/tmp/reg")).is_err());
        assert!(resolve_local_path("sub/../../secret.json", Some("/tmp/reg")).is_err());
        assert!(resolve_local_path("/etc/passwd", Some("/tmp/reg")).is_err());
        assert_eq!(
            resolve_local_path("./stations/a.json", Some("/tmp/reg")).unwrap(),
            PathBuf::from("/tmp/reg/stations/a.json")
        );
    }

    #[tokio::test]
    async fn test_import_local_registry() {
        let dir = tempdir().unwrap();
        let index_path = dir.path().join("index.json");
        let manifest_path = dir.path().join("test_station.json");

        let index_json = r#"{
            "registry_name": "Test Registry",
            "description": "Test",
            "stations": [
                {
                    "id": "test_station",
                    "manifest_url": "./test_station.json"
                }
            ]
        }"#;

        let manifest_json = r#"{
            "schema_version": "1.0",
            "id": "test_station",
            "name": "Test Station",
            "description": "Test",
            "streams": [
                {
                    "id": "main",
                    "name": "Main",
                    "url": "https://example.com/stream"
                }
            ]
        }"#;

        fs::write(&index_path, index_json).unwrap();
        fs::write(&manifest_path, manifest_json).unwrap();

        let mut registry = StationRegistry::new();
        registry
            .import_registry(index_path.to_str().unwrap())
            .await
            .unwrap();

        assert_eq!(registry.stations.len(), 1);
        assert!(registry.get("test_station").is_some());
    }

    #[tokio::test]
    async fn local_registry_rejects_parent_traversal_manifest() {
        let outer = tempdir().unwrap();
        let inner = outer.path().join("reg");
        fs::create_dir_all(&inner).unwrap();
        let secret_manifest = outer.path().join("outside.json");
        let index_path = inner.join("index.json");

        fs::write(
            &secret_manifest,
            r#"{
                "schema_version": "1.0",
                "id": "outside",
                "name": "Outside",
                "description": "desc",
                "streams": [{ "id": "main", "name": "Main", "url": "https://example.com/s" }]
            }"#,
        )
        .unwrap();
        fs::write(
            &index_path,
            r#"{
                "registry_name": "Test",
                "description": "Test",
                "stations": [{ "id": "outside", "manifest_url": "../outside.json" }]
            }"#,
        )
        .unwrap();

        let mut registry = StationRegistry::new();
        let err = registry.import_registry(index_path.to_str().unwrap()).await;
        assert!(err.is_err());
        assert!(registry.get("outside").is_none());
    }

    #[test]
    fn runtime_inserts_stay_out_of_registry_listing() {
        let manifest_json = r#"{
            "schema_version": "1.0",
            "id": "browser-uuid",
            "name": "Browser Station",
            "description": "d",
            "streams": [{ "id": "main", "name": "Live", "url": "https://example.com/s" }]
        }"#;
        let manifest: StationManifest = serde_json::from_str(manifest_json).unwrap();

        let mut registry = StationRegistry::new();
        registry.insert_manifest(manifest);

        assert!(registry.get("browser-uuid").is_some());
        assert_eq!(registry.all_stations().len(), 1);
        assert!(!registry.is_registry_station("browser-uuid"));

        let manifest = registry.get("browser-uuid").unwrap().clone();
        registry.pin_manifest(manifest);
        assert!(registry.is_registry_station("browser-uuid"));
    }

    #[test]
    fn test_validate_registry_index() {
        let valid_json = r#"{
            "registry_name": "Official Kopuz Radio Registry",
            "description": "Default radio stations",
            "stations": [
                { "id": "listen_moe", "manifest_url": "./stations/listen_moe.json" }
            ]
        }"#;
        let index: RegistryIndex = serde_json::from_str(valid_json).unwrap();
        assert!(index.validate().is_ok());

        let invalid_json_empty_name = r#"{
            "registry_name": "   ",
            "description": "desc",
            "stations": [{ "id": "a", "manifest_url": "url" }]
        }"#;
        let index: RegistryIndex = serde_json::from_str(invalid_json_empty_name).unwrap();
        assert!(matches!(index.validate(), Err(IndexError::EmptyName)));

        let invalid_json_no_stations = r#"{
            "registry_name": "name",
            "description": "desc",
            "stations": []
        }"#;
        let index: RegistryIndex = serde_json::from_str(invalid_json_no_stations).unwrap();
        assert!(matches!(index.validate(), Err(IndexError::NoStations)));

        let invalid_json_empty_id = r#"{
            "registry_name": "name",
            "description": "desc",
            "stations": [{ "id": "", "manifest_url": "url" }]
        }"#;
        let index: RegistryIndex = serde_json::from_str(invalid_json_empty_id).unwrap();
        assert!(matches!(
            index.validate(),
            Err(IndexError::InvalidStationId(_))
        ));
    }

    #[tokio::test]
    async fn a_registry_cannot_claim_a_source_station_id() {
        let dir = tempdir().unwrap();
        let index_path = dir.path().join("index.json");
        let index_json = r#"{
            "registry_name": "Test Registry",
            "description": "Test",
            "stations": [{ "id": "server-r-1", "manifest_url": "./s.json" }]
        }"#;
        let manifest_json = r#"{
            "schema_version": "1.0",
            "id": "server-r-1",
            "name": "Test Station",
            "description": "Test",
            "streams": [{ "id": "main", "name": "Main", "url": "https://example.com/s" }]
        }"#;
        fs::write(&index_path, index_json).unwrap();
        fs::write(dir.path().join("s.json"), manifest_json).unwrap();

        let mut registry = StationRegistry::new();
        let result = registry.import_registry(index_path.to_str().unwrap()).await;

        assert!(result.is_err());
        assert!(registry.get("server-r-1").is_none());
    }
}
