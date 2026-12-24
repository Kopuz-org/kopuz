//! `config::Settings` <-> the flat wire `Config` message, every setting included.

use crate::*;

pub fn back_behavior_to_proto(value: config::BackBehavior) -> BackBehavior {
    match value {
        config::BackBehavior::RewindThenPrev => BackBehavior::RewindThenPrev,
        config::BackBehavior::AlwaysPrev => BackBehavior::AlwaysPrev,
    }
}

pub fn back_behavior_from_proto(value: i32) -> config::BackBehavior {
    match BackBehavior::try_from(value).unwrap_or(BackBehavior::Unspecified) {
        BackBehavior::RewindThenPrev => config::BackBehavior::RewindThenPrev,
        BackBehavior::AlwaysPrev => config::BackBehavior::AlwaysPrev,
        BackBehavior::Unspecified => config::BackBehavior::default(),
    }
}

pub fn channel_mode_to_proto(value: config::ChannelMode) -> ChannelMode {
    match value {
        config::ChannelMode::Stereo => ChannelMode::Stereo,
        config::ChannelMode::Mono => ChannelMode::Mono,
        config::ChannelMode::LeftOnly => ChannelMode::LeftOnly,
        config::ChannelMode::RightOnly => ChannelMode::RightOnly,
        config::ChannelMode::SwapLeftRight => ChannelMode::SwapLeftRight,
    }
}

pub fn channel_mode_from_proto(value: i32) -> config::ChannelMode {
    match ChannelMode::try_from(value).unwrap_or(ChannelMode::Unspecified) {
        ChannelMode::Stereo => config::ChannelMode::Stereo,
        ChannelMode::Mono => config::ChannelMode::Mono,
        ChannelMode::LeftOnly => config::ChannelMode::LeftOnly,
        ChannelMode::RightOnly => config::ChannelMode::RightOnly,
        ChannelMode::SwapLeftRight => config::ChannelMode::SwapLeftRight,
        ChannelMode::Unspecified => config::ChannelMode::default(),
    }
}

pub fn stream_quality_to_proto(value: config::StreamQuality) -> StreamQuality {
    match value {
        config::StreamQuality::Low => StreamQuality::Low,
        config::StreamQuality::Normal => StreamQuality::Normal,
        config::StreamQuality::High => StreamQuality::High,
    }
}

pub fn stream_quality_from_proto(value: i32) -> config::StreamQuality {
    match StreamQuality::try_from(value).unwrap_or(StreamQuality::Unspecified) {
        StreamQuality::Low => config::StreamQuality::Low,
        StreamQuality::Normal => config::StreamQuality::Normal,
        StreamQuality::High => config::StreamQuality::High,
        StreamQuality::Unspecified => config::StreamQuality::default(),
    }
}

pub fn device_change_behavior_to_proto(
    value: config::DeviceChangeBehavior,
) -> DeviceChangeBehavior {
    match value {
        config::DeviceChangeBehavior::Resume => DeviceChangeBehavior::Resume,
        config::DeviceChangeBehavior::Pause => DeviceChangeBehavior::Pause,
    }
}

pub fn device_change_behavior_from_proto(value: i32) -> config::DeviceChangeBehavior {
    match DeviceChangeBehavior::try_from(value).unwrap_or(DeviceChangeBehavior::Unspecified) {
        DeviceChangeBehavior::Resume => config::DeviceChangeBehavior::Resume,
        DeviceChangeBehavior::Pause => config::DeviceChangeBehavior::Pause,
        DeviceChangeBehavior::Unspecified => config::DeviceChangeBehavior::default(),
    }
}

pub fn fetch_strategy_to_proto(value: config::FetchStrategy) -> FetchStrategy {
    match value {
        config::FetchStrategy::MusicBrainzOnly => FetchStrategy::MusicBrainzOnly,
    }
}

pub fn fetch_strategy_from_proto(value: i32) -> config::FetchStrategy {
    match FetchStrategy::try_from(value).unwrap_or(FetchStrategy::Unspecified) {
        FetchStrategy::MusicBrainzOnly => config::FetchStrategy::MusicBrainzOnly,
        FetchStrategy::Unspecified => config::FetchStrategy::default(),
    }
}

pub fn offline_quality_to_proto(value: config::OfflineQuality) -> OfflineQuality {
    match value {
        config::OfflineQuality::Kbps128 => OfflineQuality::Kbps128,
        config::OfflineQuality::Kbps160 => OfflineQuality::Kbps160,
        config::OfflineQuality::Kbps192 => OfflineQuality::Kbps192,
        config::OfflineQuality::Kbps256 => OfflineQuality::Kbps256,
        config::OfflineQuality::Kbps320 => OfflineQuality::Kbps320,
        config::OfflineQuality::Original => OfflineQuality::Original,
    }
}

pub fn offline_quality_from_proto(value: i32) -> config::OfflineQuality {
    match OfflineQuality::try_from(value).unwrap_or(OfflineQuality::Unspecified) {
        OfflineQuality::Kbps128 => config::OfflineQuality::Kbps128,
        OfflineQuality::Kbps160 => config::OfflineQuality::Kbps160,
        OfflineQuality::Kbps192 => config::OfflineQuality::Kbps192,
        OfflineQuality::Kbps256 => config::OfflineQuality::Kbps256,
        OfflineQuality::Kbps320 => config::OfflineQuality::Kbps320,
        OfflineQuality::Original => config::OfflineQuality::Original,
        OfflineQuality::Unspecified => config::OfflineQuality::default(),
    }
}

