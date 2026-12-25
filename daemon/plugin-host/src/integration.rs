//! An integration plugin, opened from the person's answers to its fields. It
//! keeps one instance, so a connection the plugin holds stays open between
//! calls, and runs its calls one at a time in the order they were made. The
//! plugin under it can be swapped while it runs, like a source session's.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use tokio::sync::Mutex;
use wasmtime::component::ResourceAny;

use crate::integration_bindings::IntegrationPlugin;
use crate::plugin::{Instance, Plugin};
use crate::{Opener, PluginError, wit};

/// An integration answers what kopuz is doing as it happens, so a call still
/// going after this is stuck, not busy. Past the host's own request timeout,
/// so a slow request fails as itself before the whole call is given up on.
const CALL_LIMIT: Duration = if cfg!(test) {
    Duration::from_secs(1)
} else {
    crate::host::DEFAULT_TIMEOUT.saturating_add(Duration::from_secs(10))
};

/// How long a plugin may look for lyrics before kopuz's lyrics tab gives up on it.
const LYRICS_LIMIT: Duration = Duration::from_secs(8);

/// How long a plugin may pick what plays next before the source's own radio is tried.
const RADIO_LIMIT: Duration = Duration::from_secs(10);

/// How long one call may take to plan a transition. A plugin that needs
/// longer, waiting on a server, answers what it has and asks to be asked again.
const TRANSITION_LIMIT: Duration = Duration::from_secs(7);

/// A control's last value, put back through `act` each time an instance opens.
#[derive(Debug, Clone, PartialEq)]
pub struct Setpoint {
    pub section: String,
    pub control: String,
    pub value: f32,
    pub text: String,
}

struct Live {
    plugin: Arc<Plugin>,
    instance: Instance<IntegrationPlugin>,
    handle: ResourceAny,
}

pub struct Integration {
    plugin: RwLock<Arc<Plugin>>,
    settings: Vec<(String, String)>,
    restore: RwLock<Vec<Setpoint>>,
    live: Mutex<Option<Live>>,
    closed: AtomicBool,
    bridge: Option<Arc<dyn crate::Bridge>>,
    browser: Option<Opener>,
}

impl std::fmt::Debug for Integration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Integration")
            .field("plugin", &self.plugin().id())
            .finish_non_exhaustive()
    }
}

impl Integration {
    /// Nothing runs until the first call.
    pub fn new(plugin: Arc<Plugin>, settings: Vec<(String, String)>) -> Self {
        Self {
            plugin: RwLock::new(plugin),
            settings,
            restore: RwLock::new(Vec::new()),
            live: Mutex::new(None),
            closed: AtomicBool::new(false),
            bridge: None,
            browser: None,
        }
    }

    /// Let the plugin reach kopuz through `bridge`, as far as its manifest allows.
    pub fn with_bridge(mut self, bridge: Arc<dyn crate::Bridge>) -> Self {
        self.bridge = Some(bridge);
        self
    }

    /// Let `validate` and `run_action` send the person through a sign-in in
    /// their browser.
    pub fn with_browser(mut self, open: Opener) -> Self {
        self.browser = Some(open);
        self
    }

