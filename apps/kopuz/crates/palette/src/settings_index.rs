//! Every setting the palette can name, and the Settings category it sits in.

use config::{SampleRateMode, Settings, UiStyle};
use gpui_kit::Decorations;
use store::Layout;
use store::api::SourceCapabilities;
use store::layout::{Accent, NavPosition, draws_titlebar};

/// One reachable setting: the i18n key it is titled with, and the category slug that opens it.
pub struct Entry {
    pub key: &'static str,
    pub slug: &'static str,
}

const fn entry(key: &'static str, slug: &'static str) -> Entry {
    Entry { key, slug }
}

/// The category panels, so one is reachable even when it holds no named row.
pub static CATEGORIES: &[Entry] = &[
    entry("settings_general", "general"),
    entry("settings_customization", "appearance"),
    entry("settings_interface", "interface"),
    entry("settings_library", "library"),
    entry("settings_connectivity", "connectivity"),
    entry("plugins", "plugins"),
    entry("settings_offline", "offline"),
    entry("settings_metadata", "metadata"),
    entry("settings_player", "player"),
    entry("settings_tools", "tools"),
];

/// Every row the settings crates draw, in the order their panels draw them.
pub static ROWS: &[Entry] = &[
    entry("auto_check_updates", "general"),
    entry("minimize_to_tray", "general"),
    entry("stay_awake", "general"),
    entry("launch_at_login", "general"),
    entry("back_behavior", "general"),
    entry("language", "appearance"),
    entry("appearance", "appearance"),
    entry("live_theme_file", "appearance"),
    entry("cover_art_background", "appearance"),
    entry("custom_background", "appearance"),
    entry("custom_font", "appearance"),
    entry("cover_art_darkening", "appearance"),
    entry("cover_art_blur", "appearance"),
    entry("lyrics_depth_blur", "appearance"),
    entry("lyrics_depth_blur_strength", "appearance"),
    entry("reduce_animations", "appearance"),
    entry("fullscreen_use_player_bar", "appearance"),
    entry("show_source_toggle", "appearance"),
    entry("show_row_images", "appearance"),
    entry("titlebar_mode", "appearance"),
    entry("player_bar_position", "appearance"),
    entry("settings_layout", "appearance"),
    entry("ui_style", "appearance"),
    entry("interface_motion", "interface"),
    entry("interface_accent", "interface"),
    entry("interface_ambient", "interface"),
    entry("interface_scale", "interface"),
    entry("interface_page_width", "interface"),
    entry("interface_similar_artists", "interface"),
    entry("interface_window_backdrop", "interface"),
    entry("interface_window_corners", "interface"),
    entry("interface_traffic_lights", "interface"),
    entry("interface_frame_cap", "interface"),
    entry("interface_battery_saver", "interface"),
    entry("interface_compact_folding", "interface"),
    entry("customize_panels", "interface"),
    entry("interface_font", "interface"),
    entry("palette_history", "interface"),
    entry("palette_recents", "interface"),
    entry("palette_current_track_first", "interface"),
    entry("discord_presence", "connectivity"),
    entry("discord_presence_paused", "connectivity"),
    entry("discord_presence_name_template", "connectivity"),
    entry("discord_presence_small_badge", "connectivity"),
    entry("discord_presence_source", "connectivity"),
    entry("discord_presence_show_album", "connectivity"),
    entry("discord_presence_hide_details", "connectivity"),
    entry("discord_presence_hide_remote", "connectivity"),
    entry("discord_presence_listen_button", "connectivity"),
    entry("discord_presence_provider_links", "connectivity"),
    entry("discord_presence_upload_cover", "connectivity"),
    entry("discord_presence_own_cover_only", "connectivity"),
    entry("discord_presence_cover_server", "connectivity"),
    entry("scrobble_threshold", "connectivity"),
    entry("scrobble_four_minute_rule", "connectivity"),
    entry("download_quality", "offline"),
    entry("prefer_local_lyrics", "metadata"),
    entry("romanize_lyrics", "metadata"),
    entry("prefer_word_synced_lyrics", "metadata"),
    entry("lyrics_provider_paxsenix", "metadata"),
    entry("lyrics_provider_unison", "metadata"),
    entry("lyrics_provider_netease", "metadata"),
    entry("lyrics_provider_kugou", "metadata"),
    entry("lyrics_provider_lrclib", "metadata"),
    entry("lyrics_provider_genius", "metadata"),
    entry("lyrics_offset_auto", "metadata"),
    entry("lyrics_offset", "metadata"),
    entry("crossfade", "player"),
    entry("smart_crossfade", "player"),
    entry("volume_scroll_step", "player"),
    entry("autoplay_radio", "player"),
    entry("skip_explicit", "player"),
    entry("block_ai_music", "player"),
    entry("stream_quality", "player"),
    entry("pause_watch_history", "player"),
    entry("channel_mode", "player"),
    entry("device_change_behavior", "player"),
    entry("output_device", "player"),
    entry("exclusive_output", "player"),
    entry("spatialize_stereo", "player"),
    entry("sample_rate_mode", "player"),
    entry("fixed_sample_rate", "player"),
    entry("audio_buffer_frames", "player"),
    entry("replay_gain", "player"),
    entry("replay_gain_youtube_loudness", "player"),
    entry("replay_gain_prevent_clipping", "player"),
    entry("replay_gain_preamp", "player"),
    entry("replay_gain_fallback", "player"),
    entry("equalizer", "player"),
    entry("log_collection", "tools"),
    entry("log_collection_url", "tools"),
    entry("enable_tracing", "tools"),
];

