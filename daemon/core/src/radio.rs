//! Internet radio registry, search, and pins. The registry is rebuilt when its
//! configuration changes; the session plays stations by id.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use api::{ApiError, ArtworkTarget, ErrorCode, RadioOrigin, RadioStationInfo, RadioStreamInfo};
use radio::manifest::{MetadataSourceDef, SOURCE_STATION_PREFIX, StationManifest, StreamDef};
use radio::registry::StationRegistry;
use tokio::sync::{RwLock, watch};

use crate::config_service::ConfigService;
use crate::library::LibraryService;
use crate::session::SessionHandle;

pub struct RadioService {
    registry: RwLock<StationRegistry>,
    db: db::Db,
    config: Arc<ConfigService>,
    library: Arc<LibraryService>,
    session: SessionHandle,
    /// The last rebuild skipped the registry imports for offline mode.
    imports_held: std::sync::atomic::AtomicBool,
    /// The ids of the active source's stations now in the registry.
    from_source: Mutex<HashSet<String>>,
}

/// Whether `station_id` names one of the active source's own stations.
pub(crate) fn from_source(station_id: &str) -> bool {
    station_id.starts_with(SOURCE_STATION_PREFIX)
}

/// Whether `station_id` may play while `active` is the source: any station
/// but another source's own, whose stream only that source's guard checks.
pub(crate) fn plays_under(station_id: &str, active: &config::Source) -> bool {
    !from_source(station_id) || station_id.starts_with(&owned_prefix(active))
}

/// How a source's own station ids begin, e.g. `server-navidrome:` for the
/// source `navidrome`, so a queued one is still known as that source's.
fn owned_prefix(owner: &config::Source) -> String {
    format!("{SOURCE_STATION_PREFIX}{}:", owner.as_str())
}

/// Not the directory's stream id, which makes a play count a click there.
const SOURCE_STREAM_ID: &str = "live";

/// A source's own station as a playable manifest; its stream URL is any host, like a registry's.
fn source_manifest(
    station: server::source::RadioStation,
    owner: &config::Source,
) -> StationManifest {
    StationManifest {
        schema_version: "1.0".to_string(),
        id: format!("{}{}", owned_prefix(owner), station.id),
        name: station.name.trim().to_string(),
        description: station.homepage.unwrap_or_default(),
        icon: "fa-solid fa-radio".to_string(),
        tags: Vec::new(),
        streams: vec![StreamDef {
            id: SOURCE_STREAM_ID.to_string(),
            name: "Live".to_string(),
            url: station.stream_url,
            codec: None,
            bitrate: None,
            icon: None,
        }],
        metadata: None,
    }
}

/// What one source listed.
struct SourceListing {
    source: config::Source,
    stations: Vec<StationManifest>,
}

/// Replace the source stations `held` in `registry` with `listed`, unless
/// another source became active while it was fetched: the call after the
/// switch lists that one.
fn swap_source_stations(
    registry: &mut StationRegistry,
    held: &mut HashSet<String>,
    listed: SourceListing,
    active: &config::Source,
) {
    if listed.source != *active {
        return;
    }
    let listed = listed.stations;
    for id in held.drain() {
        registry.remove(&id);
    }
    for manifest in listed {
        held.insert(manifest.id.clone());
        registry.insert_manifest(manifest);
    }
}

/// A station's own picture, where its metadata carries one.
fn manifest_artwork(manifest: &StationManifest) -> Option<String> {
    match manifest.metadata.as_ref() {
        Some(MetadataSourceDef::Static(metadata)) => metadata.cover_url.clone(),
        _ => None,
    }
}

/// The wire row. `name` and `description` stay as the registry authored them
/// -- often translation keys -- because only the client knows the locale.
fn station_info(manifest: &StationManifest, pinned: bool, origin: RadioOrigin) -> RadioStationInfo {
    RadioStationInfo {
        artwork: manifest_artwork(manifest)
            .map(|url| crate::artwork::url_ref(ArtworkTarget::Station(manifest.id.clone()), &url)),
        id: manifest.id.clone(),
        name: manifest.name.clone(),
        description: manifest.description.clone(),
        tags: manifest.tags.clone(),
        streams: manifest
            .streams
            .iter()
            .map(|stream| RadioStreamInfo {
                id: stream.id.clone(),
                name: stream.name.clone(),
                icon: stream.icon.clone(),
            })
            .collect(),
        pinned,
        icon: manifest.icon.clone(),
        origin,
    }
}

impl RadioService {
    pub fn new(
        db: db::Db,
        config: Arc<ConfigService>,
        library: Arc<LibraryService>,
        session: SessionHandle,
    ) -> Arc<Self> {
        Arc::new(Self {
            registry: RwLock::new(StationRegistry::new()),
            db,
            config,
            library,
            session,
            imports_held: std::sync::atomic::AtomicBool::new(false),
            from_source: Mutex::default(),
        })
    }

