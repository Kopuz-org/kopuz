//! One loaded plugin: its manifest, its code, and fresh instances of it.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use tokio::sync::OnceCell;
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store};

use crate::bindings::SourcePlugin;
use crate::host::State;
use crate::integration_bindings::IntegrationPlugin;
use crate::manifest::{Manifest, Permissions};
use crate::v01::Modern;
use crate::{PluginError, wit};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Shipped inside kopuz.
    Bundled,
    /// Installed into the plugin directory.
    Installed,
    /// Read-only, from a Flatpak extension or a system package, whose
    /// package manager owns its files.
    Extension,
}

/// How a plugin runs.
#[derive(Debug, Clone)]
pub enum Code {
    /// A component in the sandbox.
    Wasm(Cow<'static, [u8]>),
    /// Compiled into kopuz and run in-process, for a backend that needs what
    /// the sandbox does not give: a JS engine, DRM, a browser, sockets or the
    /// filesystem. Only kopuz ships these; the host supplies their code.
    Native,
}

pub struct Plugin {
    manifest: Manifest,
    origin: Origin,
    id: Arc<str>,
    permissions: Arc<Permissions>,
    code: Code,
    // A bundled one is compiled on first use, so services nobody configured
    // cost nothing; an installed one is compiled at load.
    component: OnceCell<Component>,
    digest: OnceLock<Option<String>>,
}

impl std::fmt::Debug for Plugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plugin")
            .field("id", &self.id)
            .field("version", &self.manifest.version)
            .field("origin", &self.origin)
            .field("native", &self.is_native())
            .finish_non_exhaustive()
    }
}

pub(crate) enum Source {
    Current(SourcePlugin),
    V01(crate::v01::SourcePlugin),
}

pub(crate) struct Instance<B = Source> {
    pub(crate) store: Store<State>,
    pub(crate) bindings: B,
}

fn built_for_v01(component: &Component) -> bool {
    component
        .get_export_index(None, crate::v01::SOURCE)
        .is_some()
}

struct Runtime {
    engine: Engine,
    linker: Linker<State>,
    integration_linker: Linker<State>,
}

fn runtime() -> Result<&'static Runtime, PluginError> {
    static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            let build = || -> wasmtime::Result<Runtime> {
                let mut config = Config::new();
                config.epoch_interruption(true);
                let engine = Engine::new(&config)?;
                tick(&engine);
                let mut linker = Linker::new(&engine);
                wasmtime_wasi::p2::add_to_linker_async(&mut linker)?;
                SourcePlugin::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)?;
                crate::v01::SourcePlugin::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| {
                    state
                })?;
                let mut integration_linker = Linker::new(&engine);
                wasmtime_wasi::p2::add_to_linker_async(&mut integration_linker)?;
                IntegrationPlugin::add_to_linker::<_, HasSelf<_>>(
                    &mut integration_linker,
                    |state| state,
                )?;
                Ok(Runtime {
                    engine,
                    linker,
                    integration_linker,
                })
            };
            build().map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(|error| PluginError::Runtime(error.clone()))
}

fn engine_compat_hex(engine: &Engine) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    engine.precompile_compatibility_hash().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn wasm_cache_dir() -> Option<PathBuf> {
    let dir = if let Some(explicit) = std::env::var_os("KOPUZ_PLUGIN_CACHE_DIR") {
        PathBuf::from(explicit)
    } else if let Some(xdg) = std::env::var_os("XDG_CACHE_HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(xdg).join("kopuz").join("wasm-cache")
    } else if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(home)
            .join(".cache")
            .join("kopuz")
            .join("wasm-cache")
    } else if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        PathBuf::from(local).join("kopuz").join("wasm-cache")
    } else {
        return None;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if std::fs::create_dir_all(&dir).is_err() {
            return None;
        }
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        // Only trust a user-private directory before deserializing precompiled machine code.
        let Ok(meta) = std::fs::symlink_metadata(&dir) else {
            return None;
        };
        if !meta.is_dir() || (meta.permissions().mode() & 0o077) != 0 {
            return None;
        }
    }
    #[cfg(not(unix))]
    if std::fs::create_dir_all(&dir).is_err() {
        return None;
    }
    Some(dir)
}