pub fn player_bar_position_to_proto(value: config::PlayerBarPosition) -> PlayerBarPosition {
    match value {
        config::PlayerBarPosition::Bottom => PlayerBarPosition::Bottom,
        config::PlayerBarPosition::Top => PlayerBarPosition::Top,
    }
}

pub fn player_bar_position_from_proto(value: i32) -> config::PlayerBarPosition {
    match PlayerBarPosition::try_from(value).unwrap_or(PlayerBarPosition::Unspecified) {
        PlayerBarPosition::Bottom => config::PlayerBarPosition::Bottom,
        PlayerBarPosition::Top => config::PlayerBarPosition::Top,
        PlayerBarPosition::Unspecified => config::PlayerBarPosition::default(),
    }
}

pub fn sample_rate_mode_to_proto(value: config::SampleRateMode) -> SampleRateMode {
    match value {
        config::SampleRateMode::System => SampleRateMode::System,
        config::SampleRateMode::Source => SampleRateMode::Source,
        config::SampleRateMode::Fixed => SampleRateMode::Fixed,
    }
}

pub fn sample_rate_mode_from_proto(value: i32) -> config::SampleRateMode {
    match SampleRateMode::try_from(value).unwrap_or(SampleRateMode::Unspecified) {
        SampleRateMode::System => config::SampleRateMode::System,
        SampleRateMode::Source => config::SampleRateMode::Source,
        SampleRateMode::Fixed => config::SampleRateMode::Fixed,
        SampleRateMode::Unspecified => config::SampleRateMode::default(),
    }
}

pub fn settings_layout_to_proto(value: config::SettingsLayout) -> SettingsLayout {
    match value {
        config::SettingsLayout::Cd => SettingsLayout::Cd,
        config::SettingsLayout::TopBar => SettingsLayout::TopBar,
    }
}

pub fn settings_layout_from_proto(value: i32) -> config::SettingsLayout {
    match SettingsLayout::try_from(value).unwrap_or(SettingsLayout::Unspecified) {
        SettingsLayout::Cd => config::SettingsLayout::Cd,
        SettingsLayout::TopBar => config::SettingsLayout::TopBar,
        SettingsLayout::Unspecified => config::SettingsLayout::default(),
    }
}

pub fn titlebar_mode_to_proto(value: config::TitlebarMode) -> TitlebarMode {
    match value {
        config::TitlebarMode::Custom => TitlebarMode::Custom,
        config::TitlebarMode::System => TitlebarMode::System,
        config::TitlebarMode::Off => TitlebarMode::Off,
    }
}

pub fn titlebar_mode_from_proto(value: i32) -> config::TitlebarMode {
    match TitlebarMode::try_from(value).unwrap_or(TitlebarMode::Unspecified) {
        TitlebarMode::Custom => config::TitlebarMode::Custom,
        TitlebarMode::System => config::TitlebarMode::System,
        TitlebarMode::Off => config::TitlebarMode::Off,
        TitlebarMode::Unspecified => config::TitlebarMode::default(),
    }
}

pub fn ui_style_to_proto(value: config::UiStyle) -> UiStyle {
    match value {
        config::UiStyle::Normal => UiStyle::Normal,
        config::UiStyle::Vaxry => UiStyle::Vaxry,
        config::UiStyle::Material3 => UiStyle::Material3,
    }
}

pub fn ui_style_from_proto(value: i32) -> config::UiStyle {
    match UiStyle::try_from(value).unwrap_or(UiStyle::Unspecified) {
        UiStyle::Normal => config::UiStyle::Normal,
        UiStyle::Vaxry => config::UiStyle::Vaxry,
        UiStyle::Material3 => config::UiStyle::Material3,
        UiStyle::Unspecified => config::UiStyle::default(),
    }
}

pub fn eq_preset_to_proto(value: config::EqPreset) -> EqPreset {
    match value {
        config::EqPreset::Flat => EqPreset::Flat,
        config::EqPreset::BassBoost => EqPreset::BassBoost,
        config::EqPreset::TrebleBoost => EqPreset::TrebleBoost,
        config::EqPreset::VocalBoost => EqPreset::VocalBoost,
        config::EqPreset::Loudness => EqPreset::Loudness,
        config::EqPreset::Custom => EqPreset::Custom,
    }
}

pub fn eq_preset_from_proto(value: i32) -> config::EqPreset {
    match EqPreset::try_from(value).unwrap_or(EqPreset::Unspecified) {
        EqPreset::Flat => config::EqPreset::Flat,
        EqPreset::BassBoost => config::EqPreset::BassBoost,
        EqPreset::TrebleBoost => config::EqPreset::TrebleBoost,
        EqPreset::VocalBoost => config::EqPreset::VocalBoost,
        EqPreset::Loudness => config::EqPreset::Loudness,
        EqPreset::Custom => config::EqPreset::Custom,
        EqPreset::Unspecified => config::EqPreset::default(),
    }
}

pub fn track_sort_field_to_proto(value: config::TrackSortField) -> TrackSortField {
    match value {
        config::TrackSortField::Title => TrackSortField::Title,
        config::TrackSortField::Artist => TrackSortField::Artist,
        config::TrackSortField::Album => TrackSortField::Album,
        config::TrackSortField::Duration => TrackSortField::Duration,
        config::TrackSortField::DateAdded => TrackSortField::DateAdded,
    }
}

