//! Every loaded plugin, and which one serves each service. A registry is
//! never changed in place: a reload builds the next one, reusing every plugin
//! whose files did not change, so a holder of the old one keeps a whole view.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::manifest::Manifest;
use crate::plugin::{Code, Origin, Plugin};

pub const MANIFEST_FILE: &str = "kopuz-plugin.toml";
pub const COMPONENT_FILE: &str = "plugin.wasm";
/// The hosts agreed to for each installed plugin, kept in the plugin
/// directory so an update waiting for its hosts still waits after a restart.
pub const APPROVED_FILE: &str = ".approved-hosts.toml";

type Approved = BTreeMap<String, BTreeSet<String>>;

/// Recorded with a plugin's agreed hosts when it may steer playback, so an
/// update that newly asks to waits for approval like one reaching a new host.
/// The `$` keeps it apart from any host name.
pub const PLAYBACK_GRANT: &str = "$playback:control";
/// The same for reading the library.
pub const LIBRARY_GRANT: &str = "$library:read";
/// The same for reading decoded audio.
pub const AUDIO_GRANT: &str = "$audio:read";
/// The same for keeping a store of its own.
pub const STORAGE_GRANT: &str = "$storage:own";
/// The same for reading user-chosen folders.
pub const FOLDERS_GRANT: &str = "$folders:read";

fn grant_set(
    network: &[String],
    playback: bool,
    library: bool,
    audio: bool,
    storage: bool,
    folders: bool,
) -> BTreeSet<String> {
    let mut agreed = host_set(network);
    for (wanted, grant) in [
        (playback, PLAYBACK_GRANT),
        (library, LIBRARY_GRANT),
        (audio, AUDIO_GRANT),
        (storage, STORAGE_GRANT),
        (folders, FOLDERS_GRANT),
    ] {
        if wanted {
            agreed.insert(grant.to_string());
        }
    }
    agreed
}

/// Everything installing `manifest` agrees to: the hosts it reaches, and the
/// grants beyond them it asks for.
pub fn grants(manifest: &Manifest) -> BTreeSet<String> {
    let permissions = &manifest.permissions;
    grant_set(
        &permissions.network,
        permissions.playback == crate::manifest::PlaybackAccess::Control,
        permissions.library == crate::manifest::LibraryAccess::Read,
        permissions.reads_audio(),
        permissions.keeps_storage(),
        permissions.reads_folders(),
    )
}

/// The same for what a marketplace listing shows before install, which the
/// manifest it points to must then match.
pub fn listing_grants(listing: &crate::market::Listing) -> BTreeSet<String> {
    grant_set(
        &listing.network,
        listing.playback == crate::manifest::PlaybackAccess::Control,
        listing.library == crate::manifest::LibraryAccess::Read,
        listing.audio == crate::manifest::AudioAccess::Read,
        listing.storage == crate::manifest::StorageAccess::Own,
        listing.folders == crate::manifest::FolderAccess::Read,
    )
}

/// A plugin shipped inside kopuz: a component, or none for a native plugin.
#[derive(Debug, Clone, Copy)]
pub struct Bundled {
    pub manifest: &'static str,
    pub wasm: Option<&'static [u8]>,
}

/// New files for a loaded plugin that reach hosts the loaded version may not.
/// They are compiled and held, and the loaded version keeps serving, until
/// someone agrees to the hosts.
#[derive(Debug, Clone)]
pub struct Pending {
    pub plugin: Arc<Plugin>,
    /// What it reaches that the loaded version does not.
    pub added_hosts: Vec<String>,
    dir: PathBuf,
}

/// The plugins Flatpak extensions provide. Read once at load, since Flatpak
/// mounts an extension only when the app starts.
#[derive(Debug, Default, Clone)]
struct Extensions {
    plugins: Vec<(PathBuf, Arc<Plugin>)>,
    unreadable: bool,
}

#[derive(Debug, Default, Clone)]
pub struct Registry {
    plugins: Vec<Arc<Plugin>>,
    by_service: HashMap<String, Arc<Plugin>>,
    bundled: Vec<Arc<Plugin>>,
    extensions: Extensions,
    /// Each installed plugin and the directory it was read from, in load order.
    installed: Vec<(PathBuf, Arc<Plugin>)>,
    pending: Vec<Pending>,
    approved: Approved,
    /// A plugin directory failed to read, so any recorded id may be its.
    unreadable: bool,
}

enum Reread {
    Load(Arc<Plugin>),
    /// Keep what the directory had loaded, for this reason.
    Keep(String),
    Wait(Pending),
}

