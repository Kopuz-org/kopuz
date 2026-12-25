//! Internet radio registry, search, and pins. The registry is rebuilt when its
//! configuration changes; the session plays stations by id.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use api::{ApiError, ArtworkTarget, ErrorCode, RadioOrigin, RadioStationInfo, RadioStreamInfo};
use radio::manifest::{MetadataSourceDef, SOURCE_STATION_PREFIX, StationManifest, StreamDef};
use radio::registry::StationRegistry;
use tokio::sync::{RwLock, watch};

use crate::config_service::ConfigService;
use crate::library::LibraryService;
use crate::session::SessionHandle;

/// Re-query the active source's station list periodically so server-side
/// additions, removals, or stream URL edits appear without a restart.
const SOURCE_STATIONS_TTL: Duration = Duration::from_secs(60);

/// Connection fields of the active server that affect its station listing.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ActiveServerKey {
    service: config::MusicService,
    service_id: String,
    url: String,
    user_id: Option<String>,
    access_token: Option<String>,
    account: Option<String>,
    folders: Vec<String>,
}

/// Fingerprint of the active source and its backend connection config so
/// in-place edits (e.g. changing a server URL or credentials) invalidate cached
/// stations.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ActiveSourceKey {
    source: config::Source,
    server: Option<ActiveServerKey>,
}

impl ActiveSourceKey {
    fn from_sources(sources: &server::sources::Sources) -> Self {
        let folders = sources
            .active
            .server_id()
            .map(|id| sources.folders_for(id))
            .unwrap_or_default();
        let server = sources.server.as_ref().map(|server| ActiveServerKey {
            service: server.service,
            service_id: server.service_id().to_string(),
            url: server.url.clone(),
            user_id: server.user_id.clone(),
            access_token: server.access_token.clone(),
            account: server.account.clone(),
            folders,
        });
        Self {
            source: sources.active.clone(),
            server,
        }
    }
}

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
    /// Station ids pinned in the database, tracked separately from curated
    /// registry membership so unpinning never corrupts `runtime_ids`.
    db_pinned: Mutex<HashSet<String>>,
    /// Which `(active_source_config, offline_reads, fetched_at)` the cached
    /// source stations reflect, so `stations()` avoids hitting the network on
    /// every read while still expiring periodically.
    source_cache_key: Mutex<Option<(ActiveSourceKey, bool, Instant)>>,
    /// Serializes source-station check/fetch/adopt so concurrent reads cannot
    /// race a failed listing over a newer successful one.
    source_fetch_lock: tokio::sync::Mutex<()>,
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
    source_key: ActiveSourceKey,
    offline: bool,
    stations: Vec<StationManifest>,
    /// False when fetching failed transiently, so the next `stations()` retries.
    cacheable: bool,
}

/// Replace the source stations `held` in `registry` with `listed`, unless
/// another source (or updated backend config) became active while it was
/// fetched: the call after the switch lists that one.
fn swap_source_stations(
    registry: &mut StationRegistry,
    held: &mut HashSet<String>,
    listed: SourceListing,
    active: &ActiveSourceKey,
) -> bool {
    if listed.source_key != *active {
        return false;
    }
    let cacheable = listed.cacheable;
    let listed = listed.stations;
    for id in held.drain() {
        registry.remove(&id);
    }
    for manifest in listed {
        held.insert(manifest.id.clone());
        registry.insert_manifest(manifest);
    }
    cacheable
}