pub fn track_sort_field_from_proto(value: i32) -> config::TrackSortField {
    match TrackSortField::try_from(value).unwrap_or(TrackSortField::Unspecified) {
        TrackSortField::Title => config::TrackSortField::Title,
        TrackSortField::Artist => config::TrackSortField::Artist,
        TrackSortField::Album => config::TrackSortField::Album,
        TrackSortField::Duration => config::TrackSortField::Duration,
        TrackSortField::DateAdded => config::TrackSortField::DateAdded,
        TrackSortField::Unspecified => config::TrackSortField::Title,
    }
}

pub fn saved_folder_source_to_proto(value: &config::SavedLocalSource) -> SavedFolderSource {
    SavedFolderSource {
        id: value.id.clone(),
        name: value.name.clone(),
        directories: value
            .directories
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
    }
}

pub fn saved_folder_source_from_proto(value: &SavedFolderSource) -> config::SavedLocalSource {
    config::SavedLocalSource {
        id: value.id.clone(),
        name: value.name.clone(),
        directories: value
            .directories
            .iter()
            .map(std::path::PathBuf::from)
            .collect(),
    }
}

pub fn registry_entry_to_proto(value: &config::RegistryEntry) -> RegistryEntry {
    RegistryEntry {
        url: value.url.clone(),
        enabled: value.enabled,
        is_default: value.is_default,
    }
}

pub fn registry_entry_from_proto(value: &RegistryEntry) -> config::RegistryEntry {
    config::RegistryEntry {
        url: value.url.clone(),
        enabled: value.enabled,
        is_default: value.is_default,
    }
}

pub fn custom_theme_to_proto(value: &config::CustomTheme) -> CustomTheme {
    CustomTheme {
        name: value.name.clone(),
        vars: value.vars.clone().into_iter().collect(),
    }
}

pub fn custom_theme_from_proto(value: &CustomTheme) -> config::CustomTheme {
    config::CustomTheme {
        name: value.name.clone(),
        vars: value.vars.clone().into_iter().collect(),
    }
}
pub fn eq_filter_kind_to_proto(value: config::EqFilterKind) -> EqFilterKind {
    match value {
        config::EqFilterKind::Peak => EqFilterKind::Peak,
        config::EqFilterKind::LowShelf => EqFilterKind::LowShelf,
        config::EqFilterKind::HighShelf => EqFilterKind::HighShelf,
        config::EqFilterKind::LowPass => EqFilterKind::LowPass,
        config::EqFilterKind::HighPass => EqFilterKind::HighPass,
        config::EqFilterKind::Notch => EqFilterKind::Notch,
        config::EqFilterKind::BandPass => EqFilterKind::BandPass,
        config::EqFilterKind::AllPass => EqFilterKind::AllPass,
    }
}

pub fn eq_filter_kind_from_proto(value: i32) -> config::EqFilterKind {
    match EqFilterKind::try_from(value).unwrap_or(EqFilterKind::Unspecified) {
        EqFilterKind::Unspecified | EqFilterKind::Peak => config::EqFilterKind::Peak,
        EqFilterKind::LowShelf => config::EqFilterKind::LowShelf,
        EqFilterKind::HighShelf => config::EqFilterKind::HighShelf,
        EqFilterKind::LowPass => config::EqFilterKind::LowPass,
        EqFilterKind::HighPass => config::EqFilterKind::HighPass,
        EqFilterKind::Notch => config::EqFilterKind::Notch,
        EqFilterKind::BandPass => config::EqFilterKind::BandPass,
        EqFilterKind::AllPass => config::EqFilterKind::AllPass,
    }
}

pub fn parametric_band_to_proto(value: &config::ParametricBand) -> ParametricBand {
    ParametricBand {
        enabled: value.enabled,
        kind: eq_filter_kind_to_proto(value.kind) as i32,
        frequency: value.frequency,
        gain_db: value.gain_db,
        q: value.q,
    }
}

pub fn parametric_band_from_proto(value: &ParametricBand) -> config::ParametricBand {
    config::ParametricBand {
        enabled: value.enabled,
        kind: eq_filter_kind_from_proto(value.kind),
        frequency: value.frequency,
        gain_db: value.gain_db,
        q: value.q,
    }
}

pub fn eq_profile_to_proto(value: &config::EqProfile) -> EqProfile {
    EqProfile {
        name: value.name.clone(),
        preamp_db: value.preamp_db,
        bands: value.bands.iter().map(parametric_band_to_proto).collect(),
        auto_preamp: Some(value.auto_preamp),
    }
}

pub fn eq_profile_from_proto(value: &EqProfile) -> config::EqProfile {
    config::EqProfile {
        name: value.name.clone(),
        preamp_db: value.preamp_db,
        bands: value.bands.iter().map(parametric_band_from_proto).collect(),
        auto_preamp: value.auto_preamp.unwrap_or(true),
    }
}

pub fn equalizer_to_proto(value: &config::EqualizerSettings) -> EqualizerSettings {
    EqualizerSettings {
        enabled: value.enabled,
        preset: eq_preset_to_proto(value.preset) as i32,
        bands: value.bands.to_vec(),
        preamp_db: value.preamp_db,
        parametric_mode: value.parametric_mode,
        parametric_bands: value
            .parametric_bands
            .iter()
            .map(parametric_band_to_proto)
            .collect(),
        auto_preamp: Some(value.auto_preamp),
        limiter: Some(value.limiter),
        bass_db: value.bass_db,
        treble_db: value.treble_db,
        profiles: value.profiles.iter().map(eq_profile_to_proto).collect(),
        active_profile: value.active_profile.clone(),
        device_profiles: value
            .device_profiles
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    }
}