impl Registry {
    /// The bundled plugins, then each plugin in the read-only `extensions`
    /// directories (a Flatpak extension's, a system package's), in order,
    /// then each plugin installed under `dir`. A later layer's
    /// plugin with an earlier one's id replaces it, which is how a fix or a
    /// fork of an official plugin is tried without rebuilding kopuz. A plugin
    /// is compiled first, so one that does not compile never displaces the
    /// plugin it would replace. One that reaches hosts beyond those agreed to
    /// for its id waits in [`Self::pending`], as on a reload; one with no
    /// record is taken as agreed, as before records.
    pub async fn load(bundled: &[Bundled], dir: Option<&Path>, extensions: &[PathBuf]) -> Self {
        let approved = dir.map(read_approved).unwrap_or_default();
        let mut provided = Extensions::default();
        let mut roots = Vec::new();
        for root in extensions {
            match read_plugin_dirs(root) {
                Ok(paths) => roots.extend(paths),
                Err(_) => provided.unreadable = true,
            }
        }
        for path in roots {
            match compile(&path, Origin::Extension).await {
                Ok(plugin) => provided.plugins.push((path, Arc::new(plugin))),
                Err(error) => {
                    provided.unreadable = true;
                    tracing::warn!(plugin = %path.display(), %error, "plugin not loaded");
                }
            }
        }
        let mut installed = Vec::new();
        let mut pending = Vec::new();
        let mut unreadable = false;
        let paths = match dir.map(read_plugin_dirs).transpose() {
            Ok(paths) => paths.unwrap_or_default(),
            Err(_) => {
                unreadable = true;
                Vec::new()
            }
        };
        for path in paths {
            match compile(&path, Origin::Installed).await {
                Ok(plugin) => {
                    let plugin = Arc::new(plugin);
                    let added_hosts = approved
                        .get(plugin.id())
                        .map(|agreed| added_hosts(agreed, &plugin))
                        .unwrap_or_default();
                    if added_hosts.is_empty() {
                        installed.push((path, plugin));
                    } else {
                        tracing::warn!(
                            plugin = %plugin.id(),
                            hosts = ?added_hosts,
                            "a plugin reaches hosts not yet allowed and waits"
                        );
                        pending.push(Pending {
                            plugin,
                            added_hosts,
                            dir: path,
                        });
                    }
                }
                Err(error) => {
                    unreadable = true;
                    tracing::warn!(plugin = %path.display(), %error, "plugin not loaded");
                }
            }
        }
        Self::assemble(
            Self::parse_bundled(bundled),
            provided,
            installed,
            pending,
            &approved,
            unreadable,
        )
    }

    /// Only the bundled plugins, for a process that names no plugin directory.
    pub fn bundled(bundled: &[Bundled]) -> Self {
        Self::assemble(
            Self::parse_bundled(bundled),
            Extensions::default(),
            Vec::new(),
            Vec::new(),
            &Approved::new(),
            false,
        )
    }

    fn parse_bundled(bundled: &[Bundled]) -> Vec<Arc<Plugin>> {
        bundled
            .iter()
            .filter_map(|plugin| {
                let code = match plugin.wasm {
                    Some(wasm) => Code::Wasm(Cow::Borrowed(wasm)),
                    None => Code::Native,
                };
                match Manifest::parse(plugin.manifest) {
                    Ok(manifest) => Some(Arc::new(Plugin::new(manifest, code, Origin::Bundled))),
                    Err(error) => {
                        tracing::error!(%error, "a bundled plugin's manifest is invalid");
                        None
                    }
                }
            })
            .collect()
    }