/// Preserve runtime search results and active-source stations across a
/// registry rebuild so `reload()` / `pin()` never wipes them or desyncs
/// `from_source`. When `keep_source_stations` is false (e.g. after an in-place
/// server URL edit invalidated the cached listing), stale source stations are
/// dropped so fresh plays never reuse an obsolete stream URL.
fn preserve_runtime_stations(
    previous: &StationRegistry,
    next: &mut StationRegistry,
    from_source_ids: &mut HashSet<String>,
    active: &config::Source,
    keep_source_stations: bool,
) {
    if !keep_source_stations {
        from_source_ids.clear();
    } else {
        from_source_ids.retain(|id| plays_under(id, active));
    }
    for station in previous.all_stations() {
        if previous.is_registry_station(&station.id) {
            continue;
        }
        if next.get(&station.id).is_some() {
            from_source_ids.remove(&station.id);
            continue;
        }
        if from_source(&station.id) && (!keep_source_stations || !plays_under(&station.id, active))
        {
            continue;
        }
        next.insert_manifest(station.clone());
    }
    from_source_ids.retain(|id| next.get(id).is_some());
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
            db_pinned: Mutex::default(),
            source_cache_key: Mutex::default(),
            source_fetch_lock: tokio::sync::Mutex::new(()),
        })
    }

    /// Rebuild the registry from the configured sources. Called at boot and
    /// whenever the registry list or the pins change, so a settings toggle
    /// takes effect without a restart. Preserves runtime search results and
    /// active-source stations across rebuilds.
    pub async fn reload(&self) -> Result<(), ApiError> {
        let registries = self.config.snapshot().await.integrations.radio_registries;
        let pins =
            self.db.pinned_stations().await.map_err(|error| {
                ApiError::internal(format!("pinned stations unreadable: {error}"))
            })?;
        let mut registry = StationRegistry::new();
        let mut new_db_pinned = HashSet::new();
        let offline = self.session.offline().offline_mode();
        self.imports_held
            .store(offline, std::sync::atomic::Ordering::SeqCst);
        for entry in registries.iter().filter(|entry| entry.enabled && !offline) {
            if let Err(error) = registry.import_registry(&entry.url).await {
                tracing::warn!(url = %entry.url, %error, "radio registry import failed");
            }
        }
        for json in &pins {
            match serde_json::from_str::<StationManifest>(json) {
                Ok(manifest) => {
                    new_db_pinned.insert(manifest.id.clone());
                    registry.pin_manifest(manifest);
                }
                Err(error) => tracing::warn!(%error, "pinned radio station is invalid"),
            }
        }
        self.publish_reloaded(registry, new_db_pinned).await;
        // Clear the source-stations cache so an explicit reload also refreshes
        // server-provided stations on the next read.
        *self
            .source_cache_key
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        Ok(())
    }

    /// Rebuild whenever the configured registries change, so a settings toggle
    /// takes effect without a restart. Also invalidates cached source stations
    /// when the active source changes.
    pub fn watch_config(self: &Arc<Self>, mut config: watch::Receiver<config::Settings>) {
        let service = self.clone();
        let mut events = self.session.subscribe();
        let mut sources = self.session.sources_watch();
        let mut sources_open = true;
        tokio::spawn(async move {
            let mut current = registry_key(&config.borrow());
            let mut current_source = ActiveSourceKey::from_sources(&sources.borrow());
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
                    changed = sources.changed(), if sources_open => {
                        if changed.is_err() {
                            sources_open = false;
                            continue;
                        }
                        let next_source = ActiveSourceKey::from_sources(&sources.borrow());
                        if next_source != current_source {
                            current_source = next_source;
                            *service
                                .source_cache_key
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner) = None;
                            // Drop stale source-station manifests immediately so
                            // an in-place URL/config edit cannot leave old URLs
                            // playable in the live registry.
                            let mut registry = service.registry.write().await;
                            let mut held = service
                                .from_source
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner);
                            for id in held.drain() {
                                registry.remove(&id);
                            }
                            drop(held);
                            let snapshot = Arc::new(registry.clone());
                            drop(registry);
                            service.library.set_station_registry(snapshot);
                            service.session.invalidate(api::Table::Stations);
                        }
                        continue;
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

    /// Share the rebuilt registry with whatever resolves a stream at play time,
    /// preserving any runtime search results and active-source stations.
    async fn publish_reloaded(
        &self,
        mut registry: StationRegistry,
        new_db_pinned: HashSet<String>,
    ) {
        let sources = self.session.sources();
        let active = sources.active.clone();
        let active_key = ActiveSourceKey::from_sources(&sources);
        let keep_source_stations = self
            .source_cache_key
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|(key, _, _)| *key == active_key);
        let snapshot = {
            let mut guard = self.registry.write().await;
            let mut held = self
                .from_source
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            preserve_runtime_stations(
                &guard,
                &mut registry,
                &mut held,
                &active,
                keep_source_stations,
            );
            drop(held);
            *self
                .db_pinned
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = new_db_pinned;
            let snapshot = Arc::new(registry.clone());
            *guard = registry;
            snapshot
        };
        self.library.set_station_registry(snapshot);
        self.session.invalidate(api::Table::Stations);
    }

    pub async fn stations(&self) -> Vec<RadioStationInfo> {
        self.adopt_source_stations_if_needed().await;
        let registry = self.registry.read().await;
        let from_source = self
            .from_source
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let db_pinned = self
            .db_pinned
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        registry
            .all_stations()
            .into_iter()
            .map(|station| match from_source.contains(&station.id) {
                true => station_info(station, false, RadioOrigin::Source),
                false => {
                    let pinned = db_pinned.contains(&station.id)
                        || registry.is_registry_station(&station.id);
                    station_info(station, pinned, RadioOrigin::Registry)
                }
            })
            .collect()
    }

    /// What the active source lists; a source without stations, one offline or one failing lists none.
    async fn source_stations(&self) -> SourceListing {
        let sources = self.session.sources();
        let source_key = ActiveSourceKey::from_sources(&sources);
        let offline = self.library.offline_reads();
        let mut listing = SourceListing {
            source: sources.active.clone(),
            source_key,
            offline,
            stations: Vec::new(),
            cacheable: true,
        };
        if offline {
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
            Err(error) => {
                listing.cacheable = false;
                tracing::warn!(%error, "the source's radio stations are unavailable");
            }
        }
        listing
    }

    /// Fetch and adopt the active source's stations only when the active source
    /// config, offline state, or TTL expired since the last successful fetch.
    async fn adopt_source_stations_if_needed(&self) {
        let _fetch_guard = self.source_fetch_lock.lock().await;
        let desired_key = (
            ActiveSourceKey::from_sources(&self.session.sources()),
            self.library.offline_reads(),
        );
        {
            let cached = self
                .source_cache_key
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some((key, offline, fetched_at)) = cached.as_ref()
                && *key == desired_key.0
                && *offline == desired_key.1
                && fetched_at.elapsed() < SOURCE_STATIONS_TTL
            {
                return;
            }
        }
        let listed = self.source_stations().await;
        let listed_key = listed.source_key.clone();
        let listed_offline = listed.offline;
        let mut registry = self.registry.write().await;
        let mut held = self
            .from_source
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let active_key = ActiveSourceKey::from_sources(&self.session.sources());
        let active_offline = self.library.offline_reads();
        let cacheable = swap_source_stations(&mut registry, &mut held, listed, &active_key);
        drop(held);
        let mut cache_slot = self
            .source_cache_key
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if cacheable
            && listed_key == desired_key.0
            && listed_offline == desired_key.1
            && active_key == desired_key.0
            && active_offline == desired_key.1
        {
            *cache_slot = Some((desired_key.0, desired_key.1, Instant::now()));
        } else {
            *cache_slot = None;
        }
        drop(cache_slot);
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
        let db_pinned = self
            .db_pinned
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut found = Vec::with_capacity(stations.len());
        for station in stations {
            let manifest = radio::browser::to_manifest(&station);
            let known = registry.get(&manifest.id).is_some();
            let pinned =
                db_pinned.contains(&manifest.id) || registry.is_registry_station(&manifest.id);
            found.push(station_info(&manifest, pinned, RadioOrigin::Registry));

            if !known {
                registry.insert_manifest(manifest);
            }
        }
        drop(db_pinned);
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
        let manifest = self.registry.read().await.get(id).cloned();
        if pinned {
            let manifest = manifest.ok_or_else(|| ApiError::not_found("no such radio station"))?;
            manifest
                .validate()
                .map_err(|error| ApiError::invalid_input(error.to_string()))?;
            let json = serde_json::to_string(&manifest)
                .map_err(|error| ApiError::internal(error.to_string()))?;

            self.db
                .set_pinned_station(&manifest.id, Some(json.as_str()))
                .await
                .map_err(|error| ApiError::internal(format!("station pin failed: {error}")))?;
            self.reload().await?;
            return Ok(());
        }

        // Always allow removing an existing pin even if its saved manifest
        // predates stricter URL validation rules (e.g. a legacy `wss://` stream).
        let is_pinned = self
            .db_pinned
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(id);
        if manifest.is_none() && !is_pinned {
            return Err(ApiError::not_found("no such radio station"));
        }

        self.db
            .set_pinned_station(id, None)
            .await
            .map_err(|error| ApiError::internal(format!("station pin failed: {error}")))?;
        self.reload().await?;
        if let Some(manifest) = manifest {
            let mut registry = self.registry.write().await;
            // Only keep the unpinned manifest as a runtime insert when no curated
            // registry still provides it; otherwise we would corrupt curated membership.
            if registry.get(&manifest.id).is_none() {
                registry.insert_manifest(manifest);
                let snapshot = Arc::new(registry.clone());
                drop(registry);
                self.library.set_station_registry(snapshot);
                self.session.invalidate(api::Table::Stations);
            }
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

    fn key(source: &config::Source, url: &str) -> ActiveSourceKey {
        ActiveSourceKey {
            source: source.clone(),
            server: Some(ActiveServerKey {
                service: config::MusicService::Subsonic,
                service_id: "subsonic".to_string(),
                url: url.to_string(),
                user_id: None,
                access_token: None,
                account: None,
                folders: Vec::new(),
            }),
        }
    }

    fn listing(source: &config::Source, id: &str) -> SourceListing {
        listing_for(source, "http://radio.test", id)
    }

    fn listing_for(source: &config::Source, url: &str, id: &str) -> SourceListing {
        SourceListing {
            source: source.clone(),
            source_key: key(source, url),
            offline: false,
            stations: vec![source_manifest(
                server::source::RadioStation {
                    id: id.into(),
                    name: id.into(),
                    stream_url: format!("{url}/{id}"),
                    homepage: None,
                },
                source,
            )],
            cacheable: true,
        }
    }

    fn dummy_manifest(id: &str) -> StationManifest {
        StationManifest {
            schema_version: "1.0".into(),
            id: id.into(),
            name: id.into(),
            description: "desc".into(),
            icon: "fa-solid fa-radio".into(),
            tags: Vec::new(),
            streams: vec![StreamDef {
                id: "main".into(),
                name: "Live".into(),
                url: "https://radio.test/stream".into(),
                codec: None,
                bitrate: None,
                icon: None,
            }],
            metadata: None,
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
        assert!(swap_source_stations(
            &mut registry,
            &mut held,
            listing(&new, "n-1"),
            &key(&new, "http://radio.test")
        ));
        assert!(!swap_source_stations(
            &mut registry,
            &mut held,
            listing(&old, "o-1"),
            &key(&new, "http://radio.test")
        ));
        // An in-place URL edit on the same source ID rejects listings from the old URL.
        assert!(!swap_source_stations(
            &mut registry,
            &mut held,
            listing_for(&new, "http://old.radio.test", "stale-1"),
            &key(&new, "http://radio.test")
        ));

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
    fn preserve_runtime_stations_keeps_search_and_active_source_and_drops_stale_source() {
        let active = config::Source::Server("nd".into());
        let stale = config::Source::Server("old".into());
        let mut previous = StationRegistry::new();
        let mut held = HashSet::new();

        // Curated station, runtime search station, active source station, and stale source station.
        previous.pin_manifest(dummy_manifest("curated"));
        previous.insert_manifest(dummy_manifest("browser-hit"));
        swap_source_stations(
            &mut previous,
            &mut held,
            listing(&active, "live"),
            &key(&active, "http://radio.test"),
        );
        let stale_manifest = listing(&stale, "gone").stations.remove(0);
        held.insert(stale_manifest.id.clone());
        previous.insert_manifest(stale_manifest);

        let mut next = StationRegistry::new();
        next.pin_manifest(dummy_manifest("curated"));
        preserve_runtime_stations(&previous, &mut next, &mut held, &active, true);

        assert!(next.is_registry_station("curated"));
        assert!(next.get("browser-hit").is_some());
        assert!(!next.is_registry_station("browser-hit"));
        let active_id = format!("{}live", owned_prefix(&active));
        assert!(next.get(&active_id).is_some());
        assert!(held.contains(&active_id));
        let stale_id = format!("{}gone", owned_prefix(&stale));
        assert!(next.get(&stale_id).is_none());
        assert!(!held.contains(&stale_id));

        // When keep_source_stations is false (config edited in place), source stations are dropped.
        let mut after_edit = StationRegistry::new();
        after_edit.pin_manifest(dummy_manifest("curated"));
        preserve_runtime_stations(&previous, &mut after_edit, &mut held, &active, false);
        assert!(after_edit.get("browser-hit").is_some());
        assert!(after_edit.get(&active_id).is_none());
        assert!(held.is_empty());
    }

    #[test]
    fn a_source_station_plays_from_its_own_stream_under_its_own_id() {
        let manifest = source_manifest(
            server::source::RadioStation {
                id: "r-1".into(),
                name: " Jazz FM ".into(),
                stream_url: "http://radio.test/jazz".into(),
                homepage: Some("http://radio.test".into()),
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