/// The band count is fixed at ten. A message carrying anything else is
/// malformed, so the defaults stand rather than a partially applied curve.
pub fn equalizer_from_proto(value: Option<&EqualizerSettings>) -> config::EqualizerSettings {
    let Some(value) = value else {
        return config::EqualizerSettings::default();
    };
    let bands = <[f32; 10]>::try_from(value.bands.as_slice())
        .unwrap_or_else(|_| config::EqualizerSettings::default().bands);
    config::EqualizerSettings {
        enabled: value.enabled,
        preset: eq_preset_from_proto(value.preset),
        bands,
        preamp_db: value.preamp_db,
        parametric_mode: value.parametric_mode,
        parametric_bands: value
            .parametric_bands
            .iter()
            .map(parametric_band_from_proto)
            .collect(),
        auto_preamp: value.auto_preamp.unwrap_or(true),
        limiter: value.limiter.unwrap_or(true),
        bass_db: value.bass_db,
        treble_db: value.treble_db,
        profiles: value.profiles.iter().map(eq_profile_from_proto).collect(),
        active_profile: value.active_profile.clone(),
        device_profiles: value
            .device_profiles
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    }
}

pub fn replay_gain_mode_to_proto(value: config::ReplayGainMode) -> ReplayGainMode {
    match value {
        config::ReplayGainMode::Off => ReplayGainMode::Off,
        config::ReplayGainMode::Track => ReplayGainMode::Track,
        config::ReplayGainMode::Album => ReplayGainMode::Album,
        config::ReplayGainMode::Auto => ReplayGainMode::Auto,
    }
}

pub fn replay_gain_mode_from_proto(value: i32) -> config::ReplayGainMode {
    match ReplayGainMode::try_from(value).unwrap_or(ReplayGainMode::Unspecified) {
        ReplayGainMode::Off => config::ReplayGainMode::Off,
        ReplayGainMode::Track => config::ReplayGainMode::Track,
        ReplayGainMode::Album => config::ReplayGainMode::Album,
        ReplayGainMode::Auto => config::ReplayGainMode::Auto,
        ReplayGainMode::Unspecified => config::ReplayGainMode::default(),
    }
}

pub fn replay_gain_to_proto(value: config::ReplayGainSettings) -> ReplayGainSettings {
    ReplayGainSettings {
        mode: replay_gain_mode_to_proto(value.mode) as i32,
        prevent_clipping: value.prevent_clipping,
        preamp_db: value.preamp_db,
        fallback_gain_db: value.fallback_gain_db,
        normalize_loudness: Some(value.normalize_loudness),
    }
}

pub fn replay_gain_from_proto(value: Option<&ReplayGainSettings>) -> config::ReplayGainSettings {
    let Some(value) = value else {
        return config::ReplayGainSettings::default();
    };
    config::ReplayGainSettings {
        mode: replay_gain_mode_from_proto(value.mode),
        prevent_clipping: value.prevent_clipping,
        preamp_db: value.preamp_db,
        fallback_gain_db: value.fallback_gain_db,
        normalize_loudness: value.normalize_loudness.unwrap_or(true),
    }
}

pub fn downloader_options_to_proto(value: &config::DownloaderOptions) -> DownloaderOptions {
    DownloaderOptions {
        embed_metadata: value.embed_metadata,
        embed_thumbnail: value.embed_thumbnail,
        write_thumbnail: value.write_thumbnail,
        organize_by_album: value.organize_by_album,
        overwrite_existing: value.overwrite_existing,
    }
}

pub fn downloader_options_from_proto(
    value: Option<&DownloaderOptions>,
) -> config::DownloaderOptions {
    let Some(value) = value else {
        return config::DownloaderOptions::default();
    };
    config::DownloaderOptions {
        embed_metadata: value.embed_metadata,
        embed_thumbnail: value.embed_thumbnail,
        write_thumbnail: value.write_thumbnail,
        organize_by_album: value.organize_by_album,
        overwrite_existing: value.overwrite_existing,
    }
}

pub fn romanize_scripts_to_proto(value: config::RomanizeScripts) -> RomanizeScripts {
    RomanizeScripts {
        japanese: value.japanese,
        chinese: value.chinese,
        korean: value.korean,
        cyrillic: value.cyrillic,
        greek: value.greek,
        arabic: value.arabic,
        other: value.other,
    }
}

pub fn romanize_scripts_from_proto(value: Option<&RomanizeScripts>) -> config::RomanizeScripts {
    let Some(value) = value else {
        return config::RomanizeScripts::default();
    };
    config::RomanizeScripts {
        japanese: value.japanese,
        chinese: value.chinese,
        korean: value.korean,
        cyrillic: value.cyrillic,
        greek: value.greek,
        arabic: value.arabic,
        other: value.other,
    }
}

