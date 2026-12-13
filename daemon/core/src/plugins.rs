//! The plugins the daemon runs, and the community marketplace it installs
//! more from.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};

use api::{ApiError, PluginCatalog, PluginInfo, PluginOrigin, PluginUpdate};
use plugin_host::market::{self, Index, Listing, MarketError};
use tokio::sync::Mutex;

/// `KOPUZ_PLUGIN_INDEX` overrides it; a `file://` index works for testing.
pub const DEFAULT_INDEX_URL: &str =
    "https://raw.githubusercontent.com/Kopuz-org/plugins/main/index.json";

const INDEX_TTL: Duration = Duration::from_secs(10 * 60);

const MAX_INDEX_BYTES: usize = 4 * 1024 * 1024;

/// How often the plugin directory is checked for files dropped in by hand.
const WATCH_INTERVAL: Duration = Duration::from_secs(2);

const MAX_REDIRECTS: usize = 5;

pub struct PluginService {
    index_url: String,
    /// Nothing when it failed to build, since a client without the https-only redirect policy is no substitute.
    http: Option<reqwest::Client>,
    index: Mutex<Option<(Instant, Arc<Index>)>>,
    /// Held while the plugin directory changes, since an install and a
    /// removal of one id share its staging paths. Another daemon sharing the
    /// directory is kept out by [`market::lock`].
    changing: Mutex<()>,
}

impl Default for PluginService {
    fn default() -> Self {
        Self::new(
            std::env::var("KOPUZ_PLUGIN_INDEX").unwrap_or_else(|_| DEFAULT_INDEX_URL.to_string()),
        )
    }
}

fn market_error(error: MarketError) -> ApiError {
    match error {
        MarketError::NotListed(_) => ApiError::not_found(error.to_string()),
        MarketError::Io(_) => ApiError::internal(error.to_string()),
        _ => ApiError::invalid_input(error.to_string()),
    }
}