/// Whether its panel draws the row now; one that depends on another setting is left out until it has a use.
pub fn is_drawn(
    key: &str,
    settings: &Settings,
    layout: &Layout,
    capabilities: &SourceCapabilities,
    decorations: Decorations,
) -> bool {
    let (ui, background) = (&settings.ui, &settings.background);
    let playback = &settings.playback;
    match key {
        "live_theme_file" => ui.theme == theme::LIVE,
        "cover_art_darkening" | "cover_art_blur" => {
            background.cover_art_background || !background.custom_background_path.is_empty()
        }
        "lyrics_depth_blur_strength" => settings.lyrics.lyrics_depth_blur,
        "titlebar_mode" => cfg!(any(target_os = "linux", target_os = "windows")),
        "settings_layout" => ui.ui_style != UiStyle::Material3,
        "interface_ambient" => layout.accent == Accent::On,
        "interface_traffic_lights" => draws_titlebar(ui.titlebar_mode, decorations),
        "customize_panels" => layout.nav.position == NavPosition::Top,
        "discord_presence_own_cover_only" | "discord_presence_cover_server" => settings
            .integrations
            .discord_presence_upload_cover
            .unwrap_or(false),
        "smart_crossfade" => playback.crossfade_seconds > 0,
        "skip_explicit" => capabilities.explicit_flags,
        "stream_quality" => capabilities.stream_quality,
        "pause_watch_history" => capabilities.watch_history,
        "spatialize_stereo" => cfg!(target_os = "macos"),
        "fixed_sample_rate" => playback.sample_rate_mode == SampleRateMode::Fixed,
        "replay_gain_prevent_clipping" | "replay_gain_preamp" | "replay_gain_fallback" => {
            playback.replay_gain.mode != config::ReplayGainMode::Off
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use config::{Settings, TitlebarMode};
    use gpui_kit::Decorations;
    use store::Layout;

    use super::{Accent, CATEGORIES, ROWS, SampleRateMode, is_drawn};

    /// Where a settings row can be built, so a new one cannot quietly go unreachable.
    const SOURCES: &[&str] = &[
        include_str!("../../settings_appearance/src/lib.rs"),
        include_str!("../../settings_interface/src/general.rs"),
        include_str!("../../settings_playback/src/lib.rs"),
        include_str!("../../settings_sources/src/scrobbling.rs"),
        include_str!("prefs.rs"),
    ];

    /// How far past a row call the label is looked for; further than that is the next call.
    const REACH: usize = 240;

    /// The i18n key each settings row is titled with, as its source spells it.
    fn titles(source: &str) -> Vec<&str> {
        let mut found = Vec::new();
        for marker in ["row(", "toggle_row(", "SettingRow::new("] {
            for (at, _) in source.match_indices(marker) {
                let before = &source[..at];
                // `path_row(` and friends only end in the marker; they build no row of their own.
                let joined = before
                    .chars()
                    .next_back()
                    .is_some_and(|held| held.is_alphanumeric() || held == '_');
                if joined || before.trim_end().ends_with("fn") {
                    continue;
                }
                let window = &source[at..source.len().min(at + REACH)];
                let Some(open) = window.find("t(\"") else {
                    continue;
                };
                let rest = &window[open + 3..];
                let Some(close) = rest.find('"') else {
                    continue;
                };
                found.push(&rest[..close]);
            }
        }
        found
    }

    #[test]
    fn every_settings_row_is_reachable_by_name() {
        for source in SOURCES {
            for key in titles(source) {
                assert!(
                    ROWS.iter().any(|entry| entry.key == key),
                    "{key} is a settings row the palette cannot reach"
                );
            }
        }
    }

    #[test]
    fn a_row_its_panel_leaves_out_is_not_offered() {
        let mut settings = Settings::default();
        settings.ui.titlebar_mode = TitlebarMode::System;
        settings.playback.sample_rate_mode = SampleRateMode::System;
        let mut layout = Layout::default();
        let offered = |key, settings: &Settings, layout: &Layout| {
            is_drawn(
                key,
                settings,
                layout,
                &Default::default(),
                Decorations::Server,
            )
        };
        assert!(offered("crossfade", &settings, &layout));
        assert!(!offered("fixed_sample_rate", &settings, &layout));
        assert!(!offered("interface_traffic_lights", &settings, &layout));

        settings.playback.sample_rate_mode = SampleRateMode::Fixed;
        assert!(offered("fixed_sample_rate", &settings, &layout));

        layout.accent = Accent::On;
        assert!(offered("interface_ambient", &settings, &layout));
        layout.accent = Accent::SheetOnly;
        assert!(!offered("interface_ambient", &settings, &layout));
    }

    /// Keys reported upstream but not landed yet; every one must still be absent from `en.ftl`.
    const PENDING: &[&str] = &[];

    #[test]
    fn every_named_setting_is_translated() {
        for entry in ROWS.iter().chain(CATEGORIES) {
            if PENDING.contains(&entry.key) {
                continue;
            }
            assert_ne!(
                i18n::t(entry.key),
                entry.key,
                "{} names a key en.ftl does not have",
                entry.key
            );
        }
    }

    #[test]
    fn every_pending_key_is_still_missing() {
        for key in PENDING {
            assert_eq!(
                i18n::t(key),
                *key,
                "{key} landed in en.ftl; drop it from PENDING"
            );
        }
    }

    #[test]
    fn every_setting_lands_in_a_category_that_exists() {
        for entry in ROWS {
            assert!(
                CATEGORIES.iter().any(|held| held.slug == entry.slug),
                "{} points at the category {}, which is not one",
                entry.key,
                entry.slug
            );
        }
    }
}
