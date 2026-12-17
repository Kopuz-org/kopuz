//! `kopuz-plugin.toml`: what a plugin is, what it may reach and what each of
//! its services supports.

use serde::Deserialize;

pub const SUPPORTED_API: &[&str] = &["0.2"];

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// An installed plugin with a bundled plugin's id replaces it.
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default, rename = "service")]
    pub services: Vec<Service>,
    /// What a plugin that is not a source adds. A plugin is one or the other.
    #[serde(default)]
    pub integration: Option<Integration>,
}

/// A plugin that is not a source, set up from the fields it lists.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Integration {
    /// The `url` field whose host `$server` names. Like a source's server, it
    /// may be on this machine or its network, since the person typed it.
    #[serde(default)]
    pub server: Option<String>,
    /// An SVG path in a 24x24 box.
    #[serde(default)]
    pub icon: Option<String>,
    /// What the host tells it as it happens; nothing it does not list.
    #[serde(default)]
    pub listens: Vec<Listen>,
    /// What kopuz may ask it for, beside its own sources.
    #[serde(default)]
    pub provides: Vec<Provide>,
    /// How often a plugin that listens to `tick` is called, in milliseconds.
    #[serde(default = "default_tick_ms")]
    pub tick_ms: u32,
    /// Whether it shows live controls in its settings: asked what to show,
    /// and told when the person changes one.
    #[serde(default)]
    pub controls: bool,
    #[serde(default, rename = "field")]
    pub fields: Vec<Field>,
    /// The setting that turns its audio reading on; none for always.
    #[serde(default)]
    pub audio_if: Option<AudioIf>,
    /// Buttons the app shows for it, in the order listed.
    #[serde(default, rename = "action")]
    pub actions: Vec<Action>,
    /// Sections it draws on the app's pages, in the order listed.
    #[serde(default, rename = "panel")]
    pub panels: Vec<Panel>,
}

/// A section the plugin fills, at the bottom of the pages it lists.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Panel {
    pub id: String,
    pub title: String,
    pub places: Vec<PanelPlace>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PanelPlace {
    Album,
    Artist,
    /// A tab beside the queue and the lyrics, following what plays.
    NowPlaying,
}

/// Something the person can choose to run, where the app offers it.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Action {
    pub id: String,
    pub label: String,
    pub places: Vec<ActionPlace>,
    /// Asked of the person before it runs, such as "Describe the music";
    /// their answer is the action's input.
    #[serde(default)]
    pub ask: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ActionPlace {
    /// The command palette, run on nothing in particular.
    Palette,
    /// A track's menu and a selection's, run on their tracks.
    Track,
    /// An album's menu, run on the album.
    Album,
    /// An artist's menu, run on the artist.
    Artist,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Listen {
    /// A track starting, pausing, resuming, seeking or stopping.
    Playback,
    /// How loud the music is and where its beats fall, many times a second.
    Audio,
    /// A call every `tick-ms`, to look for what the plugin waits on.
    Tick,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Provide {
    /// Words for a track kopuz's own lyric sources have none for.
    Lyrics,
    /// What plays when the queue runs out, with autoplay on.
    Radio,
    /// How one track goes into the next.
    Transitions,
}

/// The shortest `tick-ms` a manifest may ask for.
pub const MIN_TICK_MS: u32 = 100;

fn default_tick_ms() -> u32 {
    1_000
}

impl Default for Integration {
    fn default() -> Self {
        Self {
            server: None,
            icon: None,
            listens: Vec::new(),
            provides: Vec::new(),
            tick_ms: default_tick_ms(),
            fields: Vec::new(),
            audio_if: None,
            actions: Vec::new(),
            panels: Vec::new(),
            controls: false,
        }
    }
}

/// One thing the person fills in, in the order the settings page shows it.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Field {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub kind: FieldKind,
    #[serde(default)]
    pub help: Option<String>,
    #[serde(default)]
    pub placeholder: Option<String>,
    /// What a new setup starts with; never shown for a secret.
    #[serde(default)]
    pub default: Option<String>,
    /// What a new setup starts with on a phone instead, e.g. to spare its
    /// battery.
    #[serde(default)]
    pub default_phone: Option<String>,
    #[serde(default)]
    pub required: bool,
    /// The values a `choice` field takes.
    #[serde(default)]
    pub options: Vec<FieldOption>,
}

impl Field {
    /// The default for this device: `default_phone` on a phone, else `default`.
    pub fn default_here(&self) -> Option<&String> {
        let phone = cfg!(target_os = "android");
        match &self.default_phone {
            Some(default) if phone => Some(default),
            _ => self.default.as_ref(),
        }
    }
}

/// Reads audio only while the field `field` holds one of `values`: a plugin
/// whose audio work a setting can turn off, so kopuz fetches no tracks ahead
/// for it then.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AudioIf {
    pub field: String,
    pub values: Vec<String>,
}