pub fn discord_name_template_to_proto(value: config::DiscordNameTemplate) -> DiscordNameTemplate {
    match value {
        config::DiscordNameTemplate::Kopuz => DiscordNameTemplate::Kopuz,
        config::DiscordNameTemplate::Provider => DiscordNameTemplate::Provider,
        config::DiscordNameTemplate::Music => DiscordNameTemplate::Music,
        config::DiscordNameTemplate::TrackTitle => DiscordNameTemplate::TrackTitle,
        config::DiscordNameTemplate::Artist => DiscordNameTemplate::Artist,
        config::DiscordNameTemplate::AlbumArtist => DiscordNameTemplate::AlbumArtist,
        config::DiscordNameTemplate::ArtistTitle => DiscordNameTemplate::ArtistTitle,
    }
}

pub fn discord_name_template_from_proto(value: i32) -> config::DiscordNameTemplate {
    match DiscordNameTemplate::try_from(value).unwrap_or(DiscordNameTemplate::Unspecified) {
        DiscordNameTemplate::Kopuz => config::DiscordNameTemplate::Kopuz,
        DiscordNameTemplate::Provider => config::DiscordNameTemplate::Provider,
        DiscordNameTemplate::Music => config::DiscordNameTemplate::Music,
        DiscordNameTemplate::TrackTitle => config::DiscordNameTemplate::TrackTitle,
        DiscordNameTemplate::Artist => config::DiscordNameTemplate::Artist,
        DiscordNameTemplate::AlbumArtist => config::DiscordNameTemplate::AlbumArtist,
        DiscordNameTemplate::ArtistTitle => config::DiscordNameTemplate::ArtistTitle,
        DiscordNameTemplate::Unspecified => config::DiscordNameTemplate::default(),
    }
}

pub fn discord_small_badge_to_proto(value: config::DiscordSmallBadge) -> DiscordSmallBadge {
    match value {
        config::DiscordSmallBadge::Off => DiscordSmallBadge::Off,
        config::DiscordSmallBadge::ProviderIcon => DiscordSmallBadge::ProviderIcon,
        config::DiscordSmallBadge::ArtistPhoto => DiscordSmallBadge::ArtistPhoto,
        config::DiscordSmallBadge::KopuzIcon => DiscordSmallBadge::KopuzIcon,
    }
}

pub fn discord_small_badge_from_proto(value: i32) -> config::DiscordSmallBadge {
    match DiscordSmallBadge::try_from(value).unwrap_or(DiscordSmallBadge::Unspecified) {
        DiscordSmallBadge::Off => config::DiscordSmallBadge::Off,
        DiscordSmallBadge::ProviderIcon => config::DiscordSmallBadge::ProviderIcon,
        DiscordSmallBadge::ArtistPhoto => config::DiscordSmallBadge::ArtistPhoto,
        DiscordSmallBadge::KopuzIcon => config::DiscordSmallBadge::KopuzIcon,
        DiscordSmallBadge::Unspecified => config::DiscordSmallBadge::default(),
    }
}

