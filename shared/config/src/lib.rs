//! Kopuz's user settings, grouped into topic sections that the TOML layers in [`store`] read and write.

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub mod apo;
mod edit;
pub mod flavor;
mod source;
pub mod store;
mod ui_prefs;
pub use edit::{
    BackgroundEdit, BackgroundKey, CustomThemeOp, DownloadsEdit, DownloadsKey, HubEdit, HubKey,
    IntegrationsEdit, IntegrationsKey, LibraryEdit, LibraryKey, LyricsEdit, LyricsKey,
    PlaybackEdit, PlaybackKey, RadioRegistryOp, SettingKey, SettingsEdit, SpotifyEdit, SpotifyKey,
    SystemEdit, SystemKey, UiEdit, UiKey, edit_samples,
};
pub use source::{
    Browser, BrowserEngine, DEFAULT_LOCAL_ID, DEFAULT_LOCAL_NAME, JellyfinServer, MusicServer,
    MusicService, SavedLocalSource, SavedServer, Source,
};
pub use ui_prefs::UiPrefs;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum FetchStrategy {
    #[default]
    // Keep existing settings files readable after retiring the other providers.
    #[serde(
        alias = "MusicBrainzFirst",
        alias = "LastFmFirst",
        alias = "LastFmOnly"
    )]
    MusicBrainzOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RegistryEntry {
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub is_default: bool,
}

pub const DEFAULT_REGISTRY_URL: &str =
    "https://raw.githubusercontent.com/Kopuz-org/kopuz/refs/heads/master/radio-registry/index.json";

pub fn default_radio_registries() -> Vec<RegistryEntry> {
    vec![RegistryEntry {
        url: DEFAULT_REGISTRY_URL.to_string(),
        enabled: true,
        is_default: true,
    }]
}
/// How the URL downloader writes what it fetches. Options the earlier yt-dlp
/// downloader stored are ignored when read back.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DownloaderOptions {
    #[serde(default = "default_true")]
    pub embed_metadata: bool,
    #[serde(default = "default_true")]
    pub embed_thumbnail: bool,
    #[serde(default)]
    pub write_thumbnail: bool,
    #[serde(default = "default_true")]
    pub organize_by_album: bool,
    #[serde(default)]
    pub overwrite_existing: bool,
}

impl Default for DownloaderOptions {
    fn default() -> Self {
        Self {
            embed_metadata: true,
            embed_thumbnail: true,
            write_thumbnail: false,
            organize_by_album: true,
            overwrite_existing: false,
        }
    }
}