    /// `pending` holds only installed copies; which extension plugins serve
    /// or wait is worked out here from `approved`, so it follows every change
    /// to the installed layer above them.
    fn assemble(
        bundled: Vec<Arc<Plugin>>,
        extensions: Extensions,
        installed: Vec<(PathBuf, Arc<Plugin>)>,
        mut pending: Vec<Pending>,
        approved: &Approved,
        unreadable: bool,
    ) -> Self {
        let mut serving_extensions = Vec::new();
        for (dir, plugin) in &extensions.plugins {
            if installed.iter().any(|(_, other)| other.id() == plugin.id()) {
                continue;
            }
            let added_hosts = approved
                .get(plugin.id())
                .map(|agreed| added_hosts(agreed, plugin))
                .unwrap_or_default();
            if added_hosts.is_empty() {
                // A lower root's copy waiting on its hosts is no update to
                // this one, which outranks it.
                pending.retain(|waiting| {
                    waiting.plugin.id() != plugin.id()
                        || waiting.plugin.origin() != Origin::Extension
                });
                serving_extensions.push(Arc::clone(plugin));
                continue;
            }
            let waiting = Pending {
                plugin: Arc::clone(plugin),
                added_hosts,
                dir: dir.clone(),
            };
            match pending
                .iter_mut()
                .find(|other| other.plugin.id() == plugin.id())
            {
                None => pending.push(waiting),
                Some(other) if other.plugin.origin() == Origin::Extension => *other = waiting,
                Some(_) => {}
            }
        }
        // A record is dropped only once no directory can hold its plugin: a
        // waiting plugin keeps it, and while a directory fails to read every
        // record stays, since which plugin it holds is unknown.
        let keep_all = unreadable || extensions.unreadable;
        let agreed: Approved = approved
            .iter()
            .filter(|(id, _)| keep_all || pending.iter().any(|waiting| waiting.plugin.id() == *id))
            .map(|(id, hosts)| (id.clone(), hosts.clone()))
            .collect();
        let mut registry = Self {
            bundled: bundled.clone(),
            extensions,
            installed: installed.clone(),
            pending,
            approved: agreed,
            unreadable,
            ..Self::default()
        };
        for plugin in bundled.into_iter().chain(serving_extensions) {
            registry.add(plugin);
        }
        for (_, plugin) in installed {
            registry.add(plugin);
        }
        // Bundled ones too, so an override reaching more waits after a restart.
        for plugin in &registry.plugins {
            registry
                .approved
                .insert(plugin.id().to_string(), grants(plugin.manifest()));
        }
        registry
    }

    fn add(&mut self, plugin: Arc<Plugin>) {
        if let Some(replaced) = self
            .plugins
            .iter()
            .position(|loaded| loaded.id() == plugin.id())
        {
            let old = self.plugins.remove(replaced);
            self.by_service
                .retain(|_, serving| !Arc::ptr_eq(serving, &old));
            tracing::info!(
                plugin = %plugin.id(),
                version = %plugin.manifest().version,
                origin = ?plugin.origin(),
                replaced = ?old.origin(),
                "a plugin replaces another with its id"
            );
        }
        for service in &plugin.manifest().services {
            if let Some(other) = self.by_service.get(&service.id) {
                tracing::warn!(
                    service = %service.id,
                    serving = %other.id(),
                    ignored = %plugin.id(),
                    "two plugins serve one service; keeping the first"
                );
                continue;
            }
            self.by_service
                .insert(service.id.clone(), Arc::clone(&plugin));
        }
        self.plugins.push(plugin);
    }

    /// Read `dir` again. A plugin whose files are unchanged is reused as it
    /// is. One whose new files fail to read or compile, or name another id,
    /// keeps the version it had loaded; one whose new files reach more hosts
    /// waits in [`Self::pending`] for [`Self::approve`].
    pub async fn reload(&self, dir: &Path) -> Self {
        let Ok(paths) = read_plugin_dirs(dir) else {
            return self.clone();
        };
        let mut installed = Vec::new();
        let mut pending = Vec::new();
        let mut unreadable = false;
        for path in paths {
            let here = self
                .installed
                .iter()
                .find(|(loaded, _)| *loaded == path)
                .map(|(_, plugin)| Arc::clone(plugin));
            match self.reread(&path, here.as_ref()).await {
                Reread::Load(plugin) => installed.push((path, plugin)),
                Reread::Keep(reason) => {
                    tracing::warn!(plugin = %path.display(), %reason, "plugin files not loaded");
                    match here {
                        Some(here) => installed.push((path, here)),
                        None => unreadable = true,
                    }
                }
                Reread::Wait(waiting) => {
                    tracing::warn!(
                        plugin = %waiting.plugin.id(),
                        hosts = ?waiting.added_hosts,
                        "a plugin update reaches new hosts and waits to be allowed"
                    );
                    if let Some(here) = here {
                        installed.push((path, here));
                    }
                    pending.push(waiting);
                }
            }
        }
        Self::assemble(
            self.bundled.clone(),
            self.extensions.clone(),
            installed,
            pending,
            &self.approved,
            unreadable,
        )
    }