fn compile(engine: &Engine, wasm: &[u8]) -> Result<Component, PluginError> {
    let cache_path = wasm_cache_dir().map(|dir| {
        let sha = crate::market::sha256_hex(wasm);
        let compat = engine_compat_hex(engine);
        dir.join(format!("{sha}-{compat}.cwasm"))
    });
    if let Some(ref path) = cache_path
        && let Ok(bytes) = std::fs::read(path)
    {
        // SAFETY: `path` lives inside a user-private 0o700 directory written atomically by
        // this binary, and its filename embeds both the WASM SHA-256 and Wasmtime's
        // `precompile_compatibility_hash`.
        match unsafe { Component::deserialize(engine, &bytes) } {
            Ok(component) => return Ok(component),
            Err(error) => {
                tracing::debug!(path = %path.display(), %error, "discarding stale wasm cache entry");
                let _ = std::fs::remove_file(path);
            }
        }
    }
    let component =
        Component::new(engine, wasm).map_err(|error| PluginError::Invalid(format!("{error:#}")))?;
    if let Some(ref path) = cache_path
        && let Ok(bytes) = component.serialize()
    {
        use std::io::Write as _;
        use std::sync::atomic::{AtomicU64, Ordering};

        static CACHE_TMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let pid = std::process::id();
        for _ in 0..16 {
            let seq = CACHE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let tmp = path.with_extension(format!("cwasm.tmp.{pid}.{seq}"));
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt as _;
                opts.mode(0o600);
            }
            match opts.open(&tmp) {
                Ok(mut file) => {
                    let wrote = file.write_all(&bytes).and_then(|()| file.flush());
                    drop(file);
                    if wrote.is_err() || std::fs::rename(&tmp, path).is_err() {
                        let _ = std::fs::remove_file(&tmp);
                    }
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => break,
            }
        }
    }
    Ok(component)
}

const EPOCH_TICK: std::time::Duration = std::time::Duration::from_millis(10);

/// Instantiating and constructing a session do no real work, so a plugin
/// still busy after this is stuck.
const STARTUP_LIMIT: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_secs(1)
} else {
    std::time::Duration::from_secs(60)
};

struct EpochState {
    active: Mutex<usize>,
    wake: Condvar,
}

fn epoch_state() -> &'static EpochState {
    static STATE: OnceLock<EpochState> = OnceLock::new();
    STATE.get_or_init(|| EpochState {
        active: Mutex::new(0),
        wake: Condvar::new(),
    })
}

/// Keeps the epoch ticker awake while at least one WASM call or instantiation is running;
/// when zero guards exist the ticker thread parks with zero CPU wakeups.
pub(crate) struct EpochGuard;

pub(crate) fn enter_epoch() -> EpochGuard {
    let state = epoch_state();
    let mut count = state
        .active
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *count += 1;
    if *count == 1 {
        state.wake.notify_one();
    }
    EpochGuard
}

impl Drop for EpochGuard {
    fn drop(&mut self) {
        let state = epoch_state();
        let mut count = state
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *count = count.saturating_sub(1);
    }
}

/// Plugin code yields every tick while active, and parks completely when idle.
fn tick(engine: &Engine) {
    let engine = engine.clone();
    let spawned = std::thread::Builder::new()
        .name("plugin-epoch".into())
        .spawn(move || {
            let state = epoch_state();
            let mut count = state
                .active
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            loop {
                while *count == 0 {
                    count = state
                        .wake
                        .wait(count)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                }
                let (next, _) = state
                    .wake
                    .wait_timeout(count, EPOCH_TICK)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                count = next;
                if *count > 0 {
                    engine.increment_epoch();
                }
            }
        });
    if let Err(error) = spawned {
        tracing::error!(%error, "the plugin epoch thread did not start; plugins will not yield");
    }
}