fn default_depth_blur_strength() -> u8 {
    100
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DownloaderHistoryEntry {
    pub url: String,
    pub title: String,
    pub format: String,
    pub status: String,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CustomTheme {
    pub name: String,
    pub vars: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum SortOrder {
    Title,
    Artist,
    Album,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SortDirection {
    #[default]
    Asc,
    Desc,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum AlbumSortField {
    Title,
    Artist,
    Year,
    Genre,
    /// When the album's newest track was added.
    RecentlyAdded,
    TrackCount,
    /// When one of the album's tracks was last played, here or on its server.
    LastPlayed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct SortCriterion<F> {
    pub field: F,
    pub direction: SortDirection,
}

impl<F> SortCriterion<F> {
    pub fn new(field: F, direction: SortDirection) -> Self {
        Self { field, direction }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum TrackSortField {
    Title,
    Artist,
    Album,
    Duration,
    DateAdded,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ArtistSortField {
    Name,
    /// Track count (primary-artist credits).
    Tracks,
    /// Album count.
    Albums,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ArtistViewOrder {
    Tracks,
    Albums,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AlbumViewMode {
    #[default]
    Grid,
    List,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum BackBehavior {
    #[default]
    RewindThenPrev,
    AlwaysPrev,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ChannelMode {
    #[default]
    Stereo,
    Mono,
    LeftOnly,
    RightOnly,
    SwapLeftRight,
}

impl ChannelMode {
    pub const ALL: &'static [Self] = &[
        Self::Stereo,
        Self::Mono,
        Self::LeftOnly,
        Self::RightOnly,
        Self::SwapLeftRight,
    ];

    pub const fn value_str(self) -> &'static str {
        match self {
            Self::Stereo => "stereo",
            Self::Mono => "mono",
            Self::LeftOnly => "left-only",
            Self::RightOnly => "right-only",
            Self::SwapLeftRight => "swap-left-right",
        }
    }

    pub fn from_value_str(value: &str) -> Self {
        match value {
            "mono" => Self::Mono,
            "left-only" => Self::LeftOnly,
            "right-only" => Self::RightOnly,
            "swap-left-right" => Self::SwapLeftRight,
            _ => Self::Stereo,
        }
    }
}

/// What playback does after the output device changes (unplugged headphones,
/// OS default switched) and the engine has migrated to the new device.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DeviceChangeBehavior {
    /// Keep playing on the new device at the same position.
    Resume,
    /// Migrate to the new device but hold paused until the user resumes.
    #[default]
    Pause,
}

impl DeviceChangeBehavior {
    pub const ALL: &'static [Self] = &[Self::Resume, Self::Pause];

    pub const fn value_str(self) -> &'static str {
        match self {
            Self::Resume => "resume",
            Self::Pause => "pause",
        }
    }

    pub fn from_value_str(value: &str) -> Self {
        match value {
            "resume" => Self::Resume,
            "pause" => Self::Pause,
            _ => Self::default(),
        }
    }
}

/// Which sample rate the output stream is opened at.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SampleRateMode {
    /// Keep the device at its default rate and resample every source to it.
    #[default]
    System,
    /// Reopen the device at each track's native rate (switches the DAC per
    /// track when rates differ).
    Source,
    /// Lock the output stream to `Playback::fixed_sample_rate`.
    Fixed,
}

impl SampleRateMode {
    pub const ALL: &'static [Self] = &[Self::System, Self::Source, Self::Fixed];

    pub const fn value_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Source => "source",
            Self::Fixed => "fixed",
        }
    }

    pub fn from_value_str(value: &str) -> Self {
        match value {
            "source" => Self::Source,
            "fixed" => Self::Fixed,
            _ => Self::System,
        }
    }
}

pub const FIXED_SAMPLE_RATES: &[u32] = &[
    44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000,
];
pub const DEFAULT_FIXED_SAMPLE_RATE: u32 = 48_000;
pub const AUDIO_BUFFER_FRAMES_OPTIONS: &[u32] = &[0, 128, 256, 512, 1024, 2048, 4096];
pub const MIN_AUDIO_BUFFER_FRAMES: u32 = 128;
pub const MAX_AUDIO_BUFFER_FRAMES: u32 = 4096;

fn default_fixed_sample_rate() -> u32 {
    DEFAULT_FIXED_SAMPLE_RATE
}

fn valid_fixed_sample_rate(value: &u32, _: &()) -> garde::Result {
    if FIXED_SAMPLE_RATES.contains(value) {
        Ok(())
    } else {
        Err(garde::Error::new(
            "fixed_sample_rate must be a standard rate (44.1 kHz to 384 kHz)",
        ))
    }
}

fn valid_audio_buffer_frames(value: &u32, _: &()) -> garde::Result {
    if *value == 0 || (*value >= MIN_AUDIO_BUFFER_FRAMES && *value <= MAX_AUDIO_BUFFER_FRAMES) {
        Ok(())
    } else {
        Err(garde::Error::new(
            "audio_buffer_frames must be 0 (auto) or between 128 and 4096",
        ))
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum EqPreset {
    #[default]
    Flat,
    BassBoost,
    TrebleBoost,
    VocalBoost,
    Loudness,
    Custom,
}

impl EqPreset {
    pub const fn all() -> [Self; 6] {
        [
            Self::Flat,
            Self::BassBoost,
            Self::TrebleBoost,
            Self::VocalBoost,
            Self::Loudness,
            Self::Custom,
        ]
    }

    pub const fn as_storage(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::BassBoost => "bass-boost",
            Self::TrebleBoost => "treble-boost",
            Self::VocalBoost => "vocal-boost",
            Self::Loudness => "loudness",
            Self::Custom => "custom",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::BassBoost => "Bass Boost",
            Self::TrebleBoost => "Treble Boost",
            Self::VocalBoost => "Vocal Boost",
            Self::Loudness => "Loudness",
            Self::Custom => "Custom",
        }
    }

    pub fn from_storage(value: &str) -> Self {
        match value {
            "bass-boost" => Self::BassBoost,
            "treble-boost" => Self::TrebleBoost,
            "vocal-boost" => Self::VocalBoost,
            "loudness" => Self::Loudness,
            "custom" => Self::Custom,
            _ => Self::Flat,
        }
    }

    pub const fn gains(self) -> [f32; 10] {
        match self {
            Self::Flat | Self::Custom => [0.0; 10],
            Self::BassBoost => [7.0, 6.5, 5.0, 3.5, 1.0, -0.5, -1.0, -1.5, -1.5, -1.5],
            Self::TrebleBoost => [-1.5, -1.5, -1.0, -0.5, 0.0, 0.5, 2.0, 4.0, 6.0, 6.5],
            Self::VocalBoost => [-2.5, -2.0, -1.5, 0.0, 2.5, 3.5, 3.0, 2.5, 0.5, -0.5],
            Self::Loudness => [5.0, 4.5, 3.0, 1.5, 0.5, 0.0, 1.0, 2.5, 4.0, 4.5],
        }
    }

    pub const fn default_preamp_db(self) -> Option<f32> {
        match self {
            Self::Flat => Some(0.0),
            Self::BassBoost => Some(-4.0),
            Self::TrebleBoost => Some(-2.0),
            Self::VocalBoost => Some(-1.5),
            Self::Loudness => Some(-5.0),
            Self::Custom => None,
        }
    }
}

fn default_eq_bands() -> [f32; 10] {
    [0.0; 10]
}

/// Slots in the current 10-band layout (32/64/125/250/500/1k/2k/4k/8k/16k Hz)
/// that the legacy 5-band layout (60/250/1k/4k/12k Hz) maps onto, picked as the
/// nearest frequency: 60→64, 250→250, 1k→1k, 4k→4k, 12k→16k.
const LEGACY_EQ_BAND_SLOTS: [usize; 5] = [1, 3, 5, 7, 9];

fn deserialize_eq_bands<'de, D>(deserializer: D) -> Result<[f32; 10], D::Error>
where
    D: serde::Deserializer<'de>,
{
    let values: Vec<f32> = Vec::deserialize(deserializer)?;
    let mut out = [0.0_f32; 10];

    if values.len() == LEGACY_EQ_BAND_SLOTS.len() {
        for (&slot, value) in LEGACY_EQ_BAND_SLOTS.iter().zip(values.iter().copied()) {
            out[slot] = value;
        }
    } else {
        for (slot, value) in out.iter_mut().zip(values.iter().copied()) {
            *slot = value;
        }
    }

    Ok(out)
}

pub const EQ_MAX_PARAMETRIC_BANDS: usize = 20;
pub const EQ_GRAPHIC_FREQUENCIES: [f32; 10] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];
pub const EQ_GRAPHIC_Q: [f32; 10] = [0.8, 0.9, 1.0, 1.2, 1.4, 1.4, 1.4, 1.2, 1.0, 0.8];
pub const EQ_DEVICE_FALLBACK_KEY: &str = "*";

/// Filter shape of a parametric equalizer band.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum EqFilterKind {
    #[default]
    Peak,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    Notch,
    BandPass,
    AllPass,
}

impl EqFilterKind {
    pub const ALL: &'static [Self] = &[
        Self::Peak,
        Self::LowShelf,
        Self::HighShelf,
        Self::LowPass,
        Self::HighPass,
        Self::Notch,
        Self::BandPass,
        Self::AllPass,
    ];

    pub const fn uses_gain(self) -> bool {
        matches!(self, Self::Peak | Self::LowShelf | Self::HighShelf)
    }
}

fn default_parametric_freq() -> f32 {
    1_000.0
}

fn default_parametric_q() -> f32 {
    1.41
}

/// One band of the 20-band parametric equalizer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, garde::Validate)]
pub struct ParametricBand {
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub enabled: bool,
    #[serde(default)]
    #[garde(skip)]
    pub kind: EqFilterKind,
    #[serde(default = "default_parametric_freq")]
    #[garde(custom(finite), range(min = 10.0, max = 24_000.0))]
    pub frequency: f32,
    #[serde(default)]
    #[garde(custom(finite), range(min = -24.0, max = 24.0))]
    pub gain_db: f32,
    #[serde(default = "default_parametric_q")]
    #[garde(custom(finite), range(min = 0.1, max = 24.0))]
    pub q: f32,
}

impl Default for ParametricBand {
    fn default() -> Self {
        Self {
            enabled: true,
            kind: EqFilterKind::Peak,
            frequency: default_parametric_freq(),
            gain_db: 0.0,
            q: default_parametric_q(),
        }
    }
}

/// A saved named parametric equalizer profile (importable from Equalizer APO).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, garde::Validate)]
pub struct EqProfile {
    #[serde(default)]
    #[garde(length(min = 1, max = 80))]
    pub name: String,
    #[serde(default)]
    #[garde(custom(finite), range(min = -24.0, max = 24.0))]
    pub preamp_db: f32,
    #[serde(default)]
    #[garde(dive, length(max = 20))]
    pub bands: Vec<ParametricBand>,
    /// Off for an imported file, whose preamp already is the headroom its curve needs.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub auto_preamp: bool,
    /// The bass shelf the curve was saved with; `None`, as older profiles have it, leaves the one in force.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[garde(inner(custom(finite), range(min = -12.0, max = 12.0)))]
    pub bass_db: Option<f32>,
    /// The treble shelf, held like `bass_db`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[garde(inner(custom(finite), range(min = -12.0, max = 12.0)))]
    pub treble_db: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, garde::Validate)]
pub struct EqualizerSettings {
    #[serde(default)]
    #[garde(skip)]
    pub enabled: bool,
    #[serde(default)]
    #[garde(skip)]
    pub preset: EqPreset,
    #[serde(
        default = "default_eq_bands",
        deserialize_with = "deserialize_eq_bands"
    )]
    #[garde(inner(custom(finite), range(min = -12.0, max = 12.0)))]
    pub bands: [f32; 10],
    #[serde(default)]
    #[garde(custom(finite), range(min = -24.0, max = 24.0))]
    pub preamp_db: f32,
    /// When true, process `parametric_bands` (up to 20 bands, 8 filter shapes) instead of the 10 graphic bands.
    #[serde(default)]
    #[garde(skip)]
    pub parametric_mode: bool,
    #[serde(default)]
    #[garde(dive, length(max = 20))]
    pub parametric_bands: Vec<ParametricBand>,
    /// Automatically subtract the curve's peak positive gain to preserve headroom.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub auto_preamp: bool,
    /// Turn the output down around peaks that a boost without headroom would clip.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub limiter: bool,
    /// Quick low-shelf tone adjustment layered on top of the active curve (-12..+12 dB).
    #[serde(default)]
    #[garde(custom(finite), range(min = -12.0, max = 12.0))]
    pub bass_db: f32,
    /// Quick high-shelf tone adjustment layered on top of the active curve (-12..+12 dB).
    #[serde(default)]
    #[garde(custom(finite), range(min = -12.0, max = 12.0))]
    pub treble_db: f32,
    /// Saved named parametric EQ profiles.
    #[serde(default)]
    #[garde(dive)]
    pub profiles: Vec<EqProfile>,
    /// Currently selected named profile, if any.
    #[serde(default)]
    #[garde(skip)]
    pub active_profile: Option<String>,
    /// Per-output-device profile rules: maps output device id (or `"*"` fallback) -> profile name.
    #[serde(default)]
    #[garde(skip)]
    pub device_profiles: HashMap<String, String>,
}

/// `range` lets NaN through, since every comparison with it is false.
fn finite(value: &f32, _: &()) -> garde::Result {
    match value.is_finite() {
        true => Ok(()),
        false => Err(garde::Error::new("not a finite number")),
    }
}

impl EqualizerSettings {
    pub fn resolved_bands(&self) -> [f32; 10] {
        if self.preset == EqPreset::Custom {
            self.bands
        } else {
            self.preset.gains()
        }
    }

    /// The curve as parametric bands, whichever mode it is in.
    pub fn curve_bands(&self) -> Vec<ParametricBand> {
        if self.parametric_mode {
            return self.parametric_bands.clone();
        }
        EQ_GRAPHIC_FREQUENCIES
            .iter()
            .zip(&EQ_GRAPHIC_Q)
            .zip(self.resolved_bands())
            .map(|((&frequency, &q), gain_db)| ParametricBand {
                enabled: true,
                kind: EqFilterKind::Peak,
                frequency,
                gain_db,
                q,
            })
            .collect()
    }

    /// The profile the per-output-device rules play on `device_id`: that of its
    /// own rule, or of the wildcard `"*"` rule when it has none.
    pub fn rule_profile(&self, device_id: Option<&str>) -> Option<&EqProfile> {
        let name = device_id
            .and_then(|id| self.device_profiles.get(id))
            .or_else(|| self.device_profiles.get(EQ_DEVICE_FALLBACK_KEY))?;
        self.profiles.iter().find(|profile| profile.name == *name)
    }

    /// What plays on `device_id`: its rule's profile, or these settings as they are.
    pub fn resolved_for_device(&self, device_id: Option<&str>) -> Self {
        let mut resolved = self.clone();
        if let Some(profile) = self.rule_profile(device_id) {
            resolved.apply_profile(profile);
        }
        resolved
    }

    /// The settings to store after `edited`, a changed [`Self::resolved_for_device`].
    /// Where a rule plays, its profile takes the new curve and the user's own
    /// curve stays; another profile picked there becomes the device's rule.
    pub fn keep_edit(&self, mut edited: Self, device_id: Option<&str>) -> Self {
        let Some(ruling) = self.rule_profile(device_id) else {
            return edited;
        };
        let mut shelves_ruled = (ruling.bass_db.is_some(), ruling.treble_db.is_some());
        let picked = edited
            .profiles
            .iter_mut()
            .find(|profile| edited.active_profile.as_ref() == Some(&profile.name));
        if let Some(profile) = picked {
            profile.preamp_db = edited.preamp_db;
            profile.auto_preamp = edited.auto_preamp;
            profile.bands = edited.parametric_bands;
            if let Some(bass_db) = &mut profile.bass_db {
                *bass_db = edited.bass_db;
                shelves_ruled.0 = true;
            }
            if let Some(treble_db) = &mut profile.treble_db {
                *treble_db = edited.treble_db;
                shelves_ruled.1 = true;
            }
            if profile.name != ruling.name {
                let device = device_id.unwrap_or(EQ_DEVICE_FALLBACK_KEY).to_string();
                edited.device_profiles.insert(device, profile.name.clone());
            }
        }
        edited.preset = self.preset;
        edited.bands = self.bands;
        edited.preamp_db = self.preamp_db;
        edited.auto_preamp = self.auto_preamp;
        edited.parametric_mode = self.parametric_mode;
        edited.parametric_bands = self.parametric_bands.clone();
        // A shelf no profile holds is the user's own on every output, so its edit stays.
        if shelves_ruled.0 {
            edited.bass_db = self.bass_db;
        }
        if shelves_ruled.1 {
            edited.treble_db = self.treble_db;
        }
        edited.active_profile = self
            .active_profile
            .clone()
            .filter(|name| edited.profiles.iter().any(|profile| profile.name == *name));
        edited
    }

    /// Play `profile`'s curve; the limiter and the shelves it does not hold stay as they are.
    pub fn apply_profile(&mut self, profile: &EqProfile) {
        self.parametric_mode = true;
        self.preamp_db = profile.preamp_db;
        self.auto_preamp = profile.auto_preamp;
        self.parametric_bands = profile.bands.clone();
        self.bass_db = profile.bass_db.unwrap_or(self.bass_db);
        self.treble_db = profile.treble_db.unwrap_or(self.treble_db);
        self.active_profile = Some(profile.name.clone());
    }
}

impl Default for EqualizerSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: EqPreset::Flat,
            bands: default_eq_bands(),
            preamp_db: 0.0,
            parametric_mode: false,
            parametric_bands: Vec::new(),
            auto_preamp: true,
            limiter: true,
            bass_db: 0.0,
            treble_db: 0.0,
            profiles: Vec::new(),
            active_profile: None,
            device_profiles: HashMap::new(),
        }
    }
}

/// Which of a track's ReplayGain values to apply.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
    /// Album gain while the queue is walking through one album, track gain
    /// otherwise, so a shuffled mix levels song to song but an album keeps
    /// the loud/quiet relief its mastering intended.
    Auto,
}