    pub fn plugin(&self) -> Arc<Plugin> {
        Arc::clone(
            &self
                .plugin
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    pub fn settings(&self) -> &[(String, String)] {
        &self.settings
    }

    /// What to put back after the next instance opens, replacing the last.
    pub fn restore(&self, setpoints: Vec<Setpoint>) {
        *self
            .restore
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = setpoints;
    }

    /// Run every later call on `plugin`; the instance of the old code is
    /// closed before the next one.
    pub fn swap(&self, plugin: Arc<Plugin>) {
        *self
            .plugin
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = plugin;
        // An idle instance of the old code goes now, with whatever connection it
        // holds; one busy in a call is replaced before the next.
        if let Ok(mut held) = self.live.try_lock() {
            held.take();
        }
    }

    /// Drop the running instance and whatever connections it held, for good:
    /// a call still queued for it fails instead of opening another, so a
    /// device that takes one client at a time is free for whatever replaces it.
    pub async fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.live.lock().await.take();
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    async fn open(&self, plugin: Arc<Plugin>) -> Result<Live, PluginError> {
        let server_url = plugin
            .manifest()
            .integration
            .as_ref()
            .map(|integration| integration.server_url(&self.settings).to_string())
            .unwrap_or_default();
        let mut instance = plugin
            .instantiate_integration(&server_url, self.bridge.clone())
            .await?;
        let _epoch = crate::plugin::enter_epoch();
        let settings: Vec<wit::Setting> = self
            .settings
            .iter()
            .map(|(key, value)| wit::Setting {
                key: key.clone(),
                value: value.clone(),
            })
            .collect();
        let constructed = plugin
            .starting(
                "opening an integration",
                instance
                    .bindings
                    .kopuz_plugin_integration()
                    .instance()
                    .call_constructor(&mut instance.store, &settings),
            )
            .await?;
        let handle = constructed.map_err(|error| plugin.trapped(error))?;
        let mut live = Live {
            plugin,
            instance,
            handle,
        };
        self.replay(&mut live).await?;
        Ok(live)
    }

    /// Put each remembered control back. A plugin that refuses one, such as a
    /// device that is gone, is logged and the value kept for the next open.
    async fn replay(&self, live: &mut Live) -> Result<(), PluginError> {
        let _epoch = crate::plugin::enter_epoch();
        let setpoints = self
            .restore
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        for setpoint in setpoints {
            let guest = live.instance.bindings.kopuz_plugin_integration().instance();
            let call = guest.call_act(
                &mut live.instance.store,
                live.handle,
                &setpoint.section,
                &setpoint.control,
                setpoint.value,
                &setpoint.text,
            );
            let answer = match tokio::time::timeout(CALL_LIMIT, call).await {
                Ok(Ok(answer)) => answer,
                Ok(Err(error)) => return Err(live.plugin.trapped(error)),
                Err(_) => {
                    tracing::error!(plugin = %live.plugin.id(), "restoring a control timed out");
                    return Err(PluginError::TimedOut);
                }
            };
            if let Err(error) = answer {
                tracing::warn!(
                    plugin = %live.plugin.id(),
                    section = %setpoint.section,
                    control = %setpoint.control,
                    ?error,
                    "a control was not restored"
                );
            }
        }
        Ok(())
    }
}

/// Run `call` within `limit`, pausing the countdown only while the guest is
/// actively blocked inside `browser::Host::sign_in` (bounded by `SIGN_IN_LIMIT`).
async fn run_with_sign_in_pause<T, F>(
    limit: Duration,
    in_sign_in: Arc<AtomicBool>,
    sign_in_changed: Arc<tokio::sync::Notify>,
    call: F,
) -> Result<T, ()>
where
    F: std::future::Future<Output = T>,
{
    tokio::pin!(call);
    let mut remaining = limit;
    let mut sign_in_remaining = crate::host::SIGN_IN_LIMIT.saturating_add(Duration::from_secs(5));
    loop {
        if in_sign_in.load(Ordering::Acquire) {
            let started = tokio::time::Instant::now();
            tokio::select! {
                biased;
                value = &mut call => return Ok(value),
                _ = sign_in_changed.notified() => {
                    sign_in_remaining = sign_in_remaining.saturating_sub(started.elapsed());
                }
                _ = tokio::time::sleep(sign_in_remaining) => return Err(()),
            }
        } else {
            let started = tokio::time::Instant::now();
            tokio::select! {
                biased;
                value = &mut call => return Ok(value),
                _ = sign_in_changed.notified() => {
                    remaining = remaining.saturating_sub(started.elapsed());
                }
                _ = tokio::time::sleep(remaining) => return Err(()),
            }
        }
    }
}

/// One method per instance call. The instance is taken out of `live` for the
/// call and put back only once it returns: one that trapped, timed out or was
/// dropped mid-call goes with it, since its memory may be half-written and a
/// component cannot be entered again after a call it never finished.
macro_rules! calls {
    ($(
        $(#[$meta:meta])*
        fn $name:ident => $call:ident ( $( $arg:ident : $ty:ty => $pass:expr ),* ) -> $ret:ty
            $( , within $limit:expr )? $( , signs in $signs:literal )?;
    )*) => {
        impl Integration {
            $(
                $(#[$meta])*
                pub async fn $name(&self, $( $arg: $ty ),*) -> Result<$ret, PluginError> {
                    let mut held = self.live.lock().await;
                    if self.is_closed() {
                        return Err(PluginError::Runtime("the integration was closed".into()));
                    }
                    let current = self.plugin();
                    let mut live = match held.take() {
                        Some(live) if Arc::ptr_eq(&live.plugin, &current) => live,
                        _ => self.open(current).await?,
                    };
                    // Closed while it opened: what it opened goes unused.
                    if self.is_closed() {
                        return Err(PluginError::Runtime("the integration was closed".into()));
                    }
                    let browser = if false $( || $signs )? { self.browser.clone() } else { None };
                    let limit = CALL_LIMIT $( .min($limit) )?;
                    let (in_sign_in, sign_in_changed) = live.instance.store.data().sign_in_signals();
                    live.instance.store.data_mut().allow_sign_in(browser);
                    let _epoch = crate::plugin::enter_epoch();
                    let guest = live.instance.bindings.kopuz_plugin_integration().instance();
                    let call = guest.$call(&mut live.instance.store, live.handle, $( $pass ),*);
                    let answer = run_with_sign_in_pause(
                        limit,
                        in_sign_in,
                        sign_in_changed,
                        call,
                    )
                    .await;
                    live.instance.store.data_mut().allow_sign_in(None);
                    match answer {
                        Ok(Ok(value)) => {
                            if Arc::ptr_eq(&live.plugin, &self.plugin()) && !self.is_closed() {
                                *held = Some(live);
                            }
                            Ok(value)
                        }
                        Ok(Err(error)) => Err(live.plugin.trapped(error)),
                        Err(()) => {
                            tracing::error!(plugin = %live.plugin.id(), "integration call timed out");
                            Err(PluginError::TimedOut)
                        }
                    }
                }
            )*
        }
    };
}

type Fallible<T> = Result<T, wit::SourceError>;

calls! {
    /// Whether the settings work.
    fn validate => call_validate() -> Fallible<()>, signs in true;

    fn on_playback => call_on_playback(event: &wit::PlaybackEvent => event) -> ();

    fn on_audio => call_on_audio(frames: &[wit::AudioFrame] => frames) -> ();

    fn on_tick => call_on_tick() -> ();

    /// Run one of the manifest's actions on `target`.
    fn run_action => call_run_action(
        id: &str => id,
        target: &wit::ActionTarget => target,
        input: Option<&str> => input
    ) -> Result<Option<String>, String>,
        signs in true;

    /// Draw one of the manifest's panels for `target`.
    fn render_panel => call_render_panel(
        id: &str => id,
        target: &wit::PanelTarget => target
    ) -> Result<Vec<wit::Block>, String>;

    /// Words for `track`, from a plugin that provides lyrics.
    fn lyrics => call_lyrics(track: &wit::Song => track) -> Result<Option<wit::FoundLyrics>, String>,
        within LYRICS_LIMIT;

    /// Library keys to play after `seed`, from a plugin that provides radio.
    fn radio => call_radio(
        seed: &wit::Song => seed,
        recent: &[String] => recent
    ) -> Result<Vec<String>, String>,
        within RADIO_LIMIT;

    /// How to go from `from` into `to`, from a plugin that provides transitions.
    fn transition => call_transition(
        from: &wit::Song => from,
        to: &wit::Song => to
    ) -> Result<wit::TransitionAnswer, String>,
        within TRANSITION_LIMIT;

    /// What to show now.
    fn panel => call_panel() -> Vec<wit::Section>;

    /// The person changed a control.
    fn act => call_act(
        section: &str => section,
        control: &str => control,
        value: f32 => value,
        text: &str => text
    ) -> Fallible<()>;
}