pub fn config_to_proto(value: &config::Settings) -> Config {
    let config::Settings {
        playback,
        ui,
        background,
        lyrics,
        library,
        integrations,
        downloads,
        spotify,
        hub,
        system,
    } = value;
    Config {
        folder_sources: library
            .local_sources
            .iter()
            .map(saved_folder_source_to_proto)
            .collect(),
        theme: ui.theme.clone(),
        live_theme_path: ui.live_theme_path.clone(),
        language: ui.language.clone(),
        reduce_animations: ui.reduce_animations,
        fullscreen_use_player_bar: ui.fullscreen_use_player_bar,
        cover_art_background: background.cover_art_background,
        cover_art_darkening: u32::from(background.cover_art_darkening),
        cover_art_blur: u32::from(background.cover_art_blur),
        custom_background_path: background.custom_background_path.clone(),
        custom_font_path: ui.custom_font_path.clone(),
        tracing_enabled: system.tracing_enabled,
        auto_check_updates: system.auto_check_updates,
        minimize_to_tray: system.minimize_to_tray,
        connectivity_check_urls: Some(StringList {
            values: system.connectivity_check_urls.clone(),
        }),
        listen_address: system.listen_address.clone(),
        log_collection_enabled: system.log_collection_enabled,
        log_collection_url: Some(system.log_collection_url.clone()),
        show_source_toggle: ui.show_source_toggle,
        show_row_images: ui.show_row_images,
        volume_scroll_step: playback.volume_scroll_step,
        crossfade_seconds: u32::from(playback.crossfade_seconds),
        custom_themes: ui
            .custom_themes
            .iter()
            .map(|(k, v)| (k.clone(), custom_theme_to_proto(v)))
            .collect(),
        back_behavior: back_behavior_to_proto(playback.back_behavior) as i32,
        channel_mode: channel_mode_to_proto(playback.channel_mode) as i32,
        equalizer: Some(equalizer_to_proto(&playback.equalizer)),
        replay_gain: Some(replay_gain_to_proto(playback.replay_gain)),
        device_change_behavior: device_change_behavior_to_proto(playback.device_change_behavior)
            as i32,
        sample_rate_mode: sample_rate_mode_to_proto(playback.sample_rate_mode) as i32,
        fixed_sample_rate: Some(playback.fixed_sample_rate),
        audio_buffer_frames: Some(playback.audio_buffer_frames),
        output_device: playback.output_device.clone(),
        exclusive_output: playback.exclusive_output,
        spatialize_stereo: Some(playback.spatialize_stereo),
        titlebar_mode: titlebar_mode_to_proto(ui.titlebar_mode) as i32,
        offline_quality: offline_quality_to_proto(library.offline_quality) as i32,
        stream_quality: stream_quality_to_proto(playback.stream_quality) as i32,
        autoplay_radio: playback.autoplay_radio,
        skip_explicit: playback.skip_explicit,
        block_ai_music: Some(playback.block_ai_music),
        pause_watch_history: playback.pause_watch_history,
        smart_crossfade: Some(playback.smart_crossfade),
        player_bar_position: player_bar_position_to_proto(ui.player_bar_position) as i32,
        ui_style: ui_style_to_proto(ui.ui_style) as i32,
        settings_layout: settings_layout_to_proto(ui.settings_layout) as i32,
        auto_fetch_covers: library.auto_fetch_covers,
        cover_fetch_strategy: fetch_strategy_to_proto(library.cover_fetch_strategy) as i32,
        radio_registries: integrations
            .radio_registries
            .iter()
            .map(registry_entry_to_proto)
            .collect(),
        prefer_local_lyrics: lyrics.prefer_local_lyrics,
        romanize_lyrics: lyrics.romanize_lyrics,
        prefer_word_synced_lyrics: lyrics.prefer_word_synced_lyrics,
        lyrics_offset_ms: lyrics.lyrics_offset_ms,
        lyrics_offset_auto: lyrics.lyrics_offset_auto,
        lyrics_depth_blur: lyrics.lyrics_depth_blur,
        lyrics_depth_blur_strength: u32::from(lyrics.lyrics_depth_blur_strength),
        sync_interval_minutes: Some(library.sync_interval_minutes),
        offline_cache_enabled: Some(library.offline_cache_enabled),
        offline_cache_max_bytes: Some(library.offline_cache_max_bytes),
        discord_presence: integrations.discord_presence,
        discord_presence_source: integrations.discord_presence_source,
        discord_presence_upload_cover: integrations.discord_presence_upload_cover,
        discord_presence_listen_button: integrations.discord_presence_listen_button,
        spotify_browser: spotify.spotify_browser.clone(),
        spotify_prefer_active_device: spotify.spotify_prefer_active_device,
        downloader_output_dir: downloads.downloader_output_dir.clone(),
        downloader_options: Some(downloader_options_to_proto(&downloads.downloader_options)),
        hub_url: Some(hub.hub_url.clone()),
        hub_sync_enabled: Some(hub.hub_sync_enabled),
        hub_remote_control_enabled: Some(hub.hub_remote_control_enabled),
        hub_public_remote_control_enabled: Some(hub.hub_public_remote_control_enabled),
        scrobble_threshold_percent: Some(u32::from(integrations.scrobble_threshold_percent)),
        scrobble_four_minute_rule: Some(integrations.scrobble_four_minute_rule),
        scrobble_skip_providers: Some(StringList {
            values: integrations.scrobble_skip_providers.clone(),
        }),
        lyrics_providers: Some(StringList {
            values: lyrics.lyrics_providers.clone(),
        }),
        romanize_scripts: Some(romanize_scripts_to_proto(lyrics.romanize_scripts)),
        discord_presence_name_template: discord_name_template_to_proto(
            integrations.discord_presence_name_template,
        ) as i32,
        discord_presence_small_badge: discord_small_badge_to_proto(
            integrations.discord_presence_small_badge,
        ) as i32,
        discord_presence_show_album: Some(integrations.discord_presence_show_album),
        discord_presence_hide_details: Some(integrations.discord_presence_hide_details),
        discord_presence_hide_remote: Some(integrations.discord_presence_hide_remote),
        discord_presence_provider_links: Some(integrations.discord_presence_provider_links),
        discord_presence_own_cover_only: Some(integrations.discord_presence_own_cover_only),
        discord_presence_cover_server: Some(integrations.discord_presence_cover_server.clone()),
        stay_awake: system.stay_awake,
        launch_at_login: system.launch_at_login,
    }
}