impl ReplayGainMode {
    pub const ALL: &'static [Self] = &[Self::Off, Self::Track, Self::Album, Self::Auto];

    pub const fn value_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Track => "track",
            Self::Album => "album",
            Self::Auto => "auto",
        }
    }

    pub fn from_value_str(value: &str) -> Self {
        match value {
            "track" => Self::Track,
            "album" => Self::Album,
            "auto" => Self::Auto,
            _ => Self::Off,
        }
    }

    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::Off => "replay_gain_mode_off",
            Self::Track => "replay_gain_mode_track",
            Self::Album => "replay_gain_mode_album",
            Self::Auto => "replay_gain_mode_auto",
        }
    }
}

/// ReplayGain values carried by a track, in the units the tags use: gains in
/// dB relative to the reference loudness, peaks as a linear sample amplitude
/// where 1.0 is full scale.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ReplayGainInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_gain_db: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_peak: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_gain_db: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_peak: Option<f32>,
    /// dB above the service's reference loudness (YouTube Music's `loudnessDb`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loudness_db: Option<f32>,
}

impl ReplayGainInfo {
    pub fn is_empty(&self) -> bool {
        self.track_gain_db.is_none() && self.album_gain_db.is_none()
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, garde::Validate)]
pub struct ReplayGainSettings {
    #[serde(default)]
    #[garde(skip)]
    pub mode: ReplayGainMode,
    /// Hold the gain down far enough that the track's stored peak stays under
    /// full scale. Only does something for tracks that tagged a peak.
    #[serde(default = "default_prevent_clipping")]
    #[garde(skip)]
    pub prevent_clipping: bool,
    /// Applied on top of every resolved gain, tagged or not.
    #[serde(default)]
    #[garde(custom(finite), range(min = -GAIN_LIMIT_DB, max = GAIN_LIMIT_DB))]
    pub preamp_db: f32,
    /// Used in place of a gain for tracks that carry none.
    #[serde(default)]
    #[garde(custom(finite), range(min = -GAIN_LIMIT_DB, max = GAIN_LIMIT_DB))]
    pub fallback_gain_db: f32,
    /// Levels untagged tracks by their service loudness regardless of `mode`.
    #[serde(default = "default_normalize_loudness")]
    #[garde(skip)]
    pub normalize_loudness: bool,
}

fn default_prevent_clipping() -> bool {
    true
}

fn default_normalize_loudness() -> bool {
    true
}

impl Default for ReplayGainSettings {
    fn default() -> Self {
        Self {
            mode: ReplayGainMode::Off,
            prevent_clipping: true,
            preamp_db: 0.0,
            fallback_gain_db: 0.0,
            normalize_loudness: true,
        }
    }
}

/// -20 dB: a track measured louder than that is more likely a bad value.
const MIN_LOUDNESS_GAIN: f32 = 0.1;

/// Only attenuates, like YouTube's web player: boosting would need a limiter.
pub fn loudness_gain(loudness_db: f32) -> f32 {
    if !loudness_db.is_finite() {
        return 1.0;
    }
    10.0_f32
        .powf(-loudness_db / 20.0)
        .clamp(MIN_LOUDNESS_GAIN, 1.0)
}

/// Gains outside this range are a broken tag, not a mastering choice; ±15 dB
/// already covers everything ReplayGain scanners emit in practice.
const GAIN_LIMIT_DB: f32 = 15.0;

impl ReplayGainSettings {
    /// Linear factor to scale a track's samples by. `album_context` says the
    /// queue is currently walking an album, which is what [`ReplayGainMode::Auto`]
    /// switches on.
    pub fn linear_gain(&self, info: ReplayGainInfo, album_context: bool) -> f32 {
        self.linear_gain_with_fallback(info, ReplayGainInfo::default(), album_context)
    }

    /// Prefer stream tags to service metadata for each gain, keeping the peak
    /// from the same analysis even when falling back between track and album.
    pub fn linear_gain_with_fallback(
        &self,
        stream: ReplayGainInfo,
        service: ReplayGainInfo,
        album_context: bool,
    ) -> f32 {
        if self.normalize_loudness
            && stream.is_empty()
            && service.is_empty()
            && let Some(db) = stream.loudness_db.or(service.loudness_db)
        {
            return loudness_gain(db);
        }

        let prefer_album = match self.mode {
            ReplayGainMode::Off => return 1.0,
            ReplayGainMode::Track => false,
            ReplayGainMode::Album => true,
            ReplayGainMode::Auto => album_context,
        };

        // An album peak bounds every track on the album, so it can stand in for a
        // missing track peak; a track peak is too low to bound the album gain.
        let album = |info: ReplayGainInfo| info.album_gain_db.map(|db| (Some(db), info.album_peak));
        let track = |info: ReplayGainInfo| {
            info.track_gain_db
                .map(|db| (Some(db), info.track_peak.or(info.album_peak)))
        };
        let album = album(stream).or_else(|| album(service));
        let track = track(stream).or_else(|| track(service));
        let (gain_db, peak) = if prefer_album {
            album.or(track)
        } else {
            track.or(album)
        }
        .unwrap_or((
            None,
            stream
                .album_peak
                .or(stream.track_peak)
                .or(service.album_peak)
                .or(service.track_peak),
        ));

        let db = gain_db
            .filter(|db| db.is_finite())
            .unwrap_or(self.fallback_gain_db)
            .clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB)
            + self.preamp_db.clamp(-GAIN_LIMIT_DB, GAIN_LIMIT_DB);

        let mut linear = 10.0_f32.powf(db / 20.0);
        if self.prevent_clipping
            && let Some(peak) = peak.filter(|peak| peak.is_finite() && *peak > 0.0)
        {
            linear = linear.min(1.0 / peak);
        }

        if linear.is_finite() {
            linear.clamp(0.0, 8.0)
        } else {
            1.0
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum OfflineQuality {
    Kbps128,
    Kbps160,
    Kbps192,
    Kbps256,
    #[default]
    Kbps320,
    Original,
}

impl OfflineQuality {
    pub const ALL: &'static [Self] = &[
        Self::Kbps128,
        Self::Kbps160,
        Self::Kbps192,
        Self::Kbps256,
        Self::Kbps320,
        Self::Original,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Kbps128 => "128 kbps",
            Self::Kbps160 => "160 kbps",
            Self::Kbps192 => "192 kbps",
            Self::Kbps256 => "256 kbps",
            Self::Kbps320 => "320 kbps",
            Self::Original => "Original",
        }
    }

    pub fn value_str(self) -> &'static str {
        match self {
            Self::Kbps128 => "128",
            Self::Kbps160 => "160",
            Self::Kbps192 => "192",
            Self::Kbps256 => "256",
            Self::Kbps320 => "320",
            Self::Original => "original",
        }
    }

    pub fn from_value_str(s: &str) -> Self {
        match s {
            "128" => Self::Kbps128,
            "160" => Self::Kbps160,
            "192" => Self::Kbps192,
            "256" => Self::Kbps256,
            "320" => Self::Kbps320,
            "original" => Self::Original,
            _ => Self::default(),
        }
    }
}

/// A source with only one format per track ignores this.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum StreamQuality {
    Low,
    /// Never a format a subscription unlocks.
    Normal,
    #[default]
    High,
}

impl StreamQuality {
    pub const ALL: &'static [Self] = &[Self::Low, Self::Normal, Self::High];

    pub const fn value_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Normal => "normal",
            Self::High => "high",
        }
    }

    pub fn from_value_str(value: &str) -> Self {
        match value {
            "low" => Self::Low,
            "normal" => Self::Normal,
            _ => Self::High,
        }
    }

    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::Low => "stream_quality_low",
            Self::Normal => "stream_quality_normal",
            Self::High => "stream_quality_high",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