    async fn reread(&self, path: &Path, here: Option<&Arc<Plugin>>) -> Reread {
        let (manifest, wasm) = match read_plugin(path) {
            Ok(files) => files,
            Err(reason) => return Reread::Keep(reason),
        };
        let digest = crate::market::sha256_hex(&wasm);
        let unchanged =
            |plugin: &Plugin| plugin.manifest() == &manifest && plugin.digest() == Some(&*digest);
        if let Some(here) = here.filter(|here| unchanged(here)) {
            return Reread::Load(Arc::clone(here));
        }
        if let Some(waiting) = self
            .pending
            .iter()
            .find(|waiting| waiting.dir == path && unchanged(&waiting.plugin))
        {
            return Reread::Wait(waiting.clone());
        }
        if let Some(here) = here.filter(|here| here.id() != manifest.id) {
            return Reread::Keep(format!(
                "its manifest changed the plugin's id from `{}` to `{}`",
                here.id(),
                manifest.id
            ));
        }
        let candidate = Plugin::new(manifest, Code::Wasm(Cow::Owned(wasm)), Origin::Installed);
        if let Err(error) = candidate.prepare().await {
            return Reread::Keep(error.to_string());
        }
        // A directory that loaded nothing before is a new install, as at start.
        let loaded = here.or_else(|| {
            self.plugins
                .iter()
                .find(|plugin| plugin.id() == candidate.id())
        });
        let agreed = self
            .approved
            .get(candidate.id())
            .cloned()
            .or_else(|| loaded.map(|loaded| grants(loaded.manifest())));
        let added_hosts = agreed
            .map(|agreed| added_hosts(&agreed, &candidate))
            .unwrap_or_default();
        let candidate = Arc::new(candidate);
        if added_hosts.is_empty() {
            Reread::Load(candidate)
        } else {
            Reread::Wait(Pending {
                plugin: candidate,
                added_hosts,
                dir: path.to_path_buf(),
            })
        }
    }

    /// Load the waiting update of `id`, if all it asks for is in `network`:
    /// the hosts and grants someone was shown and agreed to.
    pub fn approve(&self, id: &str, network: &[String]) -> Option<Self> {
        let waiting = self
            .pending
            .iter()
            .find(|waiting| waiting.plugin.id() == id)?;
        // Shown more, such as a grant the update gives up, still covers it.
        let agreed = grants(waiting.plugin.manifest()).is_subset(&host_set(network));
        if !agreed {
            return None;
        }
        if waiting.plugin.origin() != Origin::Extension {
            return Some(self.with_installed(waiting.dir.clone(), Arc::clone(&waiting.plugin)));
        }
        // Approving the update agrees to the grants it was shown with, not only its hosts.
        let mut approved = self.approved.clone();
        approved.insert(id.to_string(), grants(waiting.plugin.manifest()));
        Some(Self::assemble(
            self.bundled.clone(),
            self.extensions.clone(),
            self.installed.clone(),
            self.waiting_installs().collect(),
            &approved,
            self.unreadable,
        ))
    }

    /// The waiting copies in the plugin directory, without the extension
    /// plugins [`Self::assemble`] works out again.
    fn waiting_installs(&self) -> impl Iterator<Item = Pending> + '_ {
        self.pending
            .iter()
            .filter(|waiting| waiting.plugin.origin() != Origin::Extension)
            .cloned()
    }

    /// `plugin`, read from `dir`, in place of whatever `dir` held and of any
    /// other installed copy of its id.
    pub fn with_installed(&self, dir: PathBuf, plugin: Arc<Plugin>) -> Self {
        let mut installed: Vec<_> = self
            .installed
            .iter()
            .filter(|(loaded, other)| *loaded != dir && other.id() != plugin.id())
            .cloned()
            .collect();
        let pending = self
            .waiting_installs()
            .filter(|waiting| waiting.dir != dir && waiting.plugin.id() != plugin.id())
            .collect();
        installed.push((dir, plugin));
        installed.sort_by(|a, b| a.0.cmp(&b.0));
        Self::assemble(
            self.bundled.clone(),
            self.extensions.clone(),
            installed,
            pending,
            &self.approved,
            self.unreadable,
        )
    }

    /// The plugin serving `service`, if any does.
    pub fn for_service(&self, service: &str) -> Option<&Arc<Plugin>> {
        self.by_service.get(service)
    }

    pub fn plugins(&self) -> &[Arc<Plugin>] {
        &self.plugins
    }

    pub fn pending(&self) -> &[Pending] {
        &self.pending
    }

    /// Every directory in the plugin directory holding a copy of `id`, loaded
    /// or waiting. The directory name need not be the id. A Flatpak
    /// extension's copy is never one: it is read-only and Flatpak owns it.
    pub fn dirs_of(&self, id: &str) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self
            .installed
            .iter()
            .filter(|(_, plugin)| plugin.id() == id)
            .map(|(dir, _)| dir.clone())
            .chain(
                self.waiting_installs()
                    .filter(|waiting| waiting.plugin.id() == id)
                    .map(|waiting| waiting.dir),
            )
            .collect();
        dirs.sort();
        dirs.dedup();
        dirs
    }

    /// Whether a Flatpak extension provides `id`, serving or not.
    pub fn from_extension(&self, id: &str) -> bool {
        self.extensions
            .plugins
            .iter()
            .any(|(_, plugin)| plugin.id() == id)
    }

    /// Whether `other` loaded the very same plugins and holds the same updates.
    pub fn same_as(&self, other: &Self) -> bool {
        fn same(a: &[Arc<Plugin>], b: &[Arc<Plugin>]) -> bool {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Arc::ptr_eq(a, b))
        }
        let waiting = |registry: &Self| -> Vec<Arc<Plugin>> {
            registry
                .pending
                .iter()
                .map(|waiting| Arc::clone(&waiting.plugin))
                .collect()
        };
        same(&self.plugins, &other.plugins) && same(&waiting(self), &waiting(other))
    }

    /// Whether `other` records the same agreed hosts.
    pub fn same_approvals(&self, other: &Self) -> bool {
        self.approved == other.approved
    }

    /// Write the agreed hosts to [`APPROVED_FILE`] in `dir`, through a
    /// rename so a crash never leaves half a record.
    pub fn save_approved(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let text = toml::to_string(&self.approved).map_err(std::io::Error::other)?;
        let staging = dir.join(format!("{APPROVED_FILE}.writing"));
        std::fs::write(&staging, text)?;
        std::fs::rename(&staging, dir.join(APPROVED_FILE))
    }
}