impl AudioIf {
    /// Whether `settings` (key, value) turn the audio work on.
    pub fn holds(&self, settings: &[(String, String)]) -> bool {
        settings
            .iter()
            .any(|(key, value)| *key == self.field && self.values.contains(value))
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum FieldKind {
    #[default]
    Text,
    /// Kept with the daemon's credentials and never sent back out.
    Secret,
    Url,
    Toggle,
    Choice,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FieldOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Permissions {
    /// `$server` is the configured server's host; `*.example.com` also
    /// matches `example.com`.
    #[serde(default)]
    pub network: Vec<String>,
    /// The folders the person picked for a source, read-only. The Plugins page
    /// warns before such a plugin is installed.
    #[serde(default)]
    pub folders: FolderAccess,
    /// Whether an integration may play, pause, skip and queue. The Plugins
    /// page says so before it is installed.
    #[serde(default)]
    pub playback: PlaybackAccess,
    /// Whether an integration may read the library: its tracks, playlists
    /// and favorites. The Plugins page says so before it is installed.
    #[serde(default)]
    pub library: LibraryAccess,
    /// Whether an integration may read decoded audio of library tracks.
    /// The Plugins page says so before it is installed.
    #[serde(default)]
    pub audio: AudioAccess,
    /// Whether an integration may keep a small store of its own across
    /// restarts.
    #[serde(default)]
    pub storage: StorageAccess,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum LibraryAccess {
    #[default]
    None,
    Read,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum AudioAccess {
    #[default]
    None,
    Read,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum StorageAccess {
    #[default]
    None,
    Own,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PlaybackAccess {
    #[default]
    None,
    Control,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum FolderAccess {
    #[default]
    None,
    Read,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Service {
    pub id: String,
    #[serde(default)]
    pub capabilities: Capabilities,
    /// How a service of the plugin's own is shown; a built-in one keeps the
    /// host's.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    /// An SVG path in a 24x24 box.
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub sign_in: SignIn,
    /// A hosted service's one address; none asks for one.
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SignIn {
    #[default]
    None,
    /// Exchanged by the plugin's `login`.
    Password,
    /// The plugin's `login` runs with the `browser` import answering, and
    /// with no username or password.
    Browser,
}

/// Every flag defaults to off.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct Capabilities {
    pub edit_tags: bool,
    pub delete_from_disk: bool,
    pub scan_folders: bool,
    pub folders: bool,
    pub browse_folders: bool,
    pub external_devices: bool,
    pub browser_playback: bool,
    pub accounts: bool,
    pub sync: bool,
    pub downloads: bool,
    pub uploads: bool,
    pub storage_quota: bool,
    pub discover: bool,
    pub dont_recommend: bool,
    pub music_videos: bool,
    pub radio: Vec<RadioSeed>,
    pub play_queue: bool,
    pub playlists: PlaylistOps,
    pub artist_view: ArtistView,
    pub favorites_sync: FavoritesSync,
    pub account_avatar: bool,
    pub stream_quality: bool,
    pub explicit_flags: bool,
    pub watch_history: bool,
    pub complete_play_history: bool,
    pub library_actions: Vec<LibraryAction>,
    pub ratings: bool,
    pub artist_info: bool,
    pub radio_stations: bool,
    pub sonic_path: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum RadioSeed {
    Track,
    Playlist,
    Search,
    Album,
    Artist,
    Tracks,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PlaylistOps {
    #[default]
    None,
    AddRemove,
    Reorder,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ArtistView {
    #[default]
    Library,
    Remote,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum FavoritesSync {
    #[default]
    Instant,
    Paginated,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum LibraryAction {
    Rate,
    Follow,
    Save,
    RemoveFromHistory,
    PlaylistDetails,
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("the manifest is not valid: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("the plugin targets API {0}, which this version of kopuz does not run")]
    UnsupportedApi(String),
    #[error("the manifest has no id")]
    MissingId,
    #[error("the manifest lists service `{0}` twice")]
    DuplicateService(String),
    #[error(
        "the manifest lists `{0}` as a host, but it is an address; name the configured server as `$server`"
    )]
    NamesAddress(String),
    #[error(
        "the manifest lists `{0}` as a host, but `$` entries are the host's own markers; only `$server` is a host"
    )]
    ReservedHost(String),
    #[error("a plugin is a source or an integration, and this manifest lists both")]
    SourceAndIntegration,
    #[error("the integration lists field `{0}` twice")]
    DuplicateField(String),
    #[error("the integration's server is `{0}`, which is not one of its url fields")]
    NoServerField(String),
    #[error("the integration's choice field `{0}` has no options")]
    NoOptions(String),
    #[error("the id `{0}` may only hold letters, digits, `-`, `_` and `.`, and not start with `.`")]
    BadId(String),
    #[error("an integration field has a blank key or label")]
    BlankField,
    #[error("the integration field `{0}` starts with `$`, which kopuz keeps for its own")]
    ReservedField(String),
    #[error("the integration field `{0}` lists options but is no choice")]
    OptionsOutsideChoice(String),
    #[error("the integration's choice field `{0}` lists an option twice")]
    DuplicateOption(String),
    #[error("the integration's secret field `{0}` has a default, which a secret may not")]
    SecretDefault(String),
    #[error("`audio-if` names `{0}`, which is no field, or values it cannot take")]
    BadAudioIf(String),
    #[error("the integration field `{0}` has a default it cannot take")]
    BadDefault(String),
    #[error("an integration may not read the folders picked for sources")]
    IntegrationReadsFolders,
    #[error("the manifest reaches `$server`, but its integration names no server field")]
    NoServer,
    #[error("the integration ticks every {0} ms; the shortest is {MIN_TICK_MS}")]
    TickTooShort(u32),
    #[error("only an integration may control playback")]
    SourceControlsPlayback,
    #[error("only an integration may read the library")]
    SourceReadsLibrary,
    #[error("only an integration may read audio")]
    SourceReadsAudio,
    #[error("only an integration may keep a store")]
    SourceKeepsStorage,
    #[error("the integration lists action `{0}` twice")]
    DuplicateAction(String),
    #[error("the integration's action `{0}` is offered nowhere")]
    ActionWithoutPlace(String),
    #[error("the action `{0}` has a blank id, label or question")]
    BlankAction(String),
    #[error("the integration lists panel `{0}` twice")]
    DuplicatePanel(String),
    #[error("the integration's panel `{0}` is drawn nowhere")]
    PanelWithoutPlace(String),
    #[error("the panel `{0}` has a blank id or title")]
    BlankPanel(String),
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let manifest: Manifest = toml::from_str(text)?;
        if manifest.id.trim().is_empty() {
            return Err(ManifestError::MissingId);
        }
        // The id names the plugin's directory and keys its answers in the database.
        if manifest.id.starts_with('.')
            || !manifest
                .id
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_.".contains(character))
        {
            return Err(ManifestError::BadId(manifest.id));
        }
        if !SUPPORTED_API.contains(&manifest.api.as_str()) {
            return Err(ManifestError::UnsupportedApi(manifest.api));
        }
        for host in &manifest.permissions.network {
            // A grant marker such as `$library:read` must not pass as a host,
            // or an update could trade one for the permission unseen.
            if host.trim().starts_with('$') && host.trim() != SERVER_HOST {
                return Err(ManifestError::ReservedHost(host.clone()));
            }
            if let Some(address) = address_literal(host) {
                return Err(ManifestError::NamesAddress(address));
            }
        }
        let mut seen = std::collections::HashSet::new();
        for service in &manifest.services {
            if !seen.insert(service.id.as_str()) {
                return Err(ManifestError::DuplicateService(service.id.clone()));
            }
        }
        if let Some(integration) = &manifest.integration {
            if !manifest.services.is_empty() {
                return Err(ManifestError::SourceAndIntegration);
            }
            integration.check()?;
            if manifest.permissions.reads_folders() {
                return Err(ManifestError::IntegrationReadsFolders);
            }
            if integration.server.is_none()
                && manifest
                    .permissions
                    .network
                    .iter()
                    .any(|host| host == "$server")
            {
                return Err(ManifestError::NoServer);
            }
        } else if manifest.permissions.controls_playback() {
            return Err(ManifestError::SourceControlsPlayback);
        } else if manifest.permissions.reads_library() {
            return Err(ManifestError::SourceReadsLibrary);
        } else if manifest.permissions.reads_audio() {
            return Err(ManifestError::SourceReadsAudio);
        } else if manifest.permissions.keeps_storage() {
            return Err(ManifestError::SourceKeepsStorage);
        }
        Ok(manifest)
    }

    pub fn is_integration(&self) -> bool {
        self.integration.is_some()
    }

    pub fn service(&self, id: &str) -> Option<&Service> {
        self.services.iter().find(|service| service.id == id)
    }
}

impl Integration {
    fn check(&self) -> Result<(), ManifestError> {
        if self.tick_ms < MIN_TICK_MS {
            return Err(ManifestError::TickTooShort(self.tick_ms));
        }
        let mut seen = std::collections::HashSet::new();
        for field in &self.fields {
            if field.key.starts_with('$') {
                return Err(ManifestError::ReservedField(field.key.clone()));
            }
            if !seen.insert(field.key.as_str()) {
                return Err(ManifestError::DuplicateField(field.key.clone()));
            }
            if field.key.trim().is_empty() || field.label.trim().is_empty() {
                return Err(ManifestError::BlankField);
            }
            if field.kind == FieldKind::Choice && field.options.is_empty() {
                return Err(ManifestError::NoOptions(field.key.clone()));
            }
            if field.kind != FieldKind::Choice && !field.options.is_empty() {
                return Err(ManifestError::OptionsOutsideChoice(field.key.clone()));
            }
            let mut values = std::collections::HashSet::new();
            if !field
                .options
                .iter()
                .all(|option| values.insert(option.value.as_str()))
            {
                return Err(ManifestError::DuplicateOption(field.key.clone()));
            }
            for default in [&field.default, &field.default_phone].into_iter().flatten() {
                let fits = match field.kind {
                    FieldKind::Secret => {
                        return Err(ManifestError::SecretDefault(field.key.clone()));
                    }
                    FieldKind::Toggle => matches!(default.as_str(), "true" | "false"),
                    FieldKind::Choice => values.contains(default.as_str()),
                    FieldKind::Text | FieldKind::Url => true,
                };
                if !fits {
                    return Err(ManifestError::BadDefault(field.key.clone()));
                }
            }
        }
        if let Some(audio_if) = &self.audio_if {
            let field = self
                .fields
                .iter()
                .find(|field| field.key == audio_if.field)
                .ok_or_else(|| ManifestError::BadAudioIf(audio_if.field.clone()))?;
            let takes = |value: &String| match field.kind {
                FieldKind::Toggle => matches!(value.as_str(), "true" | "false"),
                FieldKind::Choice => field.options.iter().any(|option| option.value == *value),
                _ => true,
            };
            if audio_if.values.is_empty() || !audio_if.values.iter().all(takes) {
                return Err(ManifestError::BadAudioIf(audio_if.field.clone()));
            }
        }
        let mut panels = std::collections::HashSet::new();
        for panel in &self.panels {
            if !panels.insert(panel.id.as_str()) {
                return Err(ManifestError::DuplicatePanel(panel.id.clone()));
            }
            if panel.places.is_empty() {
                return Err(ManifestError::PanelWithoutPlace(panel.id.clone()));
            }
            if panel.id.trim().is_empty() || panel.title.trim().is_empty() {
                return Err(ManifestError::BlankPanel(panel.id.clone()));
            }
        }
        let mut actions = std::collections::HashSet::new();
        for action in &self.actions {
            if !actions.insert(action.id.as_str()) {
                return Err(ManifestError::DuplicateAction(action.id.clone()));
            }
            if action.places.is_empty() {
                return Err(ManifestError::ActionWithoutPlace(action.id.clone()));
            }
            if [Some(&action.id), Some(&action.label), action.ask.as_ref()]
                .into_iter()
                .flatten()
                .any(|text| text.trim().is_empty())
            {
                return Err(ManifestError::BlankAction(action.id.clone()));
            }
        }
        if let Some(server) = &self.server
            && self
                .field(server)
                .is_none_or(|field| field.kind != FieldKind::Url)
        {
            return Err(ManifestError::NoServerField(server.clone()));
        }
        Ok(())
    }

    pub fn listens_to(&self, what: Listen) -> bool {
        self.listens.contains(&what)
    }

    pub fn provides(&self, what: Provide) -> bool {
        self.provides.contains(&what)
    }

    pub fn field(&self, key: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.key == key)
    }

    /// The address `$server` names for these answers, if the integration has one.
    pub fn server_url<'a>(&self, settings: &'a [(String, String)]) -> &'a str {
        self.server
            .as_deref()
            .and_then(|server| {
                settings
                    .iter()
                    .find(|(key, _)| key == server)
                    .map(|(_, value)| value.as_str())
            })
            .unwrap_or_default()
    }
}

/// The one `$` entry a network list may hold.
const SERVER_HOST: &str = "$server";

/// `$server` names the configured server, whatever its address. A host the
/// manifest lists is checked where it resolves; an address is not resolved, so
/// one listed here would reach this machine or its network unchecked.
fn address_literal(host: &str) -> Option<String> {
    let bare = host
        .trim()
        .trim_end_matches('.')
        .trim_start_matches('[')
        .trim_end_matches(']');
    bare.parse::<std::net::IpAddr>()
        .ok()
        .map(|_| host.trim().to_string())
}

impl Permissions {
    pub fn reads_folders(&self) -> bool {
        self.folders == FolderAccess::Read
    }

    pub fn controls_playback(&self) -> bool {
        self.playback == PlaybackAccess::Control
    }

    pub fn reads_library(&self) -> bool {
        self.library == LibraryAccess::Read
    }

    pub fn reads_audio(&self) -> bool {
        self.audio == AudioAccess::Read
    }

    pub fn keeps_storage(&self) -> bool {
        self.storage == StorageAccess::Own
    }

    pub fn allows(&self, host: &str, server_host: Option<&str>) -> bool {
        let host = crate::host::normalize_host(host);
        let server_host = server_host.map(crate::host::normalize_host);
        self.network.iter().any(|pattern| {
            let pattern = crate::host::normalize_host(pattern.trim());
            if pattern == "$server" {
                return server_host.as_deref() == Some(host.as_str());
            }
            match pattern.strip_prefix("*.") {
                Some(domain) => {
                    host == domain
                        || host
                            .strip_suffix(domain)
                            .is_some_and(|rest| rest.ends_with('.'))
                }
                None => host == pattern,
            }
        })
    }
}

#[cfg(test)]
mod tests;