pub enum TitlebarMode {
    #[default]
    Custom,
    System,
    Off,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
pub enum PlayerBarPosition {
    #[default]
    Bottom,
    Top,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
pub enum UiStyle {
    #[default]
    Normal,
    #[serde(alias = "Modern")]
    Vaxry,
    Material3,
}

impl UiStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Vaxry => "vaxry",
            Self::Material3 => "material3",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum SettingsLayout {
    #[default]
    Cd,
    TopBar,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ListenNowStyle {
    #[default]
    List,
    Cards,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HomeSection {
    pub key: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

pub const HOME_SECTION_KEYS: &[&str] = &[
    "catalog",
    "hero",
    "continue_listening",
    "listen_now",
    "top_artists",
    "new_releases",
    "made_for_you",
    "recently_added",
    "playlists",
];

pub fn default_home_sections() -> Vec<HomeSection> {
    HOME_SECTION_KEYS
        .iter()
        .map(|k| HomeSection {
            key: (*k).to_string(),
            enabled: true,
        })
        .collect()
}

/// Home for a source with a catalog: its own feed already covers what the library shelves would repeat.
pub const CATALOG_HOME_SECTION_KEYS: &[&str] = &["catalog", "playlists"];

pub fn default_catalog_home_sections() -> Vec<HomeSection> {
    let mut sections: Vec<HomeSection> = CATALOG_HOME_SECTION_KEYS
        .iter()
        .map(|k| HomeSection {
            key: (*k).to_string(),
            enabled: true,
        })
        .collect();
    sections.extend(
        HOME_SECTION_KEYS
            .iter()
            .filter(|k| !CATALOG_HOME_SECTION_KEYS.contains(k))
            .map(|k| HomeSection {
                key: (*k).to_string(),
                enabled: false,
            }),
    );
    sections
}

/// Every setting, grouped by topic; each section is flattened, so the stored keys stay top-level.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(flatten)]
    pub playback: Playback,
    #[serde(flatten)]
    pub ui: Ui,
    #[serde(flatten)]
    pub background: Background,
    #[serde(flatten)]
    pub lyrics: Lyrics,
    #[serde(flatten)]
    pub library: Library,
    #[serde(flatten)]
    pub integrations: Integrations,
    #[serde(flatten)]
    pub downloads: Downloads,
    #[serde(flatten)]
    pub spotify: Spotify,
    #[serde(flatten)]
    pub hub: Hub,
    #[serde(flatten)]
    pub system: System,
}

/// Each section's `garde` rules are what its settings UI clamps to; they run on an edit, never on load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, garde::Validate)]
#[serde(default)]
pub struct Playback {
    #[serde(default = "default_volume_scroll_step")]
    #[garde(custom(finite), range(min = 0.01, max = 0.5))]
    pub volume_scroll_step: f32,
    #[serde(default = "default_crossfade_seconds")]
    #[garde(range(max = 12))]
    pub crossfade_seconds: u8,
    /// Shape each crossfade to the music: none inside an album, past silence.
    #[serde(default = "default_smart_crossfade")]
    #[garde(skip)]
    pub smart_crossfade: bool,
    #[serde(default)]
    #[garde(skip)]
    pub back_behavior: BackBehavior,
    #[serde(default)]
    #[garde(skip)]
    pub channel_mode: ChannelMode,
    #[serde(default)]
    #[garde(dive)]
    pub equalizer: EqualizerSettings,
    #[serde(default)]
    #[garde(dive)]
    pub replay_gain: ReplayGainSettings,
    #[serde(default)]
    #[garde(skip)]
    pub device_change_behavior: DeviceChangeBehavior,
    #[serde(default)]
    #[garde(skip)]
    pub sample_rate_mode: SampleRateMode,
    /// Output sample rate in Hz used when `sample_rate_mode` is `Fixed`.
    #[serde(default = "default_fixed_sample_rate")]
    #[garde(custom(valid_fixed_sample_rate))]
    pub fixed_sample_rate: u32,
    /// Preferred output buffer size in frames (`0` = automatic backend default, or 128..=4096).
    #[serde(default)]
    #[garde(custom(valid_audio_buffer_frames))]
    pub audio_buffer_frames: u32,
    /// A cpal device id (`host:device`, e.g. `alsa:hw:CARD=0,DEV=0`); `None` follows the system default.
    #[serde(default)]
    #[garde(skip)]
    pub output_device: Option<String>,
    /// Hold `output_device` exclusively (WASAPI Exclusive, CoreAudio Hog or ALSA hardware).
    #[serde(default)]
    #[garde(skip)]
    pub exclusive_output: bool,
    /// Route macOS playback through AVAudioEngine so Control Center's Spatialize Stereo works.
    #[serde(default)]
    #[garde(skip)]
    pub spatialize_stereo: bool,
    #[serde(default)]
    #[garde(skip)]
    pub stream_quality: StreamQuality,
    /// Only a source with track radio can do this.
    #[serde(default)]
    #[garde(skip)]
    pub autoplay_radio: bool,
    #[serde(default)]
    #[garde(skip)]
    pub skip_explicit: bool,
    /// Automatically skip tracks flagged or tagged as AI-generated in queues and radio.
    #[serde(default)]
    #[garde(skip)]
    pub block_ai_music: bool,
    #[serde(default)]
    #[garde(skip)]
    pub pause_watch_history: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            volume_scroll_step: default_volume_scroll_step(),
            crossfade_seconds: default_crossfade_seconds(),
            smart_crossfade: default_smart_crossfade(),
            back_behavior: BackBehavior::RewindThenPrev,
            channel_mode: ChannelMode::Stereo,
            equalizer: EqualizerSettings::default(),
            replay_gain: ReplayGainSettings::default(),
            device_change_behavior: DeviceChangeBehavior::Pause,
            sample_rate_mode: SampleRateMode::System,
            fixed_sample_rate: DEFAULT_FIXED_SAMPLE_RATE,
            audio_buffer_frames: 0,
            output_device: None,
            exclusive_output: false,
            spatialize_stereo: false,
            stream_quality: StreamQuality::High,
            autoplay_radio: false,
            skip_explicit: false,
            block_ai_music: false,
            pause_watch_history: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, garde::Validate)]
#[serde(default)]
pub struct Ui {
    #[serde(default = "default_theme")]
    #[garde(skip)]
    pub theme: String,
    /// Palette file matugen or pywal writes, polled while the live theme is active; empty means whichever default location exists.
    #[serde(default)]
    #[garde(skip)]
    pub live_theme_path: String,
    #[serde(default)]
    #[garde(skip)]
    pub custom_themes: HashMap<String, CustomTheme>,
    /// Language code; "auto" follows the system locale and falls back to English.
    #[serde(default = "default_language")]
    #[garde(skip)]
    pub language: String,
    #[serde(default)]
    #[garde(skip)]
    pub reduce_animations: bool,
    /// Fullscreen hides its own transport controls and lets the player bar act as the controller.
    #[serde(default)]
    #[garde(skip)]
    pub fullscreen_use_player_bar: bool,
    #[serde(default = "default_show_source_toggle")]
    #[garde(skip)]
    pub show_source_toggle: bool,
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub show_row_images: bool,
    #[serde(default)]
    #[garde(skip)]
    pub titlebar_mode: TitlebarMode,
    #[serde(default)]
    #[garde(skip)]
    pub player_bar_position: PlayerBarPosition,
    #[serde(default)]
    #[garde(skip)]
    pub ui_style: UiStyle,
    #[serde(default)]
    #[garde(skip)]
    pub settings_layout: SettingsLayout,
    /// User-chosen font file (ttf/otf/woff/woff2) replacing the default JetBrains Mono stack; empty means unset.
    #[serde(default)]
    #[garde(skip)]
    pub custom_font_path: String,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            theme: default_theme(),
            live_theme_path: String::new(),
            custom_themes: HashMap::new(),
            language: default_language(),
            reduce_animations: false,
            fullscreen_use_player_bar: false,
            show_source_toggle: default_show_source_toggle(),
            show_row_images: true,
            titlebar_mode: TitlebarMode::Custom,
            player_bar_position: PlayerBarPosition::Bottom,
            ui_style: UiStyle::Normal,
            settings_layout: SettingsLayout::Cd,
            custom_font_path: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, garde::Validate)]
#[serde(default)]
pub struct Background {
    /// Use the current track's cover as the app background, overriding the theme's (album-art gradient included).
    #[serde(default)]
    #[garde(skip)]
    pub cover_art_background: bool,
    /// How strongly the cover art background is darkened, in percent (0-95).
    #[serde(default = "default_cover_art_darkening")]
    #[garde(range(max = 95))]
    pub cover_art_darkening: u8,
    /// Blur radius of the cover art background, in pixels (0 = sharp).
    #[serde(default)]
    #[garde(range(max = 100))]
    pub cover_art_blur: u8,
    /// User-chosen background image over both the theme and the cover art, sharing their darkening and blur; empty means unset.
    #[serde(default)]
    #[garde(skip)]
    pub custom_background_path: String,
}

impl Default for Background {
    fn default() -> Self {
        Self {
            cover_art_background: false,
            cover_art_darkening: default_cover_art_darkening(),
            cover_art_blur: 0,
            custom_background_path: String::new(),
        }
    }
}

/// Default ordered external lyrics providers.
pub const DEFAULT_LYRICS_PROVIDERS: [&str; 6] =
    ["paxsenix", "unison", "netease", "kugou", "lrclib", "genius"];

pub fn default_lyrics_providers() -> Vec<String> {
    DEFAULT_LYRICS_PROVIDERS
        .iter()
        .map(|id| (*id).to_string())
        .collect()
}

/// Which non-Latin scripts get a Latin reading when `romanize_lyrics` is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RomanizeScripts {
    pub japanese: bool,
    pub chinese: bool,
    pub korean: bool,
    pub cyrillic: bool,
    pub greek: bool,
    pub arabic: bool,
    pub other: bool,
}

impl RomanizeScripts {
    pub const fn all() -> Self {
        Self {
            japanese: true,
            chinese: true,
            korean: true,
            cyrillic: true,
            greek: true,
            arabic: true,
            other: true,
        }
    }
}

impl Default for RomanizeScripts {
    fn default() -> Self {
        Self::all()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, garde::Validate)]
#[serde(default)]
pub struct Lyrics {
    #[serde(default)]
    #[garde(skip)]
    pub prefer_local_lyrics: bool,
    /// Have the daemon add a Latin reading to lyric lines written in another script.
    #[serde(default)]
    #[garde(skip)]
    pub romanize_lyrics: bool,
    /// Which scripts receive romanization when `romanize_lyrics` is enabled.
    #[serde(default)]
    #[garde(skip)]
    pub romanize_scripts: RomanizeScripts,
    /// Keep looking for word-timed lyrics past a line-timed answer, and look again at stored lyrics that have none.
    #[serde(default)]
    #[garde(skip)]
    pub prefer_word_synced_lyrics: bool,
    /// Ordered list of enabled external lyrics providers (e.g. `paxsenix`, `unison`, `netease`, `kugou`, `lrclib`, `genius`).
    #[serde(default = "default_lyrics_providers")]
    #[garde(skip)]
    pub lyrics_providers: Vec<String>,
    /// Milliseconds to hold the lyrics behind the playback clock.
    #[serde(default, deserialize_with = "deserialize_lyrics_offset_ms")]
    #[garde(range(min = -LYRICS_OFFSET_LIMIT_MS, max = LYRICS_OFFSET_LIMIT_MS))]
    pub lyrics_offset_ms: i32,
    /// Take the offset from the backend's playback timestamp instead.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub lyrics_offset_auto: bool,
    /// Apple Music style depth-of-field: blur lines by distance from the active one instead of just dimming them.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub lyrics_depth_blur: bool,
    /// Scales the depth-of-field ramp, in percent (100 = the built-in ramp).
    #[serde(default = "default_depth_blur_strength")]
    #[garde(range(min = 10, max = 200))]
    pub lyrics_depth_blur_strength: u8,
}

impl Default for Lyrics {
    fn default() -> Self {
        Self {
            prefer_local_lyrics: false,
            romanize_lyrics: false,
            romanize_scripts: RomanizeScripts::default(),
            prefer_word_synced_lyrics: false,
            lyrics_providers: default_lyrics_providers(),
            lyrics_offset_ms: 0,
            lyrics_offset_auto: true,
            lyrics_depth_blur: true,
            lyrics_depth_blur_strength: default_depth_blur_strength(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, garde::Validate)]
#[serde(default)]
pub struct Library {
    /// Isolated filesystem libraries; the one under `DEFAULT_LOCAL_ID` is the install's own.
    #[garde(skip)]
    pub local_sources: Vec<SavedLocalSource>,
    #[serde(default)]
    #[garde(skip)]
    pub auto_fetch_covers: bool,
    #[serde(default)]
    #[garde(skip)]
    pub cover_fetch_strategy: FetchStrategy,
    #[serde(default)]
    #[garde(skip)]
    pub offline_quality: OfflineQuality,
    /// Keep songs streamed from across the internet for offline listening; off stops adding to the cache and keeps what it holds.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub offline_cache_enabled: bool,
    /// The cache's size cap; past it the least recently played songs go first, and downloads never count.
    #[serde(default = "default_offline_cache_max_bytes")]
    #[garde(range(min = MIN_OFFLINE_CACHE_BYTES, max = MAX_OFFLINE_CACHE_BYTES))]
    pub offline_cache_max_bytes: u64,
    /// Minutes between the daemon's own library syncs and folder rescans; 0 turns them off.
    #[serde(default = "default_sync_interval_minutes")]
    #[garde(range(max = MAX_SYNC_INTERVAL_MINUTES))]
    pub sync_interval_minutes: u32,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            local_sources: vec![SavedLocalSource::default_library(vec![
                default_music_directory(),
            ])],
            auto_fetch_covers: false,
            cover_fetch_strategy: FetchStrategy::default(),
            offline_quality: OfflineQuality::default(),
            offline_cache_enabled: true,
            offline_cache_max_bytes: default_offline_cache_max_bytes(),
            sync_interval_minutes: default_sync_interval_minutes(),
        }
    }
}

pub const DEFAULT_OFFLINE_CACHE_MAX_BYTES: u64 = 5_000_000_000;

/// The smallest cap the settings UI offers: a few albums.
pub const MIN_OFFLINE_CACHE_BYTES: u64 = 500_000_000;

pub const MAX_OFFLINE_CACHE_BYTES: u64 = 1_000_000_000_000;

fn default_offline_cache_max_bytes() -> u64 {
    DEFAULT_OFFLINE_CACHE_MAX_BYTES
}

impl Library {
    pub fn remove_local_source(&mut self, id: &str) {
        self.local_sources.retain(|source| source.id != id);
    }
}

pub const DEFAULT_SCROBBLE_THRESHOLD_PERCENT: u8 = 50;
pub const MIN_SCROBBLE_THRESHOLD_PERCENT: u8 = 50;
pub const MAX_SCROBBLE_THRESHOLD_PERCENT: u8 = 100;

fn default_scrobble_threshold_percent() -> u8 {
    DEFAULT_SCROBBLE_THRESHOLD_PERCENT
}

/// How the top activity header ("Listening to …") is formatted on Discord.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DiscordNameTemplate {
    #[default]
    Kopuz,
    Provider,
    Music,
    TrackTitle,
    Artist,
    AlbumArtist,
    ArtistTitle,
}