    /// Rebuild the registry from the configured sources. Called at boot and
    /// whenever the registry list or the pins change, so a settings toggle
    /// takes effect without a restart.
    pub async fn reload(&self) -> Result<(), ApiError> {
        let registries = self.config.snapshot().await.integrations.radio_registries;
        let pins =
            self.db.pinned_stations().await.map_err(|error| {
                ApiError::internal(format!("pinned stations unreadable: {error}"))
            })?;
        let mut registry = StationRegistry::new();
        let offline = self.session.offline().offline_mode();
        self.imports_held
            .store(offline, std::sync::atomic::Ordering::SeqCst);
        for entry in registries.iter().filter(|entry| entry.enabled && !offline) {
            if let Err(error) = registry.import_registry(&entry.url).await {
                tracing::warn!(url = %entry.url, %error, "radio registry import failed");
            }
        }
        for json in &pins {
            match serde_json::from_str(json) {
                Ok(manifest) => registry.pin_manifest(manifest),
                Err(error) => tracing::warn!(%error, "pinned radio station is invalid"),
            }
        }
        self.publish(registry).await;
        Ok(())
    }

    /// Rebuild whenever the configured registries change, so a settings toggle
    /// takes effect without a restart. Pins trigger their own reload through `pin`,
    /// so `registry_key` ignores them.
    pub fn watch_config(self: &Arc<Self>, mut config: watch::Receiver<config::Settings>) {
        let service = self.clone();
        let mut events = self.session.subscribe();
        tokio::spawn(async move {
            let mut current = registry_key(&config.borrow());
            loop {
                tokio::select! {
                    changed = config.changed() => {
                        if changed.is_err() {
                            return;
                        }
                        let next = registry_key(&config.borrow());
                        if next == current {
                            continue;
                        }
                        current = next;
                    }
                    event = events.recv() => match event {
                        // The imports offline mode held back are fetched once it ends.
                        Ok(api::ApiEvent::NetworkStatus(status))
                            if !status.offline_mode.is_on()
                                && service.imports_held.load(std::sync::atomic::Ordering::SeqCst) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                        _ => continue,
                    },
                }
                if let Err(error) = service.reload().await {
                    tracing::warn!(%error, "radio registry reload failed");
                }
            }
        });
    }

    /// Share the registry with whatever resolves a stream at play time.
    async fn publish(&self, registry: StationRegistry) {
        let snapshot = Arc::new(registry.clone());
        *self.registry.write().await = registry;
        self.library.set_station_registry(snapshot);
        self.session.invalidate(api::Table::Stations);
    }

    pub async fn stations(&self) -> Vec<RadioStationInfo> {
        self.adopt_source_stations().await;
        let registry = self.registry.read().await;
        let from_source = self
            .from_source
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        registry
            .all_stations()
            .into_iter()
            .map(|station| match from_source.contains(&station.id) {
                true => station_info(station, false, RadioOrigin::Source),
                false => {
                    let pinned = registry.is_registry_station(&station.id);
                    station_info(station, pinned, RadioOrigin::Registry)
                }
            })
            .collect()
    }

    /// What the active source lists; a source without stations, one offline or one failing lists none.
    async fn source_stations(&self) -> SourceListing {
        let sources = self.session.sources();
        let mut listing = SourceListing {
            source: sources.active.clone(),
            stations: Vec::new(),
        };
        if self.library.offline_reads() {
            return listing;
        }
        let source = server::source::active(self.db.clone(), &sources);
        if !source.capabilities().radio_stations {
            return listing;
        }
        match source.fetch_radio_stations().await {
            Ok(stations) => {
                listing.stations = stations
                    .into_iter()
                    .map(|station| source_manifest(station, &listing.source))
                    .collect();
            }
            Err(error) => tracing::warn!(%error, "the source's radio stations are unavailable"),
        }
        listing
    }

    /// Swap the registry's source stations for the active source's now, so playing one by id works.
    async fn adopt_source_stations(&self) {
        let listed = self.source_stations().await;
        let mut registry = self.registry.write().await;
        let mut held = self
            .from_source
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        swap_source_stations(
            &mut registry,
            &mut held,
            listed,
            &self.session.sources().active,
        );
        drop(held);
        self.library
            .set_station_registry(Arc::new(registry.clone()));
    }

    /// The station's icon URL, for the artwork service to proxy.
    pub async fn artwork_url(&self, id: &str) -> Option<String> {
        self.registry
            .read()
            .await
            .get(id)
            .and_then(manifest_artwork)
    }

    /// Search the public directory. Hits join the live registry before they
    /// are returned, so playing one by id immediately afterwards works.
    pub async fn search(&self, query: &str, limit: u32) -> Result<Vec<RadioStationInfo>, ApiError> {
        let stations = if query.trim().is_empty() {
            radio::browser::top_stations(limit).await
        } else {
            radio::browser::search(query, limit).await
        }
        .map_err(|error| ApiError::new(ErrorCode::SourceUnreachable, error.to_string()))?;

        let mut registry = self.registry.write().await;
        let mut found = Vec::with_capacity(stations.len());
        for station in stations {
            let manifest = radio::browser::to_manifest(&station);
            let known = registry.get(&manifest.id).is_some();
            let pinned = registry.is_registry_station(&manifest.id);
            found.push(station_info(&manifest, pinned, RadioOrigin::Registry));

            if !known {
                registry.insert_manifest(manifest);
            }
        }
        let snapshot = Arc::new(registry.clone());
        drop(registry);
        self.library.set_station_registry(snapshot);
        Ok(found)
    }