fn read_approved(dir: &Path) -> Approved {
    let text = match std::fs::read_to_string(dir.join(APPROVED_FILE)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Approved::new(),
        Err(error) => {
            tracing::warn!(dir = %dir.display(), %error, "agreed plugin hosts unreadable");
            return Approved::new();
        }
    };
    toml::from_str(&text).unwrap_or_else(|error| {
        tracing::warn!(dir = %dir.display(), %error, "agreed plugin hosts unreadable");
        Approved::new()
    })
}

/// A host allowlist as a set, so two lists agree whatever their order or case.
pub fn host_set(network: &[String]) -> BTreeSet<String> {
    network
        .iter()
        .map(|host| host.trim().to_ascii_lowercase())
        .collect()
}

fn added_hosts(agreed: &BTreeSet<String>, candidate: &Plugin) -> Vec<String> {
    grants(candidate.manifest())
        .into_iter()
        .filter(|host| !agreed.contains(host))
        .collect()
}

/// Each `<dir>/<name>/`, sorted, so which of two plugins wins a service does
/// not depend on directory order. A dot directory is an install in progress.
/// Nothing where `dir` cannot be read; see [`read_plugin_dirs`] to tell that
/// apart from an empty directory.
pub fn plugin_dirs(dir: &Path) -> Vec<PathBuf> {
    read_plugin_dirs(dir).unwrap_or_default()
}

/// [`plugin_dirs`], or the error that kept `dir` from being read. A missing
/// directory holds nothing; any other failure leaves which plugins it holds
/// unknown.
pub fn read_plugin_dirs(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            tracing::warn!(dir = %dir.display(), %error, "plugin directory unreadable");
            return Err(error);
        }
    };
    let mut paths = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            tracing::warn!(dir = %dir.display(), %error, "plugin directory entry unreadable");
            error
        })?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

async fn compile(dir: &Path, origin: Origin) -> Result<Plugin, String> {
    let (manifest, wasm) = read_plugin(dir)?;
    let plugin = Plugin::new(manifest, Code::Wasm(Cow::Owned(wasm)), origin);
    plugin.prepare().await.map_err(|error| error.to_string())?;
    Ok(plugin)
}

fn read_plugin(dir: &Path) -> Result<(Manifest, Vec<u8>), String> {
    let manifest = std::fs::read_to_string(dir.join(MANIFEST_FILE))
        .map_err(|error| format!("{MANIFEST_FILE}: {error}"))?;
    let manifest = Manifest::parse(&manifest).map_err(|error| error.to_string())?;
    let wasm = std::fs::read(dir.join(COMPONENT_FILE))
        .map_err(|error| format!("{COMPONENT_FILE}: {error}"))?;
    Ok((manifest, wasm))
}

#[cfg(test)]
mod tests;