impl DiscordNameTemplate {
    /// The name after "Listening to", or `None` for the Discord app's own.
    pub fn activity_name(
        self,
        show_source: bool,
        provider_name: &str,
        title: &str,
        artist: &str,
        hide_details: bool,
    ) -> Option<String> {
        if hide_details {
            return Some(match self {
                Self::Music => "Music".to_string(),
                Self::Provider => provider_name.to_string(),
                _ if show_source => format!("Kopuz - on {provider_name}"),
                _ => "Kopuz".to_string(),
            });
        }
        match self {
            Self::Kopuz => show_source.then(|| format!("Kopuz - on {provider_name}")),
            Self::Provider => Some(provider_name.to_string()),
            Self::Music => Some("Music".to_string()),
            Self::TrackTitle => (!title.trim().is_empty()).then(|| title.to_string()),
            Self::Artist | Self::AlbumArtist => {
                (!artist.trim().is_empty()).then(|| artist.to_string())
            }
            Self::ArtistTitle => match (artist.trim().is_empty(), title.trim().is_empty()) {
                (false, false) => Some(format!("{artist} - {title}")),
                (true, false) => Some(title.to_string()),
                (false, true) => Some(artist.to_string()),
                (true, true) => None,
            },
        }
    }

    pub const fn value_str(self) -> &'static str {
        match self {
            Self::Kopuz => "kopuz",
            Self::Provider => "provider",
            Self::Music => "music",
            Self::TrackTitle => "track_title",
            Self::Artist => "artist",
            Self::AlbumArtist => "album_artist",
            Self::ArtistTitle => "artist_title",
        }
    }

    pub fn from_value_str(value: &str) -> Self {
        match value {
            "provider" => Self::Provider,
            "music" => Self::Music,
            "track_title" => Self::TrackTitle,
            "artist" => Self::Artist,
            "album_artist" => Self::AlbumArtist,
            "artist_title" => Self::ArtistTitle,
            _ => Self::Kopuz,
        }
    }
}

/// Which small badge icon is overlaid on the Discord activity cover.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum DiscordSmallBadge {
    #[default]
    Off,
    ArtistPhoto,
    /// The dropped provider icon always drew this one, so a setting saved with it still loads.
    #[serde(alias = "ProviderIcon")]
    KopuzIcon,
}

impl DiscordSmallBadge {
    pub const fn value_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::ArtistPhoto => "artist",
            Self::KopuzIcon => "kopuz",
        }
    }

    pub fn from_value_str(value: &str) -> Self {
        match value {
            "artist" => Self::ArtistPhoto,
            "kopuz" => Self::KopuzIcon,
            _ => Self::Off,
        }
    }
}

fn optional_http_urls(value: &str, ctx: &()) -> garde::Result {
    for entry in value
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
    {
        http_url(entry, ctx)?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, garde::Validate)]
#[serde(default)]
pub struct Integrations {
    #[serde(default = "default_discord_presence")]
    #[garde(skip)]
    pub discord_presence: Option<bool>,
    #[serde(default = "default_discord_presence_source")]
    #[garde(skip)]
    pub discord_presence_source: Option<bool>,
    /// Upload a local file's embedded cover to a temporary image host so Discord can show it, when no public cover is found; off unless asked for, since the art leaves this machine.
    #[serde(default = "default_discord_presence_upload_cover")]
    #[garde(skip)]
    pub discord_presence_upload_cover: Option<bool>,
    /// Offer a "Listen on Kopuz" button on the Discord card, for songs whose source other people can play too.
    #[serde(default = "default_discord_presence_listen_button")]
    #[garde(skip)]
    pub discord_presence_listen_button: Option<bool>,
    /// Activity name template ("Listening to …") shown on Discord.
    #[serde(default)]
    #[garde(skip)]
    pub discord_presence_name_template: DiscordNameTemplate,
    /// Small badge overlaid on the Discord activity artwork.
    #[serde(default)]
    #[garde(skip)]
    pub discord_presence_small_badge: DiscordSmallBadge,
    /// Show the album name on the Discord presence card.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub discord_presence_show_album: bool,
    /// Hide song title, artist, and artwork details on Discord.
    #[serde(default)]
    #[garde(skip)]
    pub discord_presence_hide_details: bool,
    /// Hide Discord presence while steering a Connect or remote playback device.
    #[serde(default)]
    #[garde(skip)]
    pub discord_presence_hide_remote: bool,
    /// Add a direct link button to open the playing track on its streaming provider.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub discord_presence_provider_links: bool,
    /// Skip MusicBrainz and iTunes lookup and upload only the track's own cover art when cover upload is enabled.
    #[serde(default)]
    #[garde(skip)]
    pub discord_presence_own_cover_only: bool,
    /// Optional comma- or whitespace-separated custom image upload URLs tried in order before built-in temporary hosts.
    #[serde(default)]
    #[garde(custom(optional_http_urls))]
    pub discord_presence_cover_server: String,
    #[serde(default = "default_radio_registries")]
    #[garde(skip)]
    pub radio_registries: Vec<RegistryEntry>,
    /// Percentage of a track's duration that must play before external scrobblers submit it (50-100).
    #[serde(default = "default_scrobble_threshold_percent")]
    #[garde(range(
        min = MIN_SCROBBLE_THRESHOLD_PERCENT,
        max = MAX_SCROBBLE_THRESHOLD_PERCENT
    ))]
    pub scrobble_threshold_percent: u8,
    /// Cap the scrobble threshold at 4 minutes (240 seconds) for long tracks.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub scrobble_four_minute_rule: bool,
    /// Source ids or service slugs (e.g. `"subsonic"`, `"jellyfin"`) excluded from external scrobbling to prevent double-scrobbling.
    #[serde(default)]
    #[garde(skip)]
    pub scrobble_skip_providers: Vec<String>,
}

impl Default for Integrations {
    fn default() -> Self {
        Self {
            discord_presence: Some(true),
            discord_presence_source: Some(true),
            discord_presence_upload_cover: Some(false),
            discord_presence_listen_button: Some(true),
            discord_presence_name_template: DiscordNameTemplate::default(),
            discord_presence_small_badge: DiscordSmallBadge::default(),
            discord_presence_show_album: true,
            discord_presence_hide_details: false,
            discord_presence_hide_remote: false,
            discord_presence_provider_links: true,
            discord_presence_own_cover_only: false,
            discord_presence_cover_server: String::new(),
            radio_registries: default_radio_registries(),
            scrobble_threshold_percent: default_scrobble_threshold_percent(),
            scrobble_four_minute_rule: true,
            scrobble_skip_providers: Vec::new(),
        }
    }
}

impl Integrations {
    /// Put the default registry entry back when it is missing.
    pub fn migrate_registry_paths(&mut self) {
        if !self.radio_registries.iter().any(|r| r.is_default) {
            self.radio_registries.insert(
                0,
                RegistryEntry {
                    url: DEFAULT_REGISTRY_URL.to_string(),
                    enabled: true,
                    is_default: true,
                },
            );
        }
    }
}

/// Stored under the names the yt-dlp downloader gave these, so existing settings carry over.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, garde::Validate)]
#[serde(default)]
pub struct Downloads {
    #[serde(default, rename = "ytdlp_output_dir")]
    #[garde(skip)]
    pub downloader_output_dir: String,
    #[serde(default, rename = "ytdlp_options")]
    #[garde(skip)]
    pub downloader_options: DownloaderOptions,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, garde::Validate)]
#[serde(default)]
pub struct Spotify {
    /// Browser id hosting Spotify playback (`chrome`/`edge`/`brave`/`chromium`/`vivaldi`/`safari`); `None` picks the first available.
    #[serde(default)]
    #[garde(skip)]
    pub spotify_browser: Option<String>,
    /// Adopt a Connect device that is already playing (default) instead of starting on this app's own device.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub spotify_prefer_active_device: bool,
}

impl Default for Spotify {
    fn default() -> Self {
        Self {
            spotify_browser: None,
            spotify_prefer_active_device: true,
        }
    }
}

pub const DEFAULT_HUB_URL: &str = "https://public-sync.kopuz.moe";