    /// Import a registry into a throwaway of its own, so a client can tell a
    /// user their URL is wrong before it writes it into the config that this
    /// service rebuilds from.
    pub async fn validate_registry(&self, url: &str) -> Result<u32, ApiError> {
        let mut registry = StationRegistry::new();
        registry
            .import_registry(url)
            .await
            .map_err(|error| ApiError::invalid_input(error.to_string()))?;
        Ok(registry.all_stations().len() as u32)
    }

    /// Pin a station, keeping its manifest so it survives a registry that stops listing it.
    pub async fn pin(&self, id: &str, pinned: bool) -> Result<(), ApiError> {
        let manifest = self
            .registry
            .read()
            .await
            .get(id)
            .cloned()
            .ok_or_else(|| ApiError::not_found("no such radio station"))?;
        manifest
            .validate()
            .map_err(|error| ApiError::invalid_input(error.to_string()))?;
        let json = serde_json::to_string(&manifest)
            .map_err(|error| ApiError::internal(error.to_string()))?;

        self.db
            .set_pinned_station(&manifest.id, pinned.then_some(json.as_str()))
            .await
            .map_err(|error| ApiError::internal(format!("station pin failed: {error}")))?;
        self.reload().await?;
        if !pinned {
            let mut registry = self.registry.write().await;
            registry.insert_manifest(manifest);
            let snapshot = Arc::new(registry.clone());
            drop(registry);
            self.library.set_station_registry(snapshot);
            self.session.invalidate(api::Table::Stations);
        }
        Ok(())
    }
}

/// What the registry is built from: the enabled registry URLs, in order.
fn registry_key(config: &config::Settings) -> String {
    config
        .integrations
        .radio_registries
        .iter()
        .filter(|entry| entry.enabled)
        .map(|entry| entry.url.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(source: &config::Source, id: &str) -> SourceListing {
        SourceListing {
            source: source.clone(),
            stations: vec![source_manifest(
                server::source::RadioStation {
                    id: id.into(),
                    name: id.into(),
                    stream_url: format!("http://radio.test/{id}"),
                    homepage: None,
                    cover_art: None,
                },
                source,
            )],
        }
    }

    #[test]
    fn another_sources_station_does_not_play_under_the_active_one() {
        let old = config::Source::Server("old".into());
        let new = config::Source::Server("new".into());
        let station = listing(&old, "jazz").stations.remove(0).id;

        assert!(plays_under(&station, &old), "{station}");
        assert!(!plays_under(&station, &new), "{station}");
        assert!(plays_under("somafm-groovesalad", &new));
    }

    #[test]
    fn a_listing_fetched_before_a_source_switch_is_not_adopted() {
        let old = config::Source::Server("old".into());
        let new = config::Source::Server("new".into());
        let mut registry = StationRegistry::new();
        let mut held = HashSet::new();

        // The switch's own call lands first; the old source's slower answer after it.
        swap_source_stations(&mut registry, &mut held, listing(&new, "n-1"), &new);
        swap_source_stations(&mut registry, &mut held, listing(&old, "o-1"), &new);

        let id = |raw: &str| format!("{}{raw}", owned_prefix(&new));
        assert!(registry.get(&id("n-1")).is_some(), "{held:?}");
        assert!(
            registry
                .get(&format!("{}o-1", owned_prefix(&old)))
                .is_none(),
            "{held:?}"
        );
    }

    #[test]
    fn a_source_station_plays_from_its_own_stream_under_its_own_id() {
        let manifest = source_manifest(
            server::source::RadioStation {
                id: "r-1".into(),
                name: " Jazz FM ".into(),
                stream_url: "http://radio.test/jazz".into(),
                homepage: Some("http://radio.test".into()),
                cover_art: None,
            },
            &config::Source::Server("nd".into()),
        );

        assert_eq!(manifest.id, "server-nd:r-1");
        assert_eq!(manifest.name, "Jazz FM");
        assert_eq!(manifest.streams.len(), 1);
        assert_eq!(manifest.streams[0].url, "http://radio.test/jazz");
        assert_ne!(manifest.streams[0].id, radio::browser::BROWSER_STREAM_ID);
    }

    #[test]
    fn a_removed_source_station_is_no_longer_listed_or_playable() {
        let mut registry = StationRegistry::new();
        let manifest = source_manifest(
            server::source::RadioStation {
                id: "r-1".into(),
                name: "Jazz FM".into(),
                stream_url: "http://radio.test/jazz".into(),
                homepage: None,
                cover_art: None,
            },
            &config::Source::Server("nd".into()),
        );
        let id = manifest.id.clone();
        registry.insert_manifest(manifest);
        assert!(registry.get(&id).is_some());

        registry.remove(&id);
        assert!(registry.get(&id).is_none());
        assert!(registry.all_stations().is_empty());
    }
}