impl Plugin {
    pub fn new(manifest: Manifest, code: Code, origin: Origin) -> Self {
        Self {
            id: Arc::from(manifest.id.as_str()),
            permissions: Arc::new(manifest.permissions.clone()),
            manifest,
            origin,
            code,
            component: OnceCell::new(),
            digest: OnceLock::new(),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }

    pub fn is_native(&self) -> bool {
        matches!(self.code, Code::Native)
    }

    /// The SHA-256 of the component in lowercase hex, as a marketplace lists
    /// it; none for a native plugin.
    pub fn digest(&self) -> Option<&str> {
        self.digest
            .get_or_init(|| match &self.code {
                Code::Wasm(wasm) => Some(crate::market::sha256_hex(wasm)),
                Code::Native => None,
            })
            .as_deref()
    }

    async fn component(&self) -> Result<&Component, PluginError> {
        let Code::Wasm(wasm) = &self.code else {
            return Err(PluginError::Invalid(format!(
                "{} runs in-process and has no component",
                self.id
            )));
        };
        self.component
            .get_or_try_init(|| async {
                let engine = runtime()?.engine.clone();
                let wasm = wasm.clone().into_owned();
                tokio::task::spawn_blocking(move || compile(&engine, &wasm))
                    .await
                    .map_err(|error| PluginError::Runtime(error.to_string()))?
            })
            .await
    }

    /// Compile the plugin now, so the first call to it does not wait.
    pub async fn prepare(&self) -> Result<(), PluginError> {
        self.component().await.map(|_| ())
    }

    /// A fresh instance whose network is scoped to `server_url`, with
    /// `folders` mounted read-only if the plugin may read them.
    pub(crate) async fn instantiate(
        &self,
        server_url: &str,
        folders: &[String],
    ) -> Result<Instance, PluginError> {
        let component = self.component().await?;
        let runtime = runtime()?;
        let _epoch = enter_epoch();
        let mut store = self.store(runtime, server_url, folders);
        let started = self
            .starting("instantiating", async {
                if built_for_v01(component) {
                    crate::v01::SourcePlugin::instantiate_async(
                        &mut store,
                        component,
                        &runtime.linker,
                    )
                    .await
                    .map(Source::V01)
                } else {
                    SourcePlugin::instantiate_async(&mut store, component, &runtime.linker)
                        .await
                        .map(Source::Current)
                }
            })
            .await?;
        let bindings = started.map_err(|error| self.trapped(error))?;
        Ok(Instance { store, bindings })
    }

    /// A fresh instance of an integration, whose network is scoped to `server_url`.
    pub(crate) async fn instantiate_integration(
        &self,
        server_url: &str,
        bridge: Option<Arc<dyn crate::Bridge>>,
    ) -> Result<Instance<IntegrationPlugin>, PluginError> {
        if !self.manifest.is_integration() {
            return Err(PluginError::Invalid(format!(
                "{} is a source, not an integration",
                self.id
            )));
        }
        let component = self.component().await?;
        let runtime = runtime()?;
        let _epoch = enter_epoch();
        let mut store = self.store(runtime, server_url, &[]);
        store.data_mut().set_integration_limits();
        if let Some(bridge) = bridge {
            store.data_mut().bridge_to(bridge);
        }
        let started = self
            .starting(
                "instantiating",
                IntegrationPlugin::instantiate_async(
                    &mut store,
                    component,
                    &runtime.integration_linker,
                ),
            )
            .await?;
        let bindings = started.map_err(|error| self.trapped(error))?;
        Ok(Instance { store, bindings })
    }

    fn store(&self, runtime: &Runtime, server_url: &str, folders: &[String]) -> Store<State> {
        let state = State::new(
            Arc::clone(&self.id),
            Arc::clone(&self.permissions),
            server_url,
            folders,
        );
        let mut store = Store::new(&runtime.engine, state);
        store.limiter(|state| &mut state.limits);
        store.set_epoch_deadline(1);
        store.epoch_deadline_async_yield_and_update(1);
        store
    }

    /// `connection` as the plugin sees it: a plugin reading folders gets them
    /// at the paths they are mounted at.
    pub(crate) fn guest_connection(&self, connection: &wit::Connection) -> wit::Connection {
        let mut connection = connection.clone();
        if self.permissions.reads_folders() {
            connection.folders = connection
                .folders
                .iter()
                .map(|folder| crate::folders::guest_path(folder))
                .collect();
        }
        connection
    }

    pub async fn login(
        &self,
        connection: wit::Connection,
        username: &str,
        password: &str,
        browser: Option<crate::Opener>,
    ) -> Result<wit::AuthSession, wit::SourceError> {
        let mut instance = self
            .instantiate(&connection.url, &connection.folders)
            .await
            .map_err(PluginError::into_source_error)?;
        let _epoch = enter_epoch();
        instance.store.data_mut().allow_sign_in(browser);
        let guest = self.guest_connection(&connection);
        let login = async {
            match &instance.bindings {
                Source::Current(source) => {
                    source
                        .kopuz_plugin_source()
                        .call_login(&mut instance.store, &guest, username, password)
                        .await
                }
                Source::V01(source) => {
                    let guest = crate::v01::connection(&guest);
                    source
                        .kopuz_plugin_source()
                        .call_login(&mut instance.store, &guest, username, password)
                        .await
                        .map(Modern::modern)
                }
            }
        };
        match tokio::time::timeout(crate::session::CALL_LIMIT, login).await {
            Ok(result) => result.map_err(|error| self.trapped(error).into_source_error())?,
            Err(_) => Err(PluginError::TimedOut.into_source_error()),
        }
    }

    /// `work`, unless it is still going after [`STARTUP_LIMIT`].
    pub(crate) async fn starting<T>(
        &self,
        doing: &str,
        work: impl std::future::Future<Output = T>,
    ) -> Result<T, PluginError> {
        tokio::time::timeout(STARTUP_LIMIT, work)
            .await
            .map_err(|_| {
                tracing::error!(plugin = %self.id, "plugin timed out {doing}");
                PluginError::TimedOut
            })
    }

    pub(crate) fn trapped(&self, error: wasmtime::Error) -> PluginError {
        tracing::error!(plugin = %self.id, error = %format!("{error:#}"), "plugin trapped");
        PluginError::Trapped(format!("{error:#}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercise a real source without signing in or asking it to access the network.
    #[tokio::test]
    #[ignore = "set KOPUZ_TEST_SOURCE to a directory with a source manifest and plugin.wasm"]
    async fn source_upload_contract() {
        let path = std::path::PathBuf::from(std::env::var_os("KOPUZ_TEST_SOURCE").unwrap());
        let manifest =
            Manifest::parse(&std::fs::read_to_string(path.join(crate::MANIFEST_FILE)).unwrap())
                .unwrap();
        let wasm = std::fs::read(path.join(crate::COMPONENT_FILE)).unwrap();
        let plugin = Arc::new(Plugin::new(
            manifest,
            Code::Wasm(wasm.into()),
            Origin::Installed,
        ));
        let connection = wit::Connection {
            service: plugin.id().to_owned(),
            url: String::new(),
            token: String::new(),
            user_id: String::new(),
            device_id: String::new(),
            account: None,
            folders: Vec::new(),
        };
        let component = plugin.component().await.unwrap();
        let v01 = built_for_v01(component);
        assert_eq!(v01, plugin.manifest().api == "0.1");
        let older = v01;
        let session = crate::Session::new(plugin, connection);
        let targets = session.upload_targets().await.unwrap().unwrap();
        if older {
            assert!(targets.albums.is_empty());
            assert!(!targets.new_albums);
            assert!(matches!(
                session.upload_album("test", None, &[]).await.unwrap(),
                Err(wit::SourceError::Unsupported(_))
            ));
            assert!(matches!(
                session
                    .upload_track("test", &[], Some("album"))
                    .await
                    .unwrap(),
                Err(wit::SourceError::Unsupported(_))
            ));
        }
        if v01 {
            assert!(matches!(
                session.set_rating("test", 5).await.unwrap(),
                Err(wit::SourceError::Unsupported(_))
            ));
            assert!(matches!(
                session
                    .start_mix(wit::MixSeed::Album, &["test".into()])
                    .await
                    .unwrap(),
                Err(wit::SourceError::Unsupported(_))
            ));
            assert!(matches!(
                session.fetch_artist_info("test").await.unwrap(),
                Err(wit::SourceError::Unsupported(_))
            ));
            assert!(matches!(
                session.fetch_radio_stations().await.unwrap(),
                Err(wit::SourceError::Unsupported(_))
            ));
        }
    }

    #[tokio::test]
    async fn startup_that_never_finishes_times_out() {
        let manifest = Manifest::parse(
            "id = \"stuck\"\nname = \"Stuck\"\nversion = \"0.1.0\"\napi = \"0.2\"\n",
        )
        .expect("manifest");
        let plugin = Plugin::new(manifest, Code::Native, Origin::Installed);
        let started = plugin
            .starting("opening a session", std::future::pending::<()>())
            .await;
        assert!(matches!(started, Err(PluginError::TimedOut)));
    }
}