pub fn is_public_hub(value: &str) -> bool {
    let value = value.trim();
    value.is_empty()
        || url::Url::parse(value).is_ok_and(|url| {
            url.host_str()
                .is_some_and(|host| host.trim_end_matches('.') == "public-sync.kopuz.moe")
        })
}

fn default_hub_url() -> String {
    DEFAULT_HUB_URL.to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, garde::Validate)]
#[serde(default)]
pub struct Hub {
    #[serde(default = "default_hub_url")]
    #[garde(custom(hub_endpoint_url))]
    pub hub_url: String,
    /// Synchronize encrypted library state (favorites, playlists, listens, queue) via the hub.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub hub_sync_enabled: bool,
    /// Allow other signed-in Kopuz devices to see and control this installation via the hub.
    #[serde(default = "default_true")]
    #[garde(skip)]
    pub hub_remote_control_enabled: bool,
    #[garde(skip)]
    pub hub_public_remote_control_enabled: bool,
}

impl Hub {
    pub fn remote_control_enabled(&self) -> bool {
        if is_public_hub(&self.hub_url) {
            self.hub_public_remote_control_enabled
        } else {
            self.hub_remote_control_enabled
        }
    }
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            hub_url: default_hub_url(),
            hub_sync_enabled: true,
            hub_remote_control_enabled: true,
            hub_public_remote_control_enabled: false,
        }
    }
}

pub const DEFAULT_LOG_COLLECTION_URL: &str = "https://logs.kopuz.moe";

fn default_log_collection_url() -> String {
    DEFAULT_LOG_COLLECTION_URL.to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, garde::Validate)]
#[serde(default)]
pub struct System {
    /// Opt-in chrome/Perfetto trace, read once at startup so a change needs a restart.
    #[serde(default)]
    #[garde(skip)]
    pub tracing_enabled: bool,
    #[serde(default = "default_auto_check_updates")]
    #[garde(skip)]
    pub auto_check_updates: bool,
    /// Desktop-only: closing the window hides it to the tray instead of quitting, so playback keeps running.
    #[serde(default)]
    #[garde(skip)]
    pub minimize_to_tray: bool,
    /// Asked after a networked source stops answering, to tell a dead connection from a dead server; empty skips the check.
    #[serde(default = "default_connectivity_check_urls")]
    #[garde(inner(custom(http_url)))]
    pub connectivity_check_urls: Vec<String>,
    /// Desktop-only: an `<ip>:<port>` the app's daemon also serves the API on, for `kopuzctl --address` and other clients; empty serves the local socket alone. Read at startup, so a change needs a restart.
    #[serde(default)]
    #[garde(custom(valid_listen_address))]
    pub listen_address: String,
    /// Opt-in automatic scrubbed log & crash report collection; `None` means the user has not answered yet (disabled until opted in).
    #[serde(default)]
    #[garde(skip)]
    pub log_collection_enabled: Option<bool>,
    /// HTTPS endpoint receiving scrubbed logs when collection is enabled; empty falls back to `DEFAULT_LOG_COLLECTION_URL`.
    #[serde(default = "default_log_collection_url")]
    #[garde(custom(log_collection_endpoint_url))]
    pub log_collection_url: String,
    /// Desktop-only: inhibit system sleep while playing, and display sleep in focused fullscreen.
    #[serde(default)]
    #[garde(skip)]
    pub stay_awake: bool,
    /// Desktop-only: register Kopuz to start automatically at OS login.
    #[serde(default)]
    #[garde(skip)]
    pub launch_at_login: bool,
}

impl Default for System {
    fn default() -> Self {
        Self {
            tracing_enabled: false,
            auto_check_updates: default_auto_check_updates(),
            minimize_to_tray: false,
            connectivity_check_urls: default_connectivity_check_urls(),
            listen_address: String::new(),
            log_collection_enabled: None,
            log_collection_url: default_log_collection_url(),
            stay_awake: false,
            launch_at_login: false,
        }
    }
}

impl System {
    /// The TCP address to serve on, if one is set and parses.
    pub fn listen_socket_address(&self) -> Option<std::net::SocketAddr> {
        let address = self.listen_address.trim();
        if address.is_empty() {
            return None;
        }
        address.parse().ok()
    }

    /// Whether optional log collection is explicitly opted in.
    pub fn log_collection_active(&self) -> bool {
        self.log_collection_enabled == Some(true)
    }

    /// Collector URL in effect, falling back to `DEFAULT_LOG_COLLECTION_URL` when left blank.
    pub fn resolved_log_collection_url(&self) -> &str {
        let url = self.log_collection_url.trim();
        if url.is_empty() {
            DEFAULT_LOG_COLLECTION_URL
        } else {
            url
        }
    }
}

fn valid_listen_address(value: &str, _: &()) -> garde::Result {
    let value = value.trim();
    if value.is_empty() || value.parse::<std::net::SocketAddr>().is_ok() {
        Ok(())
    } else {
        Err(garde::Error::new("not an <ip>:<port> address"))
    }
}

/// Cloudflare's captive-portal check answers 204, Mozilla's answers `success`; plain HTTP on purpose, so a portal can show itself.
pub const DEFAULT_CONNECTIVITY_CHECK_URLS: [&str; 2] = [
    "http://cp.cloudflare.com/generate_204",
    "http://detectportal.firefox.com/success.txt",
];

fn default_connectivity_check_urls() -> Vec<String> {
    DEFAULT_CONNECTIVITY_CHECK_URLS
        .iter()
        .map(|url| url.to_string())
        .collect()
}

fn http_url(value: &str, _: &()) -> garde::Result {
    let rest = value
        .strip_prefix("http://")
        .or_else(|| value.strip_prefix("https://"));
    match rest {
        Some(host) if !host.is_empty() && !host.starts_with('/') => Ok(()),
        _ => Err(garde::Error::new("not an http(s) address")),
    }
}

fn log_collection_endpoint_url(value: &str, _: &()) -> garde::Result {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let parsed =
        url::Url::parse(trimmed).map_err(|_| garde::Error::new("not a valid http(s) URL"))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(garde::Error::new(
            "log collection URL must not contain embedded credentials",
        ));
    }
    if parsed.host_str().is_none() {
        return Err(garde::Error::new("log collection URL must include a host"));
    }
    match parsed.scheme() {
        "https" => Ok(()),
        "http" if log_collection_transport_allowed(trimmed) => Ok(()),
        "http" => Err(garde::Error::new(
            "log collection URL must use https:// unless it is on localhost",
        )),
        _ => Err(garde::Error::new("not an http(s) address")),
    }
}

pub fn log_collection_transport_allowed(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return false;
    };
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    match parsed.scheme() {
        "https" => parsed.host_str().is_some(),
        "http" => match parsed.host() {
            Some(url::Host::Domain(name)) => name == "localhost",
            Some(url::Host::Ipv4(address)) => address.is_loopback(),
            Some(url::Host::Ipv6(address)) => address.is_loopback(),
            None => false,
        },
        _ => false,
    }
}

fn hub_endpoint_url(value: &str, _: &()) -> garde::Result {
    let host = match value.strip_prefix("https://") {
        Some(host) if !host.is_empty() && !host.starts_with('/') => return Ok(()),
        _ => match value.strip_prefix("http://") {
            Some(host) if !host.is_empty() && !host.starts_with('/') => host,
            _ => return Err(garde::Error::new("not an http(s) address")),
        },
    };
    if hub_http_is_loopback(host) {
        Ok(())
    } else {
        Err(garde::Error::new(
            "Hub URL must use https:// unless it is on localhost",
        ))
    }
}

