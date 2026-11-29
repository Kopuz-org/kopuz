use crate::manifest::{ManifestError, SOURCE_STATION_PREFIX, StationManifest};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
    Io(#[from] std::io::Error),
    #[error("JSON parsing error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Registry index validation error: {0}")]
    InvalidIndex(#[from] IndexError),
    #[error("Manifest validation error: {0}")]
    Validation(#[from] ManifestError),
    #[error("Network error: {0}")]
    Network(String),
    #[error("Invalid URL or path: {0}")]
    InvalidUrl(String),
    #[error("Station errors: {0}")]
    StationErrors(String),
}

async fn fetch_content(
    url_or_path: &str,
    base_url_or_dir: Option<&str>,
) -> Result<(String, String), RegistryError> {
    let is_http = |s: &str| s.starts_with("http://") || s.starts_with("https://");

    if is_http(url_or_path) || base_url_or_dir.is_some_and(is_http) {
        {
            let url = if is_http(url_or_path) {
                url_or_path.to_string()
            } else {
                let base = base_url_or_dir
                    .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
                    .ok_or_else(|| {
                        RegistryError::InvalidUrl(
                            "Relative manifest URL requires an HTTP(S) base URL".to_string(),
                        )
                    })?;
                format!("{}/{}", base, url_or_path.trim_start_matches("./"))
            };

            let client = utils::http::builder()
                .timeout(std::time::Duration::from_secs(10))
                .build()
                .map_err(|e| RegistryError::Network(e.to_string()))?;

            let text = client
                .get(&url)
                .send()
                .await
                .map_err(|e| RegistryError::Network(e.to_string()))?
                .text()
                .await
                .map_err(|e| RegistryError::Network(e.to_string()))?;

            let new_base = if let Some(idx) = url.rfind('/') {
                url[..idx].to_string()
            } else {
                url
            };

            Ok((text, new_base))
        }
    } else {
        let path = if let Some(base) = base_url_or_dir {
            let mut p = PathBuf::from(base);
            p.push(url_or_path.trim_start_matches("./"));
            p
        } else {
            PathBuf::from(url_or_path)
        };

        let text = std::fs::read_to_string(&path)?;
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

        let mut station_errors = Vec::new();

        for station_ref in index.stations {
            match fetch_content(&station_ref.manifest_url, Some(&base_url_or_dir)).await {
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

    /// Demote a pinned station back to a runtime insert; stays playable.
    pub fn unpin_station(&mut self, id: &str) {
        if self.stations.contains_key(id) {
            self.runtime_ids.insert(id.to_string());
        }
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

    /// Stations from imported JSON registries, without runtime inserts.
    pub fn registry_stations(&self) -> Vec<&StationManifest> {
        let mut vec: Vec<_> = self
            .stations
            .values()
            .filter(|m| !self.runtime_ids.contains(&m.id))
            .collect();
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
        assert!(registry.registry_stations().is_empty());
        assert!(!registry.is_registry_station("browser-uuid"));

        let manifest = registry.get("browser-uuid").unwrap().clone();
        registry.pin_manifest(manifest);
        assert!(registry.is_registry_station("browser-uuid"));
        assert_eq!(registry.registry_stations().len(), 1);

        registry.unpin_station("browser-uuid");
        assert!(!registry.is_registry_station("browser-uuid"));
        assert!(registry.registry_stations().is_empty());
        assert!(registry.get("browser-uuid").is_some());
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
