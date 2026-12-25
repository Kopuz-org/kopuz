//! The integration plugins the person set up: each published as an
//! integration with the fields its manifest lists, and the ones turned on kept
//! running, one instance per plugin, until they are turned off, cleared or the
//! plugin goes.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

use api::{
    ApiError, ChoiceOption, ConnectKind, ErrorReason, FieldKind, FieldSpec, FieldValue, Icon,
    IntegrationInfo, IntegrationPanel, PanelControl, PanelControlKind, PanelSection, Text,
};
use plugin_host::manifest::{self, Manifest};
use plugin_host::{Integration, Plugin, Setpoint, wit};

use crate::credentials::{CredentialStore, Credentials, PluginAnswers};

/// How an integration plugin's id is told apart from a built-in integration's.
pub const ID_PREFIX: &str = "plugin:";

/// The toggle the host puts above a plugin's own fields; a manifest cannot
/// name a field with a `$`.
const ENABLED: &str = "$enabled";

/// The most tracks one radio answer adds; the next is asked when they run out.
const RADIO_MAX: usize = 100;

/// Maximum entries kept in the per-session plugin lyrics cache.
const MAX_LYRICS_CACHE: usize = 256;

/// Where a panel control's last value is kept among a plugin's answers, as
/// `$panel/<section>/<control>`; a manifest cannot name a field with a `$`.
const PANEL_PREFIX: &str = "$panel/";

/// Durable marker stored under `credentials.plugins[id]` when `forget()` could not
/// clear `plugin_store` rows, so the next enable/forget retries before running the plugin.
const PENDING_STORE_CLEAR: &str = "$pending-store-clear";

const FALLBACK_ICON: &str = "fa-solid fa-puzzle-piece";

/// The plugin an integration id names, if one is loaded.
pub fn plugin_of(id: &str) -> Option<Arc<Plugin>> {
    let plugin_id = id.strip_prefix(ID_PREFIX)?;
    loaded().into_iter().find(|plugin| plugin.id() == plugin_id)
}

/// Every integration plugin the daemon runs now, in the registry's order.
fn loaded() -> Vec<Arc<Plugin>> {
    server::plugins::registry()
        .plugins()
        .iter()
        .filter(|plugin| plugin.manifest().is_integration())
        .cloned()
        .collect()
}

fn spec(manifest: &Manifest) -> &manifest::Integration {
    static EMPTY: std::sync::OnceLock<manifest::Integration> = std::sync::OnceLock::new();
    manifest
        .integration
        .as_ref()
        .unwrap_or_else(|| EMPTY.get_or_init(Default::default))
}

fn enabled(answers: &PluginAnswers) -> bool {
    answers.get(ENABLED).is_some_and(|value| value == "true")
}

/// What the plugin is opened with: each field's answer, or its default.
fn settings(integration: &manifest::Integration, answers: &PluginAnswers) -> Vec<(String, String)> {
    integration
        .fields
        .iter()
        .map(|field| {
            let value = answers
                .get(&field.key)
                .cloned()
                .filter(|value| !value.is_empty())
                .or_else(|| match field.kind {
                    manifest::FieldKind::Secret => None,
                    _ => field.default_here().cloned(),
                })
                .unwrap_or_else(|| match field.kind {
                    manifest::FieldKind::Toggle => "false".to_string(),
                    _ => String::new(),
                });
            (field.key.clone(), value)
        })
        .collect()
}

/// Whether every required field has something in it.
fn complete(integration: &manifest::Integration, settings: &[(String, String)]) -> bool {
    integration
        .fields
        .iter()
        .filter(|field| field.required)
        .all(|field| {
            settings
                .iter()
                .any(|(key, value)| *key == field.key && !value.trim().is_empty())
        })
}

/// Turned on, with every required field answered.
fn runs(integration: &manifest::Integration, answers: &PluginAnswers) -> bool {
    enabled(answers) && complete(integration, &settings(integration, answers))
}

fn kind_of(field: &manifest::Field) -> FieldKind {
    match field.kind {
        manifest::FieldKind::Text => FieldKind::Text,
        manifest::FieldKind::Secret => FieldKind::Secret,
        manifest::FieldKind::Url => FieldKind::Url,
        manifest::FieldKind::Toggle => FieldKind::Toggle,
        manifest::FieldKind::Choice => FieldKind::Choice {
            options: field
                .options
                .iter()
                .map(|option| ChoiceOption {
                    value: option.value.clone(),
                    label: Text::Literal(option.label.clone()),
                    unavailable: None,
                })
                .collect(),
            custom: false,
        },
    }
}

/// A plugin's integration as a settings page lists it. Its own words are
/// literals, in whatever language the plugin was written in.
fn info(plugin: &Plugin, credentials: &Credentials) -> IntegrationInfo {
    let manifest = plugin.manifest();
    let integration = spec(manifest);
    let answers = credentials.plugin(plugin.id());
    let current = settings(integration, &answers);
    // Named like Discord's presence toggle, so it reads right where a page shows no title above it.
    let mut fields = vec![FieldSpec {
        key: ENABLED.to_string(),
        label: Text::Literal(manifest.name.clone()),
        help: (!manifest.description.is_empty())
            .then(|| Text::Literal(manifest.description.clone())),
        kind: FieldKind::Toggle,
        value: Some(enabled(&answers).to_string()),
        ..Default::default()
    }];
    fields.extend(integration.fields.iter().map(|field| {
        let secret = field.kind == manifest::FieldKind::Secret;
        FieldSpec {
            key: field.key.clone(),
            label: Text::Literal(field.label.clone()),
            help: field.help.clone().map(Text::Literal),
            placeholder: field.placeholder.clone().map(Text::Literal),
            kind: kind_of(field),
            required: field.required,
            value: (!secret)
                .then(|| {
                    current
                        .iter()
                        .find(|(key, _)| *key == field.key)
                        .map(|(_, value)| value.clone())
                })
                .flatten(),
            ..Default::default()
        }
    }));
    IntegrationInfo {
        id: format!("{ID_PREFIX}{}", plugin.id()),
        name: Text::Literal(manifest.name.clone()),
        icon: integration
            .icon
            .clone()
            .map_or_else(|| Icon::Class(FALLBACK_ICON.into()), Icon::Svg),
        configured: runs(integration, &answers),
        connect: ConnectKind::None,
        fields,
    }
}