pub fn config_from_proto(value: &Config) -> config::Settings {
    config::Settings {
        playback: config::Playback {
            volume_scroll_step: value.volume_scroll_step,
            crossfade_seconds: value.crossfade_seconds.min(u32::from(u8::MAX)) as u8,
            back_behavior: back_behavior_from_proto(value.back_behavior),
            channel_mode: channel_mode_from_proto(value.channel_mode),
            equalizer: equalizer_from_proto(value.equalizer.as_ref()),
            replay_gain: replay_gain_from_proto(value.replay_gain.as_ref()),
            device_change_behavior: device_change_behavior_from_proto(value.device_change_behavior),
            sample_rate_mode: sample_rate_mode_from_proto(value.sample_rate_mode),
            fixed_sample_rate: value
                .fixed_sample_rate
                .unwrap_or(config::DEFAULT_FIXED_SAMPLE_RATE),
            audio_buffer_frames: value.audio_buffer_frames.unwrap_or(0),
            output_device: value.output_device.clone(),
            exclusive_output: value.exclusive_output,
            spatialize_stereo: value.spatialize_stereo.unwrap_or(false),
            stream_quality: stream_quality_from_proto(value.stream_quality),
            autoplay_radio: value.autoplay_radio,
            skip_explicit: value.skip_explicit,
            block_ai_music: value.block_ai_music.unwrap_or(false),
            pause_watch_history: value.pause_watch_history,
            smart_crossfade: value.smart_crossfade.unwrap_or(true),
        },
        ui: config::Ui {
            theme: value.theme.clone(),
            live_theme_path: value.live_theme_path.clone(),
            custom_themes: value
                .custom_themes
                .iter()
                .map(|(k, v)| (k.clone(), custom_theme_from_proto(v)))
                .collect(),
            language: value.language.clone(),
            reduce_animations: value.reduce_animations,
            fullscreen_use_player_bar: value.fullscreen_use_player_bar,
            show_source_toggle: value.show_source_toggle,
            show_row_images: value.show_row_images,
            titlebar_mode: titlebar_mode_from_proto(value.titlebar_mode),
            player_bar_position: player_bar_position_from_proto(value.player_bar_position),
            ui_style: ui_style_from_proto(value.ui_style),
            settings_layout: settings_layout_from_proto(value.settings_layout),
            custom_font_path: value.custom_font_path.clone(),
        },
        background: config::Background {
            cover_art_background: value.cover_art_background,
            cover_art_darkening: value.cover_art_darkening.min(u32::from(u8::MAX)) as u8,
            cover_art_blur: value.cover_art_blur.min(u32::from(u8::MAX)) as u8,
            custom_background_path: value.custom_background_path.clone(),
        },
        lyrics: config::Lyrics {
            prefer_local_lyrics: value.prefer_local_lyrics,
            romanize_lyrics: value.romanize_lyrics,
            romanize_scripts: romanize_scripts_from_proto(value.romanize_scripts.as_ref()),
            prefer_word_synced_lyrics: value.prefer_word_synced_lyrics,
            lyrics_providers: match &value.lyrics_providers {
                Some(list) => list.values.clone(),
                None => config::default_lyrics_providers(),
            },
            lyrics_offset_ms: value.lyrics_offset_ms,
            lyrics_offset_auto: value.lyrics_offset_auto,
            lyrics_depth_blur: value.lyrics_depth_blur,
            lyrics_depth_blur_strength: value.lyrics_depth_blur_strength.min(u32::from(u8::MAX))
                as u8,
        },
        library: config::Library {
            local_sources: value
                .folder_sources
                .iter()
                .map(saved_folder_source_from_proto)
                .collect(),
            auto_fetch_covers: value.auto_fetch_covers,
            cover_fetch_strategy: fetch_strategy_from_proto(value.cover_fetch_strategy),
            offline_quality: offline_quality_from_proto(value.offline_quality),
            offline_cache_enabled: value.offline_cache_enabled.unwrap_or(true),
            offline_cache_max_bytes: value
                .offline_cache_max_bytes
                .unwrap_or(config::DEFAULT_OFFLINE_CACHE_MAX_BYTES),
            sync_interval_minutes: value
                .sync_interval_minutes
                .unwrap_or(config::DEFAULT_SYNC_INTERVAL_MINUTES),
        },
        integrations: config::Integrations {
            discord_presence: value.discord_presence,
            discord_presence_source: value.discord_presence_source,
            discord_presence_upload_cover: value.discord_presence_upload_cover,
            discord_presence_listen_button: value.discord_presence_listen_button,
            discord_presence_name_template: discord_name_template_from_proto(
                value.discord_presence_name_template,
            ),
            discord_presence_small_badge: discord_small_badge_from_proto(
                value.discord_presence_small_badge,
            ),
            discord_presence_show_album: value.discord_presence_show_album.unwrap_or(true),
            discord_presence_hide_details: value.discord_presence_hide_details.unwrap_or(false),
            discord_presence_hide_remote: value.discord_presence_hide_remote.unwrap_or(false),
            discord_presence_provider_links: value.discord_presence_provider_links.unwrap_or(true),
            discord_presence_own_cover_only: value.discord_presence_own_cover_only.unwrap_or(false),
            discord_presence_cover_server: value
                .discord_presence_cover_server
                .clone()
                .unwrap_or_default(),
            radio_registries: value
                .radio_registries
                .iter()
                .map(registry_entry_from_proto)
                .collect(),
            scrobble_threshold_percent: value
                .scrobble_threshold_percent
                .map(|v| v.min(u32::from(u8::MAX)) as u8)
                .unwrap_or(config::DEFAULT_SCROBBLE_THRESHOLD_PERCENT),
            scrobble_four_minute_rule: value.scrobble_four_minute_rule.unwrap_or(true),
            scrobble_skip_providers: value
                .scrobble_skip_providers
                .as_ref()
                .map(|list| list.values.clone())
                .unwrap_or_default(),
        },
        downloads: config::Downloads {
            downloader_output_dir: value.downloader_output_dir.clone(),
            downloader_options: downloader_options_from_proto(value.downloader_options.as_ref()),
        },
        spotify: config::Spotify {
            spotify_browser: value.spotify_browser.clone(),
            spotify_prefer_active_device: value.spotify_prefer_active_device,
        },
        hub: config::Hub {
            hub_url: value
                .hub_url
                .clone()
                .unwrap_or_else(|| config::DEFAULT_HUB_URL.to_string()),
            hub_sync_enabled: value.hub_sync_enabled.unwrap_or(true),
            hub_remote_control_enabled: value.hub_remote_control_enabled.unwrap_or(true),
            hub_public_remote_control_enabled: value
                .hub_public_remote_control_enabled
                .unwrap_or(false),
        },
        system: config::System {
            tracing_enabled: value.tracing_enabled,
            auto_check_updates: value.auto_check_updates,
            minimize_to_tray: value.minimize_to_tray,
            connectivity_check_urls: match &value.connectivity_check_urls {
                Some(list) => list.values.clone(),
                None => config::System::default().connectivity_check_urls,
            },
            listen_address: value.listen_address.clone(),
            log_collection_enabled: value.log_collection_enabled,
            log_collection_url: value
                .log_collection_url
                .clone()
                .unwrap_or_else(|| config::DEFAULT_LOG_COLLECTION_URL.to_string()),
            stay_awake: value.stay_awake,
            launch_at_login: value.launch_at_login,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;

    #[test]
    fn retired_cover_strategy_numbers_fall_back_to_musicbrainz() {
        for value in [0, 1, 2, 3, 4, 999] {
            assert_eq!(
                fetch_strategy_from_proto(value),
                config::FetchStrategy::MusicBrainzOnly
            );
        }
        assert_eq!(
            fetch_strategy_to_proto(config::FetchStrategy::MusicBrainzOnly) as i32,
            3
        );
    }

    #[test]
    fn appearance_survives_the_wire_round_trip() {
        for ui_style in [
            config::UiStyle::Normal,
            config::UiStyle::Vaxry,
            config::UiStyle::Material3,
        ] {
            let mut original = config::Settings::default();
            original.ui.ui_style = ui_style;
            original.ui.theme = "system".into();
            let bytes = config_to_proto(&original).encode_to_vec();
            let restored = config_from_proto(&Config::decode(bytes.as_slice()).unwrap());
            assert_eq!(restored.ui.ui_style, ui_style);
            assert_eq!(restored.ui.theme, original.ui.theme);
        }
        assert_eq!(ui_style_from_proto(1), config::UiStyle::Normal);
        assert_eq!(ui_style_from_proto(2), config::UiStyle::Vaxry);
    }

    #[test]
    fn hosted_remote_control_is_opt_in_even_with_an_older_peer() {
        let mut settings = config_from_proto(&Config::default());
        assert!(!settings.hub.remote_control_enabled());
        settings.hub.hub_public_remote_control_enabled = true;
        settings.hub.hub_remote_control_enabled = false;
        let bytes = config_to_proto(&settings).encode_to_vec();
        let restored = config_from_proto(&Config::decode(bytes.as_slice()).unwrap());
        assert!(restored.hub.remote_control_enabled());
        assert!(!restored.hub.hub_remote_control_enabled);
    }

    #[test]
    fn playback_settings_survive_the_wire_round_trip() {
        for stream_quality in config::StreamQuality::ALL.iter().copied() {
            let mut original = config::Settings::default();
            original.playback.stream_quality = stream_quality;
            original.playback.autoplay_radio = true;
            original.playback.skip_explicit = true;
            original.playback.pause_watch_history = true;
            let bytes = config_to_proto(&original).encode_to_vec();
            let restored = config_from_proto(&Config::decode(bytes.as_slice()).unwrap()).playback;
            assert_eq!(restored.stream_quality, stream_quality);
            assert!(restored.autoplay_radio && restored.skip_explicit);
            assert!(restored.pause_watch_history);
        }
        // A peer that predates the field sends nothing, which reads as today's behaviour.
        let restored = config_from_proto(&Config::default()).playback;
        assert_eq!(restored.stream_quality, config::StreamQuality::High);
        assert!(!restored.autoplay_radio && !restored.skip_explicit);
    }

    #[test]
    fn connectivity_checks_survive_the_wire_and_an_older_peer_keeps_the_defaults() {
        for urls in [Vec::new(), vec!["https://check.example/up".to_string()]] {
            let mut original = config::Settings::default();
            original.system.connectivity_check_urls = urls.clone();
            let bytes = config_to_proto(&original).encode_to_vec();
            let restored = config_from_proto(&Config::decode(bytes.as_slice()).unwrap());
            assert_eq!(restored.system.connectivity_check_urls, urls);
        }
        let older = config_from_proto(&Config::default());
        assert_eq!(
            older.system.connectivity_check_urls,
            config::DEFAULT_CONNECTIVITY_CHECK_URLS
        );
    }

    #[test]
    fn the_offline_cache_settings_survive_the_wire_and_an_older_peer_keeps_the_defaults() {
        let mut original = config::Settings::default();
        original.library.offline_cache_enabled = false;
        original.library.offline_cache_max_bytes = 2_000_000_000;
        let bytes = config_to_proto(&original).encode_to_vec();
        let restored = config_from_proto(&Config::decode(bytes.as_slice()).unwrap());
        assert!(!restored.library.offline_cache_enabled);
        assert_eq!(restored.library.offline_cache_max_bytes, 2_000_000_000);

        let older = config_from_proto(&Config::default());
        assert!(older.library.offline_cache_enabled, "on unless turned off");
        assert_eq!(
            older.library.offline_cache_max_bytes,
            config::DEFAULT_OFFLINE_CACHE_MAX_BYTES
        );
    }

    /// Every setting is on the wire now, the daemon-owned ones included, so every sample edit survives the round trip.
    #[test]
    fn every_wire_setting_survives_the_round_trip() {
        let mut original = config::Settings::default();
        original.integrations.radio_registries.clear();
        for edit in config::edit_samples() {
            original.apply(edit);
        }
        let restored = config_from_proto(&config_to_proto(&original));
        assert_eq!(restored, original);
    }
}