pub fn hub_http_is_loopback(authority: &str) -> bool {
    let authority = authority.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains(['@', '\\']) {
        return false;
    }
    let Ok(url) = url::Url::parse(&format!("http://{authority}")) else {
        return false;
    };
    match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost",
        Some(url::Host::Ipv4(address)) => address.is_loopback(),
        Some(url::Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

pub fn hub_transport_allowed(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    url.strip_prefix("http://")
        .is_some_and(hub_http_is_loopback)
}

pub const DEFAULT_SYNC_INTERVAL_MINUTES: u32 = 24 * 60;

/// The longest interval the settings UI offers.
pub const MAX_SYNC_INTERVAL_MINUTES: u32 = 7 * 24 * 60;

fn default_sync_interval_minutes() -> u32 {
    DEFAULT_SYNC_INTERVAL_MINUTES
}

fn default_theme() -> String {
    "default".to_string()
}

fn default_discord_presence() -> Option<bool> {
    Some(true)
}

fn default_discord_presence_source() -> Option<bool> {
    Some(true)
}

fn default_discord_presence_listen_button() -> Option<bool> {
    Some(true)
}

fn default_discord_presence_upload_cover() -> Option<bool> {
    Some(false)
}

fn default_show_source_toggle() -> bool {
    true
}

fn default_auto_check_updates() -> bool {
    true
}

fn default_cover_art_darkening() -> u8 {
    60
}

pub fn default_sidebar_order() -> Vec<String> {
    vec![
        "home".to_string(),
        "search".to_string(),
        "library".to_string(),
        "albums".to_string(),
        "artists".to_string(),
        "playlists".to_string(),
        "favorites".to_string(),
        "radio".to_string(),
        "activity".to_string(),
        "downloader".to_string(),
    ]
}

fn default_volume_scroll_step() -> f32 {
    0.05
}

fn default_smart_crossfade() -> bool {
    true
}

fn default_crossfade_seconds() -> u8 {
    0
}

fn default_language() -> String {
    "auto".to_string()
}

/// Slider bound for `lyrics_offset_ms`; also enforced here since config files
/// and env vars can set it without going through the UI.
pub const LYRICS_OFFSET_LIMIT_MS: i32 = 1000;

fn deserialize_lyrics_offset_ms<'de, D>(deserializer: D) -> Result<i32, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(i32::deserialize(deserializer)?.clamp(-LYRICS_OFFSET_LIMIT_MS, LYRICS_OFFSET_LIMIT_MS))
}

/// The folder a fresh install scans. `directories` resolves the XDG layout
/// against `$HOME`, which on Android is a private app path with no music in it,
/// so point at the shared media directory the platform actually uses.
fn default_music_directory() -> PathBuf {
    if cfg!(target_os = "android") {
        return PathBuf::from("/storage/emulated/0/Music");
    }
    let dirs = directories::UserDirs::new();
    music_directory_of(
        dirs.as_ref().and_then(directories::UserDirs::audio_dir),
        dirs.as_ref().map(directories::UserDirs::home_dir),
    )
}

/// The XDG music folder, else `Music` under the home directory, which is where it would be had user-dirs named it.
fn music_directory_of(audio_dir: Option<&Path>, home_dir: Option<&Path>) -> PathBuf {
    audio_dir
        .map(Path::to_path_buf)
        .or_else(|| home_dir.map(|home| home.join("Music")))
        .unwrap_or_else(|| PathBuf::from("Music"))
}

#[cfg(test)]
mod tests {
    use super::{
        EqualizerSettings, ReplayGainInfo, ReplayGainMode, ReplayGainSettings, Settings,
        SettingsLayout, loudness_gain,
    };

    #[test]
    fn discord_names_follow_the_template_and_skip_blank_tags() {
        use crate::DiscordNameTemplate as T;
        let name = |template: T, title: &str, artist: &str| {
            template.activity_name(true, "Spotify", title, artist, false)
        };
        for (template, expected) in [
            (T::Kopuz, "Kopuz - on Spotify"),
            (T::Provider, "Spotify"),
            (T::Music, "Music"),
            (T::TrackTitle, "Time"),
            (T::Artist, "Pink Floyd"),
            (T::ArtistTitle, "Pink Floyd - Time"),
        ] {
            let shown = name(template, "Time", "Pink Floyd");
            assert_eq!(shown.as_deref(), Some(expected));
        }
        assert_eq!(name(T::ArtistTitle, "Time", " ").as_deref(), Some("Time"));
        assert_eq!(name(T::TrackTitle, "", "Pink Floyd"), None);
        let hidden = T::ArtistTitle.activity_name(false, "Spotify", "Time", "Pink Floyd", true);
        assert_eq!(hidden.as_deref(), Some("Kopuz"));
    }

    #[test]
    fn hub_cleartext_requires_a_loopback_host_without_userinfo() {
        for url in [
            "http://localhost:8080/api",
            "http://127.0.0.2",
            "http://[::1]:8090/",
        ] {
            assert!(super::hub_transport_allowed(url));
            assert!(super::hub_endpoint_url(url, &()).is_ok());
        }
        for url in [
            "http://localhost:80@example.org",
            "http://[::1]@example.org",
            "http://user@localhost",
            "http://example.org",
        ] {
            assert!(!super::hub_transport_allowed(url));
            assert!(super::hub_endpoint_url(url, &()).is_err());
        }
    }

    #[test]
    fn hosted_remote_control_requires_a_separate_opt_in() {
        let mut hub = super::Hub::default();
        assert_eq!(hub.hub_url, "https://public-sync.kopuz.moe");
        assert!(hub.hub_sync_enabled);
        for url in [
            super::DEFAULT_HUB_URL,
            "",
            "https://PUBLIC-SYNC.KOPUZ.MOE:443/",
            "https://public-sync.kopuz.moe./grpc",
        ] {
            hub.hub_url = url.into();
            assert!(!hub.remote_control_enabled());
        }
        hub.hub_public_remote_control_enabled = true;
        assert!(hub.remote_control_enabled());
        hub.hub_url = "https://public-sync.kopuz.moe.example.org".into();
        assert!(hub.remote_control_enabled());
        hub.hub_remote_control_enabled = false;
        assert!(!hub.remote_control_enabled());
    }

    #[test]
    fn a_saved_discord_provider_icon_loads_as_the_icon_it_drew() {
        let settings: Settings = toml::from_str("discord_presence_small_badge = \"ProviderIcon\"")
            .expect("existing settings still load");
        assert_eq!(
            settings.integrations.discord_presence_small_badge,
            super::DiscordSmallBadge::KopuzIcon
        );
    }

    #[test]
    fn a_settings_file_that_still_turns_on_musixmatch_loads() {
        let settings: Settings =
            toml::from_str("theme = \"light\"\nenable_musixmatch_lyrics = true")
                .expect("existing settings still load");
        assert_eq!(settings.ui.theme, "light");
        let saved = toml::to_string(&settings).expect("serialize");
        assert!(!saved.contains("musixmatch"));
    }

    #[test]
    fn retired_cover_strategies_keep_existing_settings_readable() {
        for strategy in [
            "MusicBrainzFirst",
            "LastFmFirst",
            "LastFmOnly",
            "MusicBrainzOnly",
        ] {
            let settings: Settings = toml::from_str(&format!(
                "theme = \"light\"\ncover_fetch_strategy = \"{strategy}\""
            ))
            .expect("existing settings still load");
            assert_eq!(settings.ui.theme, "light");
            assert_eq!(
                settings.library.cover_fetch_strategy,
                super::FetchStrategy::MusicBrainzOnly
            );
            let saved = toml::to_string(&settings).expect("serialize");
            assert!(saved.contains("cover_fetch_strategy = \"MusicBrainzOnly\""));
        }
    }

    fn tagged() -> ReplayGainInfo {
        ReplayGainInfo {
            track_gain_db: Some(-6.0),
            track_peak: Some(0.5),
            album_gain_db: Some(-3.0),
            album_peak: Some(0.9),
            loudness_db: None,
        }
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn off_leaves_the_signal_alone() {
        let settings = ReplayGainSettings::default();
        assert_eq!(settings.mode, ReplayGainMode::Off);
        assert_close(settings.linear_gain(tagged(), true), 1.0);
    }

    #[test]
    fn track_and_album_modes_pick_their_own_gain() {
        let track = ReplayGainSettings {
            mode: ReplayGainMode::Track,
            prevent_clipping: false,
            ..Default::default()
        };
        let album = ReplayGainSettings {
            mode: ReplayGainMode::Album,
            ..track
        };
        assert_close(
            track.linear_gain(tagged(), false),
            10.0_f32.powf(-6.0 / 20.0),
        );
        assert_close(
            album.linear_gain(tagged(), false),
            10.0_f32.powf(-3.0 / 20.0),
        );
    }

    #[test]
    fn auto_follows_the_album_context() {
        let settings = ReplayGainSettings {
            mode: ReplayGainMode::Auto,
            prevent_clipping: false,
            ..Default::default()
        };
        assert_close(
            settings.linear_gain(tagged(), true),
            10.0_f32.powf(-3.0 / 20.0),
        );
        assert_close(
            settings.linear_gain(tagged(), false),
            10.0_f32.powf(-6.0 / 20.0),
        );
    }

    #[test]
    fn preamp_and_fallback_apply_to_untagged_tracks() {
        let settings = ReplayGainSettings {
            mode: ReplayGainMode::Track,
            prevent_clipping: false,
            preamp_db: 2.0,
            fallback_gain_db: -4.0,
            normalize_loudness: true,
        };
        assert_close(
            settings.linear_gain(ReplayGainInfo::default(), false),
            10.0_f32.powf(-2.0 / 20.0),
        );
    }

    #[test]
    fn a_track_peak_never_bounds_the_album_gain() {
        let info = ReplayGainInfo {
            track_gain_db: Some(-6.0),
            track_peak: Some(0.5),
            album_gain_db: Some(6.0),
            album_peak: None,
            loudness_db: None,
        };
        let settings = ReplayGainSettings {
            mode: ReplayGainMode::Album,
            prevent_clipping: true,
            ..Default::default()
        };
        assert_close(settings.linear_gain(info, false), 10.0_f32.powf(6.0 / 20.0));
    }

    #[test]
    fn backing_values_keep_each_gain_with_its_own_peak() {
        let stream = ReplayGainInfo {
            track_gain_db: Some(6.0),
            ..Default::default()
        };
        let mut settings = ReplayGainSettings {
            mode: ReplayGainMode::Track,
            ..Default::default()
        };
        assert_close(
            settings.linear_gain_with_fallback(stream, tagged(), false),
            10.0_f32.powf(6.0 / 20.0),
        );
        settings.mode = ReplayGainMode::Album;
        assert_close(
            settings.linear_gain_with_fallback(stream, tagged(), true),
            10.0_f32.powf(-3.0 / 20.0),
        );
    }

    #[test]
    fn an_album_peak_from_the_same_analysis_bounds_track_gain() {
        let stream = ReplayGainInfo {
            track_gain_db: Some(6.0),
            album_peak: Some(0.8),
            ..Default::default()
        };
        let settings = ReplayGainSettings {
            mode: ReplayGainMode::Track,
            ..Default::default()
        };
        assert_close(settings.linear_gain(stream, false), 1.25);
        assert_close(
            settings.linear_gain_with_fallback(ReplayGainInfo::default(), stream, false),
            1.25,
        );
    }

    #[test]
    fn clip_prevention_caps_the_gain_at_the_stored_peak() {
        let info = ReplayGainInfo {
            track_gain_db: Some(6.0),
            track_peak: Some(0.8),
            ..Default::default()
        };
        let settings = ReplayGainSettings {
            mode: ReplayGainMode::Track,
            prevent_clipping: true,
            ..Default::default()
        };
        assert_close(settings.linear_gain(info, false), 1.25);

        let unclamped = ReplayGainSettings {
            prevent_clipping: false,
            ..settings
        };
        assert_close(
            unclamped.linear_gain(info, false),
            10.0_f32.powf(6.0 / 20.0),
        );
    }

    #[test]
    fn loudness_maps_to_attenuation_only() {
        assert_close(loudness_gain(6.0), 10.0_f32.powf(-6.0 / 20.0));
        assert_close(loudness_gain(0.0), 1.0);
        assert_close(loudness_gain(-4.0), 1.0);
        assert_close(loudness_gain(40.0), 0.1);
        assert_close(loudness_gain(f32::NAN), 1.0);
    }

    #[test]
    fn service_loudness_levels_a_track_without_replay_gain() {
        let loud = ReplayGainInfo {
            loudness_db: Some(9.0),
            ..Default::default()
        };
        let settings = ReplayGainSettings::default();
        assert!(settings.normalize_loudness);
        assert_close(
            settings.linear_gain_with_fallback(ReplayGainInfo::default(), loud, false),
            10.0_f32.powf(-9.0 / 20.0),
        );
        assert_close(
            settings.linear_gain_with_fallback(
                ReplayGainInfo::default(),
                ReplayGainInfo::default(),
                false,
            ),
            1.0,
        );

        let off = ReplayGainSettings {
            normalize_loudness: false,
            ..settings
        };
        assert_close(
            off.linear_gain_with_fallback(ReplayGainInfo::default(), loud, false),
            1.0,
        );

        // Tagged ReplayGain wins over the service measurement.
        let track = ReplayGainSettings {
            mode: ReplayGainMode::Track,
            prevent_clipping: false,
            ..settings
        };
        assert_close(
            track.linear_gain_with_fallback(tagged(), loud, false),
            10.0_f32.powf(-6.0 / 20.0),
        );
        assert_close(
            track.linear_gain_with_fallback(ReplayGainInfo::default(), loud, false),
            10.0_f32.powf(-9.0 / 20.0),
        );
    }

    #[test]
    fn settings_without_the_loudness_key_normalise() {
        let settings: ReplayGainSettings = serde_json::from_str(r#"{"mode":"Off"}"#).unwrap();
        assert!(settings.normalize_loudness);
    }

    /// Manual +3 preamp; profiles "a" and "b"; "a" is the rule for `dac`.
    fn ruled_equalizer() -> EqualizerSettings {
        let profile = |name: &str, preamp_db| super::EqProfile {
            name: name.into(),
            preamp_db,
            bands: Vec::new(),
            auto_preamp: false,
            bass_db: None,
            treble_db: None,
        };
        EqualizerSettings {
            enabled: true,
            preamp_db: 3.0,
            profiles: vec![profile("a", -1.0), profile("b", -2.0)],
            device_profiles: [("dac".to_string(), "a".to_string())].into(),
            ..Default::default()
        }
    }

    #[test]
    fn an_edit_under_a_device_rule_changes_its_profile_and_not_the_manual_curve() {
        let stored = ruled_equalizer();
        let mut edited = stored.resolved_for_device(Some("dac"));
        assert_eq!(edited.preamp_db, -1.0);
        edited.preamp_db = -6.0;
        edited.limiter = false;

        let kept = stored.keep_edit(edited.clone(), Some("dac"));
        assert_eq!(
            kept.resolved_for_device(Some("dac")),
            edited_view(&kept, &edited)
        );
        assert_eq!(kept.preamp_db, 3.0, "the manual curve stays");
        assert!(!kept.limiter, "the limiter belongs to every output");
        assert_eq!(kept.profiles[0].preamp_db, -6.0);
        assert_eq!(kept.device_profiles, stored.device_profiles);
        assert_eq!(kept.resolved_for_device(Some("phones")).preamp_db, 3.0);
    }

    #[test]
    fn a_profile_plays_the_shelves_it_holds_and_leaves_the_others() {
        let mut stored = ruled_equalizer();
        stored.bass_db = 5.0;
        stored.treble_db = 4.0;
        stored.profiles[0].bass_db = Some(2.0);

        let mut edited = stored.resolved_for_device(Some("dac"));
        assert_eq!((edited.bass_db, edited.treble_db), (2.0, 4.0));
        edited.bass_db = 3.0;
        edited.treble_db = 1.0;
        let kept = stored.keep_edit(edited, Some("dac"));
        assert_eq!(kept.profiles[0].bass_db, Some(3.0));
        assert_eq!(kept.profiles[0].treble_db, None);
        assert_eq!((kept.bass_db, kept.treble_db), (5.0, 1.0));

        let mut other = kept.resolved_for_device(Some("dac"));
        let plain = other.profiles[1].clone();
        other.apply_profile(&plain);
        let kept = kept.keep_edit(other, Some("dac"));
        assert_eq!(kept.device_profiles["dac"], "b");
        assert_eq!(kept.bass_db, 5.0, "the old rule's shelf is not the user's");
    }

    #[test]
    fn a_profile_saved_before_it_held_shelves_still_loads() {
        let old = r#"{"name":"a","preamp_db":-1.0,"bands":[],"auto_preamp":false}"#;
        let profile: super::EqProfile = serde_json::from_str(old).expect("an old profile");
        assert_eq!((profile.bass_db, profile.treble_db), (None, None));
        assert_eq!(serde_json::to_string(&profile).expect("json"), old);
    }

    /// `edited` with the profiles the edit was kept in.
    fn edited_view(kept: &EqualizerSettings, edited: &EqualizerSettings) -> EqualizerSettings {
        EqualizerSettings {
            profiles: kept.profiles.clone(),
            ..edited.clone()
        }
    }

    #[test]
    fn a_profile_picked_under_a_device_rule_becomes_the_rule() {
        let stored = ruled_equalizer();
        let mut edited = stored.resolved_for_device(Some("dac"));
        edited.apply_profile(&stored.profiles[1]);
        let kept = stored.keep_edit(edited, Some("dac"));
        assert_eq!(kept.device_profiles["dac"], "b");
        assert_eq!(kept.profiles, stored.profiles);
        assert_eq!(kept.preamp_db, 3.0);
    }

    #[test]
    fn deleting_the_ruling_profile_returns_to_the_manual_curve() {
        let stored = ruled_equalizer();
        let mut edited = stored.resolved_for_device(Some("dac"));
        edited.profiles.remove(0);
        edited.device_profiles.clear();
        edited.active_profile = None;
        let kept = stored.keep_edit(edited, Some("dac"));
        assert_eq!(kept.resolved_for_device(Some("dac")).preamp_db, 3.0);
        assert_eq!(kept.active_profile, None);
    }

    #[test]
    fn without_a_rule_an_edit_is_the_manual_curve() {
        let stored = ruled_equalizer();
        let mut edited = stored.resolved_for_device(Some("phones"));
        edited.preamp_db = 1.0;
        assert_eq!(stored.keep_edit(edited.clone(), Some("phones")), edited);
    }

    #[test]
    fn legacy_five_band_custom_eq_migrates_to_nearest_slots() {
        let json = r#"{
            "enabled": true,
            "preset": "Custom",
            "bands": [3.0, 0.0, 5.0, -2.0, 4.0],
            "preamp_db": 0.0
        }"#;

        let eq: EqualizerSettings = serde_json::from_str(json).unwrap();

        assert_eq!(
            eq.bands,
            [0.0, 3.0, 0.0, 0.0, 0.0, 5.0, 0.0, -2.0, 0.0, 4.0]
        );
    }

    #[test]
    fn modern_ten_band_eq_round_trips_unchanged() {
        let bands = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
        let json = format!(
            r#"{{ "enabled": true, "preset": "Custom", "bands": {bands:?}, "preamp_db": 0.0 }}"#
        );

        let eq: EqualizerSettings = serde_json::from_str(&json).unwrap();

        assert_eq!(eq.bands, bands);
    }

    #[test]
    fn settings_layout_is_backward_compatible_and_deserializes_top_bar() {
        let default_settings: Settings = serde_json::from_str("{}").unwrap();
        let top_bar_settings: Settings =
            serde_json::from_str(r#"{"settings_layout":"TopBar"}"#).unwrap();

        assert_eq!(default_settings.ui.settings_layout, SettingsLayout::Cd);
        assert_eq!(top_bar_settings.ui.settings_layout, SettingsLayout::TopBar);
    }

    /// Settings saved before the key existed keep syncing daily rather than never.
    #[test]
    fn a_settings_file_without_a_sync_interval_reads_as_a_day() {
        let settings: Settings = serde_json::from_str("{}").expect("empty settings parse");
        assert_eq!(settings.library.sync_interval_minutes, 24 * 60);
        let never: Settings =
            serde_json::from_str(r#"{"sync_interval_minutes":0}"#).expect("explicit zero parses");
        assert_eq!(never.library.sync_interval_minutes, 0);
    }

    /// Nothing stored reads as the defaults, the default folder source and its music folder included.
    #[test]
    fn an_empty_document_reads_as_the_defaults() {
        let settings: Settings = serde_json::from_str("{}").expect("empty settings parse");
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn with_no_user_dirs_file_the_music_folder_is_under_home() {
        use std::path::{Path, PathBuf};
        let home = Path::new("/home/someone");
        assert_eq!(
            super::music_directory_of(None, Some(home)),
            PathBuf::from("/home/someone/Music")
        );
        assert_eq!(
            super::music_directory_of(Some(Path::new("/srv/tunes")), Some(home)),
            PathBuf::from("/srv/tunes")
        );
    }

    #[test]
    fn log_collection_defaults_to_undecided_and_disabled() {
        let settings = Settings::default();
        assert_eq!(settings.system.log_collection_enabled, None);
        assert!(!settings.system.log_collection_active());
        assert_eq!(
            settings.system.resolved_log_collection_url(),
            super::DEFAULT_LOG_COLLECTION_URL
        );
    }

    #[test]
    fn log_collection_url_requires_https_except_loopback_and_forbids_userinfo() {
        use garde::Validate;
        for ok in [
            "",
            "https://logs.kopuz.moe",
            "https://logs.example.org/ingest",
            "http://localhost:8080/ingest",
            "http://127.0.0.1:9000",
            "http://[::1]:9000/v1/logs",
        ] {
            let mut settings = Settings::default();
            settings.system.log_collection_url = ok.into();
            assert!(settings.system.validate().is_ok(), "should accept {ok:?}");
        }
        for bad in [
            "http://logs.kopuz.moe",
            "http://192.168.1.50:8080",
            "https://user:secret@logs.kopuz.moe",
            "ftp://logs.kopuz.moe",
            "not-a-url",
        ] {
            let mut settings = Settings::default();
            settings.system.log_collection_url = bad.into();
            assert!(settings.system.validate().is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn log_collection_choice_persists_explicit_false_distinct_from_undecided() {
        let dir =
            std::env::temp_dir().join(format!("kopuz-log-consent-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.toml");

        let initial = crate::store::FileLayers::read(&path).settings().unwrap();
        assert_eq!(initial.system.log_collection_enabled, None);

        let mut declined = initial.clone();
        declined.system.log_collection_enabled = Some(false);
        crate::store::save_settings(
            &path,
            &declined,
            &[crate::SettingKey::System(
                crate::SystemKey::LogCollectionEnabled,
            )],
        )
        .unwrap();

        let reloaded = crate::store::FileLayers::read(&path).settings().unwrap();
        assert_eq!(reloaded.system.log_collection_enabled, Some(false));
        assert!(!reloaded.system.log_collection_active());

        let mut accepted = reloaded;
        accepted.system.log_collection_enabled = Some(true);
        crate::store::save_settings(
            &path,
            &accepted,
            &[crate::SettingKey::System(
                crate::SystemKey::LogCollectionEnabled,
            )],
        )
        .unwrap();

        let reloaded = crate::store::FileLayers::read(&path).settings().unwrap();
        assert_eq!(reloaded.system.log_collection_enabled, Some(true));
        assert!(reloaded.system.log_collection_active());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