/// Every integration plugin loaded, as a settings page lists them.
pub fn infos(credentials: &Credentials) -> Vec<IntegrationInfo> {
    loaded()
        .iter()
        .map(|plugin| info(plugin, credentials))
        .collect()
}

pub fn info_of(id: &str, credentials: &Credentials) -> Option<IntegrationInfo> {
    plugin_of(id).map(|plugin| info(&plugin, credentials))
}

fn place_of(place: manifest::ActionPlace) -> api::ActionPlace {
    match place {
        manifest::ActionPlace::Palette => api::ActionPlace::Palette,
        manifest::ActionPlace::Track => api::ActionPlace::Track,
        manifest::ActionPlace::Album => api::ActionPlace::Album,
        manifest::ActionPlace::Artist => api::ActionPlace::Artist,
    }
}

/// The most of a panel a plugin can have drawn, so one that answers with too
/// much costs the page no more than this.
const MAX_BLOCKS: usize = 50;
const MAX_TEXT: usize = 2_000;
const MAX_TRACKS: usize = 100;

/// `text` cut to [`MAX_TEXT`] characters.
fn capped(text: String) -> String {
    match text.char_indices().nth(MAX_TEXT) {
        Some((end, _)) => text[..end].to_string(),
        None => text,
    }
}

fn block_of(block: wit::Block) -> api::PanelBlock {
    match block {
        wit::Block::Heading(text) => api::PanelBlock::Heading(capped(text)),
        wit::Block::Text(text) => api::PanelBlock::Text(capped(text)),
        wit::Block::Tracks(keys) => {
            api::PanelBlock::Tracks(keys.into_iter().take(MAX_TRACKS).collect())
        }
        wit::Block::Action(button) => api::PanelBlock::Action {
            label: capped(button.label),
            action: button.action,
        },
    }
}

/// Plain text for a person, since the generated `Display` is the debug form.
pub fn message(error: &wit::SourceError) -> String {
    match error {
        wit::SourceError::Unsupported(what) => format!("the plugin doesn't support {what}"),
        wit::SourceError::Connectivity => "the plugin could not reach its address".to_string(),
        wit::SourceError::Auth => "the address refused the credentials".to_string(),
        wit::SourceError::InvalidInput(message) | wit::SourceError::Backend(message) => {
            message.clone()
        }
    }
}

/// Why the plugin turned its answers down, with a reason a frontend translates where one fits.
fn rejected(error: &wit::SourceError) -> ApiError {
    let text = message(error);
    match error {
        wit::SourceError::Auth => {
            ApiError::invalid_input(text).because(ErrorReason::CredentialRejected)
        }
        wit::SourceError::Connectivity => {
            ApiError::internal(text).because(ErrorReason::IntegrationUnreachable)
        }
        _ => ApiError::invalid_input(text),
    }
}

/// Fold `values` into what is stored: a secret answered empty keeps the one
/// held, and a key the manifest does not list is refused.
fn merge(
    integration: &manifest::Integration,
    stored: PluginAnswers,
    values: &[FieldValue],
) -> Result<PluginAnswers, ApiError> {
    let mut answers = stored;
    for value in values {
        if value.key == ENABLED {
            answers.insert(ENABLED.to_string(), (value.value == "true").to_string());
            continue;
        }
        let Some(field) = integration.field(&value.key) else {
            return Err(ApiError::invalid_input(format!(
                "the integration has no field {}",
                value.key
            )));
        };
        let typed = value.value.trim();
        if field.kind == manifest::FieldKind::Secret && typed.is_empty() {
            continue;
        }
        answers.insert(field.key.clone(), typed.to_string());
    }
    Ok(answers)
}

/// What one remembered control is stored as, under its `$panel/` key.
#[derive(serde::Serialize, serde::Deserialize)]
struct Remembered {
    section: String,
    control: String,
    value: f32,
    text: String,
}

fn panel_key(section: &str, control: &str) -> String {
    format!("{PANEL_PREFIX}{section}/{control}")
}

/// The controls to put back when an instance opens, from what is stored.
fn setpoints(answers: &PluginAnswers) -> Vec<Setpoint> {
    answers
        .iter()
        .filter(|(key, _)| key.starts_with(PANEL_PREFIX))
        .filter_map(|(_, stored)| serde_json::from_str::<Remembered>(stored).ok())
        .map(|kept| Setpoint {
            section: kept.section,
            control: kept.control,
            value: kept.value,
            text: kept.text,
        })
        .collect()
}

/// Whether a control keeps its value from one run to the next.
fn remembered(kind: &wit::ControlKind) -> bool {
    matches!(
        kind,
        wit::ControlKind::Toggle | wit::ControlKind::Slider(_) | wit::ControlKind::Choice(_)
    )
}