impl PluginService {
    pub fn new(index_url: String) -> Self {
        let http = utils::http::builder()
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.url().scheme() != "https" {
                    attempt.error("a marketplace redirect left https")
                } else if attempt.previous().len() >= MAX_REDIRECTS {
                    attempt.error("too many redirects")
                } else {
                    attempt.follow()
                }
            }))
            .build()
            .inspect_err(|error| tracing::warn!(%error, "the plugin marketplace is unreachable"))
            .ok();
        Self {
            index_url,
            http,
            index: Mutex::new(None),
            changing: Mutex::new(()),
        }
    }

    async fn fetch(&self, url: &str, limit: usize) -> Result<Vec<u8>, String> {
        if let Some(path) = url.strip_prefix("file://") {
            let bytes = tokio::fs::read(path)
                .await
                .map_err(|error| format!("{path}: {error}"))?;
            return match bytes.len() <= limit {
                true => Ok(bytes),
                false => Err(format!("{url} is too large")),
            };
        }
        let parsed = reqwest::Url::parse(url).map_err(|error| format!("{url}: {error}"))?;
        // A plugin is code: never fetch it over a connection open to tampering.
        if parsed.scheme() != "https" {
            return Err(format!("{url} is not an https address"));
        }
        let http = self
            .http
            .as_ref()
            .ok_or("no client to reach the marketplace with")?;
        let mut response = http
            .get(parsed)
            .send()
            .await
            .map_err(|error| error.without_url().to_string())?;
        if !response.status().is_success() {
            return Err(format!("{url} answered {}", response.status()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| error.without_url().to_string())?
        {
            if body.len() + chunk.len() > limit {
                return Err(format!("{url} is too large"));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    async fn index(&self, refresh: bool) -> Result<Arc<Index>, String> {
        if option_env!("KOPUZ_FDROID") == Some("1") {
            return Ok(Arc::new(Index {
                schema: market::INDEX_SCHEMA,
                plugins: Vec::new(),
            }));
        }
        let mut cached = self.index.lock().await;
        if !refresh
            && let Some((fetched, index)) = cached.as_ref()
            && fetched.elapsed() < INDEX_TTL
        {
            return Ok(Arc::clone(index));
        }
        let bytes = self.fetch(&self.index_url, MAX_INDEX_BYTES).await?;
        let index = Arc::new(Index::parse(&bytes).map_err(|error| error.to_string())?);
        *cached = Some((Instant::now(), Arc::clone(&index)));
        Ok(index)
    }

    pub async fn catalog(&self) -> PluginCatalog {
        let registry = server::plugins::registry();
        let mut plugins = installed();
        let marketplace_error = match self.index(false).await {
            Ok(index) => {
                let official = server::plugins::official_ids();
                for listing in &index.plugins {
                    if official.contains(&listing.id) {
                        continue;
                    }
                    match plugins.iter_mut().find(|info| info.id == listing.id) {
                        Some(info) => {
                            info.available_version = Some(listing.version.clone());
                            let loaded = registry
                                .plugins()
                                .iter()
                                .find(|plugin| plugin.id() == listing.id);
                            // A republished build under the same version is an update too.
                            if loaded.is_some_and(|plugin| differs(plugin, listing)) {
                                info.update = Some(PluginUpdate {
                                    version: listing.version.clone(),
                                    network: listing.network.clone(),
                                    added_hosts: added_grants(info, listing),
                                });
                            }
                            if info.homepage.is_none() {
                                info.homepage = listing.homepage.clone();
                            }
                            if info.author.is_empty() {
                                info.author = listing.author.clone();
                            }
                        }
                        None => plugins.push(listed(listing)),
                    }
                }
                None
            }
            Err(error) => {
                tracing::warn!(%error, url = %self.index_url, "plugin marketplace unreadable");
                Some(error)
            }
        };
        // Files waiting in the plugin directory win over the marketplace: they
        // are what an approval would load.
        // One that waited across a restart has nothing loaded to attach to.
        for waiting in registry.pending() {
            let manifest = waiting.plugin.manifest();
            let update = PluginUpdate {
                version: manifest.version.clone(),
                network: manifest.permissions.network.clone(),
                added_hosts: waiting.added_hosts.clone(),
            };
            match plugins.iter_mut().find(|info| info.id == manifest.id) {
                Some(info) => {
                    if info.installed_version.is_none() {
                        info.system = waiting.plugin.origin() == plugin_host::Origin::Extension;
                    }
                    info.update = Some(update);
                }
                None => plugins.push(PluginInfo {
                    id: manifest.id.clone(),
                    name: manifest.name.clone(),
                    description: manifest.description.clone(),
                    author: String::new(),
                    homepage: None,
                    origin: PluginOrigin::Community,
                    sandboxed: true,
                    system: waiting.plugin.origin() == plugin_host::Origin::Extension,
                    installed_version: None,
                    available_version: Some(manifest.version.clone()),
                    services: manifest
                        .services
                        .iter()
                        .map(|service| service.id.clone())
                        .collect(),
                    network: Vec::new(),
                    update: Some(update),
                    reads_folders: manifest.permissions.reads_folders(),
                    integration: manifest.is_integration(),
                    controls_playback: manifest.permissions.controls_playback(),
                    reads_library: manifest.permissions.reads_library(),
                    reads_audio: manifest.permissions.reads_audio(),
                    keeps_storage: manifest.permissions.keeps_storage(),
                }),
            }
        }
        PluginCatalog {
            plugins,
            marketplace_error,
        }
    }

    /// Install or update `id`, swapping it in while sources keep running.
    /// `network` is what the user agreed to: the hosts and the grants shown
    /// beside the button (see `PluginInfo::consent`). A plugin asking for
    /// anything beyond them is refused.
    pub async fn install(&self, id: &str, network: &[String]) -> Result<PluginInfo, ApiError> {
        let _changing = self.changing.lock().await;
        if server::plugins::registry()
            .pending()
            .iter()
            .any(|waiting| waiting.plugin.id() == id)
        {
            return match server::plugins::approve(id, network).await {
                Some(()) => {
                    tracing::info!(plugin = %id, "plugin update allowed its new hosts");
                    installed()
                        .into_iter()
                        .find(|info| info.id == id)
                        .ok_or_else(|| ApiError::internal("the updated plugin did not load"))
                }
                None => Err(changed_hosts()),
            };
        }
        self.install_listed(id, network).await
    }

    /// Fetch, verify, check the manifest and compile it once before anything
    /// is written.
    async fn install_listed(&self, id: &str, network: &[String]) -> Result<PluginInfo, ApiError> {
        let dir = server::plugins::dir()
            .ok_or_else(|| ApiError::unsupported("this daemon has no plugin directory"))?
            .to_path_buf();
        let index = self
            .index(true)
            .await
            .map_err(|error| ApiError::new(api::ErrorCode::SourceUnreachable, error))?;
        let listing = index.listing(id).map_err(market_error)?;
        market::check_listing(listing, &server::plugins::official_ids()).map_err(market_error)?;
        let registry = server::plugins::registry();
        market::check_services(listing, |service| {
            registry
                .for_service(service)
                .map(|plugin| plugin.id().to_string())
        })
        .map_err(market_error)?;
        // The index is fetched again here, so what it lists now may not be
        // what the user was shown.
        if !plugin_host::listing_grants(listing).is_subset(&plugin_host::host_set(network)) {
            return Err(changed_hosts());
        }

        // Files are for a local test index; one from the internet names downloads.
        if !self.index_url.starts_with("file://")
            && [&listing.manifest.url, &listing.component.url]
                .iter()
                .any(|url| url.starts_with("file://"))
        {
            return Err(ApiError::invalid_input(
                "a marketplace on the internet may not name files on this computer",
            ));
        }

        let fetch_error = |error: String| ApiError::new(api::ErrorCode::SourceUnreachable, error);
        let manifest_bytes = self
            .fetch(&listing.manifest.url, market::MAX_MANIFEST_BYTES)
            .await
            .map_err(fetch_error)?;
        market::verify(&listing.manifest, &manifest_bytes).map_err(market_error)?;
        let component = self
            .fetch(&listing.component.url, market::MAX_COMPONENT_BYTES)
            .await
            .map_err(fetch_error)?;
        market::verify(&listing.component, &component).map_err(market_error)?;

        let manifest_text = String::from_utf8(manifest_bytes)
            .map_err(|_| ApiError::invalid_input("the plugin's manifest is not text"))?;
        let built_in: Vec<&str> = config::MusicService::ALL
            .iter()
            .map(|service| service.id())
            .chain([config::MusicService::Plugin.id(), crate::services::FOLDERS])
            .collect();
        let manifest =
            market::check_manifest(listing, &manifest_text, &built_in).map_err(market_error)?;

        let candidate = plugin_host::Plugin::new(
            manifest,
            plugin_host::Code::Wasm(std::borrow::Cow::Owned(component.clone())),
            plugin_host::Origin::Installed,
        );
        candidate
            .prepare()
            .await
            .map_err(|error| ApiError::invalid_input(error.to_string()))?;

        let id = listing.id.clone();
        // A hand-installed copy of the id under another directory name would
        // otherwise stay on disk and win a later rescan.
        let copies = server::plugins::registry().dirs_of(&id);
        server::plugins::adopt(Arc::new(candidate), move || {
            let _locked = market::lock(&dir)?;
            let target = market::install(&dir, &id, &manifest_text, &component)?;
            for copy in copies.iter().filter(|copy| **copy != target) {
                market::uninstall(&dir, copy)?;
            }
            Ok(target)
        })
        .await
        .map_err(market_error)?;
        tracing::info!(plugin = %listing.id, version = %listing.version, "plugin installed");

        let mut info = installed()
            .into_iter()
            .find(|info| info.id == listing.id)
            .ok_or_else(|| ApiError::internal("the installed plugin did not load"))?;
        info.available_version = Some(listing.version.clone());
        Ok(info)
    }

    pub async fn uninstall(&self, id: &str) -> Result<(), ApiError> {
        let _changing = self.changing.lock().await;
        let registry = server::plugins::registry();
        if registry
            .plugins()
            .iter()
            .any(|plugin| plugin.id() == id && plugin.origin() == plugin_host::Origin::Bundled)
        {
            return Err(ApiError::invalid_input(
                "an official plugin ships with kopuz and cannot be removed",
            ));
        }
        // An update that waited across a restart has files but nothing loaded.
        let copies = registry.dirs_of(id);
        if copies.is_empty() && registry.from_extension(id) {
            return Err(market_error(MarketError::Extension(id.to_string())));
        }
        if copies.is_empty() {
            return Err(ApiError::not_found("no such plugin is installed"));
        }
        let dir = server::plugins::dir()
            .ok_or_else(|| ApiError::unsupported("this daemon has no plugin directory"))?
            .to_path_buf();
        server::plugins::remove(move || {
            let _locked = market::lock(&dir)?;
            copies
                .iter()
                .try_for_each(|copy| market::uninstall(&dir, copy))
        })
        .await
        .map_err(market_error)?;
        tracing::info!(plugin = %id, "plugin removed");
        Ok(())
    }
}

pub(crate) fn installed() -> Vec<PluginInfo> {
    let registry = server::plugins::registry();
    registry
        .plugins()
        .iter()
        .map(|plugin| {
            let manifest = plugin.manifest();
            PluginInfo {
                id: manifest.id.clone(),
                name: manifest.name.clone(),
                description: manifest.description.clone(),
                author: String::new(),
                homepage: None,
                origin: match plugin.origin() {
                    plugin_host::Origin::Bundled => PluginOrigin::Official,
                    plugin_host::Origin::Installed | plugin_host::Origin::Extension => {
                        PluginOrigin::Community
                    }
                },
                sandboxed: !plugin.is_native(),
                system: plugin.origin() == plugin_host::Origin::Extension,
                installed_version: Some(manifest.version.clone()),
                available_version: None,
                services: manifest
                    .services
                    .iter()
                    .map(|service| service.id.clone())
                    .collect(),
                network: manifest.permissions.network.clone(),
                update: None,
                reads_folders: manifest.permissions.reads_folders(),
                integration: manifest.is_integration(),
                controls_playback: manifest.permissions.controls_playback(),
                reads_library: manifest.permissions.reads_library(),
                reads_audio: manifest.permissions.reads_audio(),
                keeps_storage: manifest.permissions.keeps_storage(),
            }
        })
        .collect()
}

/// What a listed update reaches or may do that the installed copy does not.
fn added_grants(installed: &PluginInfo, listing: &plugin_host::market::Listing) -> Vec<String> {
    let mut added = added(&installed.network, &listing.network);
    if listing.playback == plugin_host::manifest::PlaybackAccess::Control
        && !installed.controls_playback
    {
        added.push(plugin_host::PLAYBACK_GRANT.to_string());
    }
    if listing.library == plugin_host::manifest::LibraryAccess::Read && !installed.reads_library {
        added.push(plugin_host::LIBRARY_GRANT.to_string());
    }
    if listing.audio == plugin_host::manifest::AudioAccess::Read && !installed.reads_audio {
        added.push(plugin_host::AUDIO_GRANT.to_string());
    }
    if listing.storage == plugin_host::manifest::StorageAccess::Own && !installed.keeps_storage {
        added.push(plugin_host::STORAGE_GRANT.to_string());
    }
    if listing.folders == plugin_host::manifest::FolderAccess::Read && !installed.reads_folders {
        added.push(plugin_host::FOLDERS_GRANT.to_string());
    }
    added
}

fn added(installed: &[String], update: &[String]) -> Vec<String> {
    let allowed = plugin_host::host_set(installed);
    plugin_host::host_set(update)
        .into_iter()
        .filter(|host| !allowed.contains(host))
        .collect()
}

fn changed_hosts() -> ApiError {
    ApiError::invalid_input(
        "the plugin now asks for different hosts or permissions than the ones shown; review them and try again",
    )
}

/// Size and modification time of each plugin's files, to notice a change
/// without reading or hashing them.
/// Where it can, the inode and change time too: a file replaced by one of the
/// same size whose modification time was kept, as `cp -p` does, still changes
/// them, and reading them costs no more than the size.
type Stamps = Vec<(PathBuf, Option<(u64, SystemTime, u64, i128)>)>;

#[cfg(unix)]
fn identity(meta: &std::fs::Metadata) -> (u64, i128) {
    use std::os::unix::fs::MetadataExt as _;
    (
        meta.ino(),
        i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec()),
    )
}

#[cfg(not(unix))]
fn identity(_meta: &std::fs::Metadata) -> (u64, i128) {
    (0, 0)
}

fn stamps(dir: &Path) -> Stamps {
    plugin_host::plugin_dirs(dir)
        .into_iter()
        .flat_map(|plugin| {
            [plugin_host::MANIFEST_FILE, plugin_host::COMPONENT_FILE].map(|file| plugin.join(file))
        })
        .map(|path| {
            let stamp = std::fs::metadata(&path).ok().and_then(|meta| {
                let (inode, changed) = identity(&meta);
                Some((meta.len(), meta.modified().ok()?, inode, changed))
            });
            (path, stamp)
        })
        .collect()
}

/// Watch the plugin directory and swap in plugins whose files changed,
/// calling `changed` when that loaded or queued anything. Stops once `owner`
/// is dropped.
pub fn watch<T, F, Fut>(owner: Weak<T>, changed: F)
where
    T: Send + Sync + 'static,
    F: Fn(Arc<T>) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send,
{
    let Some(dir) = server::plugins::dir() else {
        return;
    };
    tokio::spawn(async move {
        // Nothing yet, so the first quiet poll rescans whatever it finds, even
        // a directory emptied between boot loading the plugins and now.
        let mut loaded: Option<Stamps> = None;
        let mut last = stamps(dir);
        loop {
            tokio::time::sleep(WATCH_INTERVAL).await;
            if owner.strong_count() == 0 {
                return;
            }
            let Ok(now) = tokio::task::spawn_blocking(move || stamps(dir)).await else {
                continue;
            };
            // Wait for one quiet interval, so files still being copied in are
            // not read half written.
            let settled = now == last;
            last.clone_from(&now);
            if !settled || loaded.as_ref() == Some(&now) {
                continue;
            }
            loaded = Some(now);
            if server::plugins::rescan().await {
                let Some(owner) = owner.upgrade() else {
                    return;
                };
                changed(owner).await;
            }
        }
    });
}

fn listed(listing: &Listing) -> PluginInfo {
    PluginInfo {
        id: listing.id.clone(),
        name: listing.name.clone(),
        description: listing.description.clone(),
        author: listing.author.clone(),
        homepage: listing.homepage.clone(),
        origin: PluginOrigin::Community,
        sandboxed: true,
        system: false,
        installed_version: None,
        available_version: Some(listing.version.clone()),
        services: listing.services.clone(),
        network: listing.network.clone(),
        update: None,
        reads_folders: listing.folders == plugin_host::manifest::FolderAccess::Read,
        integration: listing.integration,
        controls_playback: listing.playback == plugin_host::manifest::PlaybackAccess::Control,
        reads_library: listing.library == plugin_host::manifest::LibraryAccess::Read,
        reads_audio: listing.audio == plugin_host::manifest::AudioAccess::Read,
        keeps_storage: listing.storage == plugin_host::manifest::StorageAccess::Own,
    }
}

/// Versions are free-form, so any other version or component counts; nothing
/// says which of two is newer.
fn differs(plugin: &plugin_host::Plugin, listing: &Listing) -> bool {
    plugin.manifest().version != listing.version
        || plugin
            .digest()
            .is_some_and(|digest| !digest.eq_ignore_ascii_case(listing.component.sha256.trim()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fdroid_skips_the_marketplace_for_browsing_and_installs() {
        let service = PluginService::new("invalid://marketplace".into());
        for refresh in [false, true] {
            let result = service.index(refresh).await;
            if option_env!("KOPUZ_FDROID") == Some("1") {
                assert!(result.unwrap().plugins.is_empty());
            } else {
                assert!(result.is_err());
            }
        }
    }

    #[test]
    fn the_wire_names_the_grants_as_the_registry_records_them() {
        assert_eq!(api::PLAYBACK_GRANT, plugin_host::PLAYBACK_GRANT);
        assert_eq!(api::LIBRARY_GRANT, plugin_host::LIBRARY_GRANT);
        assert_eq!(api::AUDIO_GRANT, plugin_host::AUDIO_GRANT);
        assert_eq!(api::STORAGE_GRANT, plugin_host::STORAGE_GRANT);
        assert_eq!(api::FOLDERS_GRANT, plugin_host::FOLDERS_GRANT);
    }

    #[test]
    fn a_same_sized_replacement_keeping_its_modification_time_is_noticed() {
        let dir = std::env::temp_dir().join(format!("kopuz-stamps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let plugin = dir.join("radio");
        std::fs::create_dir_all(&plugin).unwrap();
        let component = plugin.join(plugin_host::COMPONENT_FILE);
        std::fs::write(plugin.join(plugin_host::MANIFEST_FILE), "id = \"radio\"").unwrap();
        std::fs::write(&component, b"old!").unwrap();
        let modified = std::fs::metadata(&component).unwrap().modified().unwrap();
        let before = stamps(&dir);

        let staged = plugin.join("staged");
        std::fs::write(&staged, b"new!").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&staged)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        std::fs::rename(&staged, &component).unwrap();
        let after = stamps(&dir);
        std::fs::remove_dir_all(&dir).ok();

        assert_ne!(before, after);
    }
}