fn panel_kind(kind: wit::ControlKind) -> PanelControlKind {
    match kind {
        wit::ControlKind::Status => PanelControlKind::Status,
        wit::ControlKind::Meter => PanelControlKind::Meter,
        wit::ControlKind::Button => PanelControlKind::Button,
        wit::ControlKind::Toggle => PanelControlKind::Toggle,
        wit::ControlKind::Slider(slider) => PanelControlKind::Slider {
            min: slider.min,
            max: slider.max,
            step: slider.step,
        },
        wit::ControlKind::Choice(options) => PanelControlKind::Choice {
            options: options
                .into_iter()
                .map(|option| ChoiceOption {
                    value: option.value,
                    label: Text::Literal(option.label),
                    unavailable: None,
                })
                .collect(),
        },
    }
}

fn panel_sections(sections: Vec<wit::Section>) -> Vec<PanelSection> {
    sections
        .into_iter()
        .map(|section| PanelSection {
            key: section.key,
            title: section.title,
            controls: section
                .controls
                .into_iter()
                .map(|control| PanelControl {
                    key: control.key,
                    label: control.label,
                    kind: panel_kind(control.kind),
                    value: control.value,
                    text: control.text,
                    quick: control.quick,
                })
                .collect(),
        })
        .collect()
}

/// Whether the plugin shows a panel at all.
fn has_panel(integration: &Integration) -> bool {
    integration
        .plugin()
        .manifest()
        .integration
        .as_ref()
        .is_some_and(|spec| spec.controls)
}

fn plugin_error(error: plugin_host::PluginError) -> ApiError {
    ApiError::internal(error.to_string())
}

#[derive(Default)]
struct LyricsCache {
    map: HashMap<String, server::lyrics::Lyrics>,
    order: VecDeque<String>,
}

impl LyricsCache {
    fn get(&self, key: &str) -> Option<&server::lyrics::Lyrics> {
        self.map.get(key)
    }

    fn insert(&mut self, key: String, value: server::lyrics::Lyrics) {
        if let Some(slot) = self.map.get_mut(&key) {
            *slot = value;
            return;
        }
        while self.map.len() >= MAX_LYRICS_CACHE {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.map.remove(&oldest);
        }
        self.order.push_back(key.clone());
        self.map.insert(key, value);
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

/// Keeps a plugin id marked as validating so `running()` will not re-open an
/// instance on old settings while `set()` awaits `check.validate()`. Notifies
/// listeners on drop unless disarmed after the caller publishes its own update.
struct ValidatingGuard<'a> {
    set: &'a Mutex<HashSet<String>>,
    changed: &'a tokio::sync::watch::Sender<u64>,
    id: String,
    notify_on_drop: bool,
}

impl ValidatingGuard<'_> {
    fn disarm(&mut self) {
        self.notify_on_drop = false;
    }
}

impl Drop for ValidatingGuard<'_> {
    fn drop(&mut self) {
        self.set
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.id);
        if self.notify_on_drop {
            self.changed.send_modify(|v| *v = v.wrapping_add(1));
        }
    }
}

/// The integration plugins turned on, each with one instance kept open.
pub struct PluginIntegrations {
    credentials: CredentialStore,
    running: Mutex<HashMap<String, Arc<Integration>>>,
    /// Per-plugin edit locks so validating one integration never blocks editing another.
    edits: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Plugins currently mid-`validate()` in `set()`, skipped by `running()`.
    validating: Mutex<HashSet<String>>,
    /// Monotonic counter bumped whenever the running set or any plugin's settings/code changes.
    changed: tokio::sync::watch::Sender<u64>,
    /// Bounded lyrics cache found this session, by track key.
    lyrics_found: Mutex<LyricsCache>,
    /// How an integration reaches kopuz, once the session exists.
    bridge: std::sync::RwLock<Option<Arc<dyn plugin_host::Bridge>>>,
}

impl PluginIntegrations {
    pub fn new(credentials: CredentialStore) -> Arc<Self> {
        let (changed, _) = tokio::sync::watch::channel(0u64);
        Arc::new(Self {
            credentials,
            running: Mutex::new(HashMap::new()),
            edits: Mutex::new(HashMap::new()),
            validating: Mutex::new(HashSet::new()),
            changed,
            lyrics_found: Mutex::new(LyricsCache::default()),
            bridge: std::sync::RwLock::new(None),
        })
    }

    pub fn subscribe_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changed.subscribe()
    }

    pub fn notify_changed(&self) {
        self.changed.send_modify(|rev| *rev = rev.wrapping_add(1));
    }

    async fn edit_lock(&self, plugin_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let mutex = {
            let mut map = self.edits.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(
                map.entry(plugin_id.to_string())
                    .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
            )
        };
        mutex.lock_owned().await
    }

    /// Whether `integration` listens to audio and its `audio-if` predicate (if any) currently holds.
    pub fn wants_audio(integration: &Integration) -> bool {
        let plugin = integration.plugin();
        let manifest = plugin.manifest();
        let Some(spec) = manifest.integration.as_ref() else {
            return false;
        };
        spec.listens_to(manifest::Listen::Audio)
            && spec
                .audio_if
                .as_ref()
                .is_none_or(|audio_if| audio_if.holds(integration.settings()))
    }

    /// Let every integration opened from now on reach kopuz through `bridge`,
    /// as far as its manifest allows; the running ones reopen with it.
    pub fn attach_bridge(&self, bridge: Arc<dyn plugin_host::Bridge>) {
        *self.bridge.write().unwrap_or_else(PoisonError::into_inner) = Some(bridge);
        let retired: Vec<_> = self.lock().drain().map(|(_, live)| live).collect();
        retire(retired);
        self.notify_changed();
    }

    fn open(&self, plugin: Arc<Plugin>, settings: Vec<(String, String)>) -> Integration {
        let integration = Integration::new(plugin, settings);
        #[cfg(not(target_os = "android"))]
        let integration = integration.with_browser(crate::sources::plugin_browser());
        match self
            .bridge
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            Some(bridge) => integration.with_bridge(bridge),
            None => integration,
        }
    }

    /// Answer a plugin's fields. Once the answers leave it turned on with
    /// every required field filled, and change what it would run with, the
    /// plugin checks them first, and they are kept only if it accepts them.
    pub async fn set(&self, id: &str, values: &[FieldValue]) -> Result<IntegrationInfo, ApiError> {
        let plugin = plugin_of(id).ok_or_else(|| ApiError::not_found("no such integration"))?;
        let _edit = self.edit_lock(plugin.id()).await;
        let integration = spec(plugin.manifest());
        let stored = self.credentials.snapshot().plugin(plugin.id());
        // If a previous `forget()` could not clear `plugin_store`, complete that cleanup
        // before opening or validating the plugin again.
        if stored.contains_key(PENDING_STORE_CLEAR) {
            let bridge = self
                .bridge
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            if let Some(bridge) = bridge {
                bridge
                    .store_trim(plugin.id().to_string(), 0)
                    .await
                    .map_err(|error| {
                        ApiError::internal(format!(
                            "could not finish clearing previous plugin store: {error}"
                        ))
                    })?;
            }
            let pid = plugin.id().to_string();
            let _ = self
                .credentials
                .update(move |credentials| {
                    if let Some(entry) = credentials.plugins.get_mut(&pid) {
                        entry.remove(PENDING_STORE_CLEAR);
                    }
                })
                .await;
        }
        let answers = merge(integration, stored.clone(), values)?;
        let wanted = settings(integration, &answers);
        let unchanged = runs(integration, &stored) && settings(integration, &stored) == wanted;
        let mut checked = None;
        let mut validating_guard = None;
        if runs(integration, &answers) && !unchanged {
            // Mark validating BEFORE dropping `old` so concurrent `running()` calls cannot
            // re-instantiate the old copy while single-client hubs are validating.
            self.validating
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(plugin.id().to_string());
            validating_guard = Some(ValidatingGuard {
                set: &self.validating,
                changed: &self.changed,
                id: plugin.id().to_string(),
                notify_on_drop: true,
            });
            // A hub that takes one client at a time is busy while the copy on the old answers runs.
            let old = self.lock().remove(plugin.id());
            if let Some(old) = old {
                old.close().await;
            }
            let check = self.open(Arc::clone(&plugin), wanted);
            // The copy that checks keeps running, so it opens with the panel's values too.
            check.restore(setpoints(&answers));
            let check = Arc::new(check);
            match check.validate().await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    return Err(rejected(&error));
                }
                Err(error) => {
                    return Err(ApiError::internal(error.to_string()));
                }
            }
            checked = Some(check);
        }
        let plugin_id = plugin.id().to_string();
        let non_panel: Vec<(String, String)> = answers
            .into_iter()
            .filter(|(k, _)| !k.starts_with(PANEL_PREFIX) && k != PENDING_STORE_CLEAR)
            .collect();
        let held = self
            .credentials
            .update(move |credentials| {
                let entry = credentials.plugins.entry(plugin_id).or_default();
                entry.retain(|k, _| k.starts_with(PANEL_PREFIX));
                for (k, v) in non_panel {
                    entry.insert(k, v);
                }
            })
            .await
            .map_err(|error| ApiError::internal(format!("database error: {error}")))?;
        self.forget_found();
        // The copy that checked stays connected and runs from here.
        if let Some(check) = checked {
            check.restore(setpoints(&held.plugin(plugin.id())));
            self.lock().insert(plugin.id().to_string(), check);
        }
        if let Some(mut guard) = validating_guard {
            guard.disarm();
        }
        self.running();
        self.notify_changed();
        Ok(info(&plugin, &held))
    }

    /// What the plugins turned on offer to run, in their manifests' order.
    pub fn actions(&self) -> Vec<api::PluginAction> {
        let mut running = self.running();
        running.sort_by(|a, b| a.plugin().id().cmp(b.plugin().id()));
        running
            .iter()
            .flat_map(|integration| {
                let plugin = integration.plugin();
                spec(plugin.manifest())
                    .actions
                    .iter()
                    .map(|action| api::PluginAction {
                        plugin: plugin.id().to_string(),
                        id: action.id.clone(),
                        label: action.label.clone(),
                        places: action.places.iter().map(|place| place_of(*place)).collect(),
                        ask: action.ask.clone(),
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Run `plugin`'s action `id` on `target`, if it is turned on, lists the
    /// action, and offers it where `target` came from.
    pub async fn run_action(
        &self,
        plugin: &str,
        id: &str,
        target: api::ActionTarget,
        input: Option<String>,
    ) -> Result<Option<String>, ApiError> {
        let integration = self
            .running()
            .into_iter()
            .find(|integration| integration.plugin().id() == plugin)
            .ok_or_else(|| ApiError::not_found("that plugin is not turned on"))?;
        let manifest = integration.plugin();
        let action = spec(manifest.manifest())
            .actions
            .iter()
            .find(|action| action.id == id)
            .ok_or_else(|| ApiError::not_found("the plugin has no such action"))?;
        let wanted = match &target {
            api::ActionTarget::None => manifest::ActionPlace::Palette,
            api::ActionTarget::Tracks(_) => manifest::ActionPlace::Track,
            api::ActionTarget::Album(_) => manifest::ActionPlace::Album,
            api::ActionTarget::Artist(_) => manifest::ActionPlace::Artist,
        };
        if !action.places.contains(&wanted) {
            return Err(ApiError::invalid_input("the action is not offered there"));
        }
        let target = match target {
            api::ActionTarget::None => wit::ActionTarget::None,
            api::ActionTarget::Tracks(keys) => wit::ActionTarget::Tracks(keys),
            api::ActionTarget::Album(album) => wit::ActionTarget::Album(album),
            api::ActionTarget::Artist(artist) => wit::ActionTarget::Artist(artist),
        };
        match integration.run_action(id, &target, input.as_deref()).await {
            Ok(Ok(message)) => Ok(message),
            Ok(Err(message)) => Err(ApiError::invalid_input(message)),
            Err(error) => Err(ApiError::internal(error.to_string())),
        }
    }

    /// What the plugins turned on draw, in their manifests' order.
    pub fn panels(&self) -> Vec<api::PluginPanel> {
        let mut running = self.running();
        running.sort_by(|a, b| a.plugin().id().cmp(b.plugin().id()));
        running
            .iter()
            .flat_map(|integration| {
                let plugin = integration.plugin();
                spec(plugin.manifest())
                    .panels
                    .iter()
                    .map(|panel| api::PluginPanel {
                        plugin: plugin.id().to_string(),
                        id: panel.id.clone(),
                        title: panel.title.clone(),
                        places: panel
                            .places
                            .iter()
                            .map(|place| match place {
                                manifest::PanelPlace::Album => api::PanelPlace::Album,
                                manifest::PanelPlace::Artist => api::PanelPlace::Artist,
                                manifest::PanelPlace::NowPlaying => api::PanelPlace::NowPlaying,
                            })
                            .collect(),
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Ask `plugin` to draw its panel `id` for `target`, if it is turned on
    /// and draws that panel on that kind of page.
    pub async fn render_panel(
        &self,
        plugin: &str,
        id: &str,
        target: api::PanelTarget,
    ) -> Result<Vec<api::PanelBlock>, ApiError> {
        let integration = self
            .running()
            .into_iter()
            .find(|integration| integration.plugin().id() == plugin)
            .ok_or_else(|| ApiError::not_found("that plugin is not turned on"))?;
        let owner = integration.plugin();
        let panel = spec(owner.manifest())
            .panels
            .iter()
            .find(|panel| panel.id == id)
            .ok_or_else(|| ApiError::not_found("the plugin has no such panel"))?;
        let (wanted, target) = match target {
            api::PanelTarget::Album(album) => {
                (manifest::PanelPlace::Album, wit::PanelTarget::Album(album))
            }
            api::PanelTarget::Artist(artist) => (
                manifest::PanelPlace::Artist,
                wit::PanelTarget::Artist(artist),
            ),
            api::PanelTarget::Track(track) => (
                manifest::PanelPlace::NowPlaying,
                wit::PanelTarget::Track(track),
            ),
        };
        if !panel.places.contains(&wanted) {
            return Err(ApiError::invalid_input("the panel is not drawn there"));
        }
        match integration.render_panel(id, &target).await {
            Ok(Ok(blocks)) => Ok(blocks.into_iter().take(MAX_BLOCKS).map(block_of).collect()),
            Ok(Err(message)) => Err(ApiError::invalid_input(message)),
            Err(error) => Err(ApiError::internal(error.to_string())),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Integration>>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forget every answer, which turns the plugin off.
    pub async fn clear(&self, id: &str) -> Result<(), ApiError> {
        let plugin = plugin_of(id).ok_or_else(|| ApiError::not_found("no such integration"))?;
        self.forget(plugin.id()).await
    }

    /// Drop what plugins found, once one is set up anew or turned off.
    fn forget_found(&self) {
        self.lyrics_found
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// Forget every answer for the plugin `id`, loaded or not, so an
    /// uninstalled plugin leaves no secret or stored state behind and a reinstall
    /// starts turned off.
    pub async fn forget(&self, id: &str) -> Result<(), ApiError> {
        let _edit = self.edit_lock(id).await;
        // Take the live integration out of the running map and await its close BEFORE
        // clearing `plugin_store` so no in-flight plugin call can write rows afterwards.
        let retired = self.lock().remove(id);
        if let Some(live) = retired {
            live.close().await;
        }
        let plugin_id = id.to_string();
        self.credentials
            .update(move |credentials| {
                credentials.plugins.remove(&plugin_id);
            })
            .await
            .map_err(|error| ApiError::internal(format!("database error: {error}")))?;
        let bridge = self
            .bridge
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut store_err = None;
        if let Some(bridge) = bridge
            && let Err(error) = bridge.store_trim(id.to_string(), 0).await
        {
            tracing::warn!(plugin = %id, %error, "could not clear plugin_store rows on forget");
            let pid = id.to_string();
            let _ = self
                .credentials
                .update(move |credentials| {
                    credentials
                        .plugins
                        .entry(pid)
                        .or_default()
                        .insert(PENDING_STORE_CLEAR.to_string(), "1".to_string());
                })
                .await;
            store_err = Some(error);
        }
        self.forget_found();
        self.running();
        self.notify_changed();
        if let Some(error) = store_err {
            return Err(ApiError::internal(format!(
                "could not clear plugin store for {id}: {error}"
            )));
        }
        Ok(())
    }

    /// Words for `track` from the first plugin that provides lyrics and has
    /// some, asked one after another. A plugin that fails, is too slow or
    /// answers with nothing usable is passed over. What is found is kept until
    /// any plugin's answers change, so a plugin turned off takes its words with it.
    pub async fn lyrics(&self, track: &wit::Song) -> Option<server::lyrics::Lyrics> {
        if let Some(kept) = self
            .lyrics_found
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&track.key)
        {
            return Some(kept.clone());
        }
        let providers = self.running().into_iter().filter(|integration| {
            spec(integration.plugin().manifest()).provides(manifest::Provide::Lyrics)
        });
        for integration in providers {
            let plugin = integration.plugin().id().to_string();
            // The host gives up on a slow one itself, and drops the instance it left mid-call.
            let found = match integration.lyrics(track).await {
                Ok(Ok(found)) => found,
                Ok(Err(message)) => {
                    tracing::warn!(%plugin, %message, "a lyrics plugin failed");
                    continue;
                }
                Err(error) => {
                    tracing::warn!(%plugin, %error, "a lyrics plugin failed");
                    continue;
                }
            };
            let usable = found.and_then(|found| match found {
                wit::FoundLyrics::Plain(text) => {
                    let text = text.trim();
                    (!text.is_empty()).then(|| server::lyrics::Lyrics::Plain(text.to_string()))
                }
                wit::FoundLyrics::Lrc(text) => server::lyrics::from_lrc(&text),
            });
            if let Some(lyrics) = usable {
                tracing::debug!(%plugin, "lyrics from a plugin");
                self.lyrics_found
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(track.key.clone(), lyrics.clone());
                return Some(lyrics);
            }
        }
        None
    }

    /// Library keys to play after `seed` from the first plugin that provides
    /// radio and has some, asked one after another, `recent` left out.
    pub async fn radio(&self, seed: &wit::Song, recent: &[String]) -> Vec<String> {
        let providers = self.running().into_iter().filter(|integration| {
            spec(integration.plugin().manifest()).provides(manifest::Provide::Radio)
        });
        for integration in providers {
            let plugin = integration.plugin().id().to_string();
            match integration.radio(seed, recent).await {
                Ok(Ok(keys)) => {
                    let keys: Vec<String> = keys
                        .into_iter()
                        .filter(|key| !key.is_empty() && *key != seed.key && !recent.contains(key))
                        .take(RADIO_MAX)
                        .collect();
                    if !keys.is_empty() {
                        tracing::debug!(%plugin, tracks = keys.len(), "radio from a plugin");
                        return keys;
                    }
                }
                Ok(Err(message)) => tracing::warn!(%plugin, %message, "a radio plugin failed"),
                Err(error) => tracing::warn!(%plugin, %error, "a radio plugin failed"),
            }
        }
        Vec::new()
    }

    /// How to go from `outgoing` into `incoming`, from the first plugin that
    /// provides transitions and has a whole plan, asked one after another. A
    /// plan that fails the host's checks is passed over like a failure.
    pub async fn transition(
        &self,
        outgoing: &wit::Song,
        incoming: &wit::Song,
    ) -> crate::transition::TransitionAnswer {
        let providers = self.running().into_iter().filter(|integration| {
            spec(integration.plugin().manifest()).provides(manifest::Provide::Transitions)
        });
        // The first whole plan wins; the soonest ask-again of the plugins asked counts.
        let mut answer = crate::transition::TransitionAnswer::default();
        for integration in providers {
            let plugin = integration.plugin().id().to_string();
            match integration.transition(outgoing, incoming).await {
                Ok(Ok(found)) => {
                    let again = found
                        .again_ms
                        .map(|ms| std::time::Duration::from_millis(ms.into()));
                    answer.again = match (answer.again, again) {
                        (Some(held), Some(new)) => Some(held.min(new)),
                        (held, new) => held.or(new),
                    };
                    let Some(plan) = found.plan else {
                        continue;
                    };
                    match plugin_host::transition::check(&plan) {
                        Ok(()) => {
                            answer.plan = Some(plan.into());
                            return answer;
                        }
                        Err(error) => {
                            tracing::warn!(%plugin, %error, "a transition plugin's plan was not whole")
                        }
                    }
                }
                Ok(Err(message)) => {
                    tracing::warn!(%plugin, %message, "a transition plugin failed")
                }
                Err(error) => tracing::warn!(%plugin, %error, "a transition plugin failed"),
            }
        }
        answer
    }

    /// Whether a running plugin that provides transitions reads audio, as
    /// its settings stand: one whose `audio-if` setting is off does not.
    pub fn transitions_read_audio(&self) -> bool {
        self.running().iter().any(|integration| {
            let plugin = integration.plugin();
            let manifest = plugin.manifest();
            let integration_spec = spec(manifest);
            let switched_on = integration_spec
                .audio_if
                .as_ref()
                .is_none_or(|audio_if| audio_if.holds(integration.settings()));
            integration_spec.provides(manifest::Provide::Transitions)
                && manifest.permissions.reads_audio()
                && switched_on
        })
    }

    /// The running integration `id` names.
    fn running_one(&self, id: &str) -> Result<Arc<Integration>, ApiError> {
        let plugin = plugin_of(id).ok_or_else(|| ApiError::not_found("no such integration"))?;
        self.running()
            .into_iter()
            .find(|live| live.plugin().id() == plugin.id())
            .ok_or_else(|| ApiError::invalid_input("the integration is not running"))
    }

    /// What the running integration `id` shows now.
    pub async fn controls(&self, id: &str) -> Result<IntegrationPanel, ApiError> {
        let live = self.running_one(id)?;
        let sections = live.panel().await.map_err(plugin_error)?;
        Ok(IntegrationPanel {
            id: id.to_string(),
            name: Text::Literal(live.plugin().manifest().name.clone()),
            sections: panel_sections(sections),
        })
    }

    /// What every running integration that has a panel shows now. One that
    /// does not answer is left out, so it cannot hide the others.
    pub async fn all_controls(&self) -> Vec<IntegrationPanel> {
        let asked = self
            .running()
            .into_iter()
            .filter(|live| has_panel(live))
            .map(|live| async move {
                let id = format!("{ID_PREFIX}{}", live.plugin().id());
                match live.panel().await {
                    Ok(sections) => Some(IntegrationPanel {
                        id,
                        name: Text::Literal(live.plugin().manifest().name.clone()),
                        sections: panel_sections(sections),
                    }),
                    Err(error) => {
                        tracing::warn!(%id, %error, "an integration showed no panel");
                        None
                    }
                }
            });
        let mut panels: Vec<IntegrationPanel> = futures_util::future::join_all(asked)
            .await
            .into_iter()
            .flatten()
            .collect();
        panels.sort_by(|a, b| a.id.cmp(&b.id));
        panels
    }

    /// Pass a changed control to the plugin. A toggle, slider or choice is
    /// kept once the plugin took it, and put back whenever it opens again.
    pub async fn act(
        &self,
        id: &str,
        section: &str,
        control: &str,
        value: f32,
        text: &str,
    ) -> Result<(), ApiError> {
        let live = self.running_one(id)?;
        let plugin_id = live.plugin().id().to_string();
        let _edit = self.edit_lock(&plugin_id).await;
        match live.act(section, control, value, text).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => return Err(rejected(&error)),
            Err(error) => return Err(plugin_error(error)),
        }
        let shown = live.panel().await.map_err(plugin_error)?;
        let valid_panel_keys: HashSet<String> = shown
            .iter()
            .flat_map(|shown_section| {
                shown_section
                    .controls
                    .iter()
                    .filter(|shown_ctrl| remembered(&shown_ctrl.kind))
                    .map(move |shown_ctrl| panel_key(&shown_section.key, &shown_ctrl.key))
            })
            .collect();
        let key = panel_key(section, control);
        let keeps = valid_panel_keys.contains(&key);
        let kept = if keeps {
            Some(
                serde_json::to_string(&Remembered {
                    section: section.to_string(),
                    control: control.to_string(),
                    value,
                    text: text.to_string(),
                })
                .map_err(|error| ApiError::internal(error.to_string()))?,
            )
        } else {
            None
        };
        let pid = plugin_id.clone();
        let held = self
            .credentials
            .update(move |credentials| {
                let entry = credentials.plugins.entry(pid).or_default();
                // Prune dynamic $panel/* setpoints that no longer exist on the plugin's panel.
                entry.retain(|k, _| !k.starts_with(PANEL_PREFIX) || valid_panel_keys.contains(k));
                if let Some(kept) = kept {
                    entry.insert(key, kept);
                }
            })
            .await
            .map_err(|error| ApiError::internal(format!("database error: {error}")))?;
        live.restore(setpoints(&held.plugin(&plugin_id)));
        Ok(())
    }

    /// The running integrations, brought in step with the registry and the
    /// answers first: a new build of a plugin is swapped in, changed answers
    /// reopen it, and one turned off or no longer loaded is closed.
    pub fn running(&self) -> Vec<Arc<Integration>> {
        let credentials = self.credentials.snapshot();
        let validating = self
            .validating
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut running = self.lock();
        let mut kept = HashMap::new();
        let mut retired = Vec::new();
        let mut changed = false;
        let mut swapped = false;
        for plugin in loaded() {
            if validating.contains(plugin.id()) {
                continue;
            }
            let integration = spec(plugin.manifest());
            let answers = credentials.plugin(plugin.id());
            if !runs(integration, &answers) {
                continue;
            }
            let wanted = settings(integration, &answers);
            let live = match running.remove(plugin.id()) {
                Some(live) if live.settings() == wanted.as_slice() && !live.is_closed() => {
                    if !Arc::ptr_eq(&live.plugin(), &plugin) {
                        live.swap(Arc::clone(&plugin));
                        changed = true;
                        swapped = true;
                    }
                    live
                }
                old => {
                    retired.extend(old);
                    let live = self.open(Arc::clone(&plugin), wanted);
                    live.restore(setpoints(&answers));
                    changed = true;
                    Arc::new(live)
                }
            };
            kept.insert(plugin.id().to_string(), live);
        }
        if !running.is_empty() {
            changed = true;
            retired.extend(running.drain().map(|(_, live)| live));
        }
        *running = kept;
        // By id, so a plugin asked before another for lyrics or radio is always asked first.
        let mut current: Vec<(&String, &Arc<Integration>)> = running.iter().collect();
        current.sort_by_key(|(id, _)| *id);
        let current = current
            .into_iter()
            .map(|(_, live)| Arc::clone(live))
            .collect();
        drop(running);
        if swapped {
            self.forget_found();
        }
        if changed {
            self.notify_changed();
        }
        retire(retired);
        current
    }
}

/// Close what no longer runs, so a queue still holding one cannot keep its
/// connection open. Without a runtime nothing was ever opened to close.
fn retire(retired: Vec<Arc<Integration>>) {
    if retired.is_empty() {
        return;
    }
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        runtime.spawn(async move {
            for integration in retired {
                integration.close().await;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lights() -> manifest::Integration {
        Manifest::parse(
            r#"
            id = "lights"
            name = "Lights"
            version = "0.1.0"
            api = "0.2"

            [integration]
            server = "url"

            [[integration.field]]
            key = "url"
            label = "Address"
            kind = "url"
            default = "ws://127.0.0.1:12345"
            required = true

            [[integration.field]]
            key = "token"
            label = "Token"
            kind = "secret"
            required = true

            [[integration.field]]
            key = "strobe"
            label = "Strobe"
            kind = "toggle"
            "#,
        )
        .expect("manifest")
        .integration
        .expect("an integration")
    }

    fn answer(key: &str, value: &str) -> FieldValue {
        FieldValue::new(key, value)
    }

    #[test]
    fn a_default_answers_until_the_person_types_and_a_secret_never_has_one() {
        let integration = lights();
        let opened = settings(&integration, &PluginAnswers::new());
        assert_eq!(
            opened,
            vec![
                ("url".to_string(), "ws://127.0.0.1:12345".to_string()),
                ("token".to_string(), String::new()),
                ("strobe".to_string(), "false".to_string()),
            ]
        );
        assert!(!complete(&integration, &opened), "the token is required");
    }

    #[test]
    fn it_runs_only_once_turned_on_with_every_required_field_filled() {
        let integration = lights();
        let token = merge(
            &integration,
            PluginAnswers::new(),
            &[answer("token", "hunter2")],
        )
        .expect("merged");
        assert!(!runs(&integration, &token), "not turned on yet");
        let on = merge(&integration, token, &[answer(ENABLED, "true")]).expect("merged");
        assert!(runs(&integration, &on));
        let emptied = merge(&integration, on.clone(), &[answer("url", "  ")]).expect("merged");
        assert!(
            runs(&integration, &emptied),
            "an emptied address falls back to its default"
        );
        let off = merge(&integration, on, &[answer(ENABLED, "false")]).expect("merged");
        assert!(!runs(&integration, &off));
    }

    #[test]
    fn a_required_secret_gates_running_while_an_optional_secret_does_not() {
        let integration = lights();
        let on_without_secret = PluginAnswers::from([(ENABLED.to_string(), "true".to_string())]);
        assert!(!runs(&integration, &on_without_secret));
        let on_with_secret = PluginAnswers::from([
            (ENABLED.to_string(), "true".to_string()),
            ("token".to_string(), "hunter2".to_string()),
        ]);
        assert!(runs(&integration, &on_with_secret));
        let optional = Manifest::parse(
            "id = \"x\"\nname = \"X\"\nversion = \"0.1.0\"\napi = \"0.2\"\n[integration]\n\
             [[integration.field]]\nkey = \"token\"\nlabel = \"Token\"\nkind = \"secret\"\n",
        )
        .expect("manifest")
        .integration
        .expect("integration");
        assert!(
            runs(&optional, &on_without_secret),
            "an optional secret left empty still allows running"
        );
    }

    #[test]
    fn wants_audio_respects_audio_if_predicate() {
        let manifest = Manifest::parse(
            "id = \"viz\"\nname = \"Viz\"\nversion = \"0.1.0\"\napi = \"0.2\"\n\
             [permissions]\naudio = \"read\"\n\
             [integration]\nlistens = [\"audio\"]\n\
             [integration.audio-if]\nfield = \"mode\"\nvalues = [\"live\"]\n\
             [[integration.field]]\nkey = \"mode\"\nlabel = \"Mode\"\nkind = \"choice\"\n\
             [[integration.field.options]]\nvalue = \"off\"\nlabel = \"Off\"\n\
             [[integration.field.options]]\nvalue = \"live\"\nlabel = \"Live\"\n",
        )
        .unwrap();
        let plugin = Arc::new(Plugin::new(
            manifest,
            plugin_host::Code::Native,
            plugin_host::Origin::Installed,
        ));
        let off = Integration::new(Arc::clone(&plugin), vec![("mode".into(), "off".into())]);
        assert!(!PluginIntegrations::wants_audio(&off));
        let live = Integration::new(plugin, vec![("mode".into(), "live".into())]);
        assert!(PluginIntegrations::wants_audio(&live));
    }

    #[test]
    fn lyrics_cache_evicts_oldest_entries_at_capacity() {
        let mut cache = LyricsCache::default();
        for i in 0..(MAX_LYRICS_CACHE + 5) {
            cache.insert(
                format!("track-{i}"),
                server::lyrics::Lyrics::Plain(format!("words-{i}")),
            );
        }
        assert_eq!(cache.map.len(), MAX_LYRICS_CACHE);
        assert!(cache.get("track-0").is_none());
        assert!(
            cache
                .get(&format!("track-{}", MAX_LYRICS_CACHE + 4))
                .is_some()
        );
    }

    #[test]
    fn an_empty_secret_keeps_the_stored_one_and_an_unknown_key_is_refused() {
        let integration = lights();
        let stored = PluginAnswers::from([("token".to_string(), "hunter2".to_string())]);
        let kept = merge(&integration, stored, &[answer("token", "")]).expect("merged");
        assert_eq!(kept.get("token").map(String::as_str), Some("hunter2"));
        assert!(merge(&integration, kept, &[answer("color", "red")]).is_err());
    }
}
