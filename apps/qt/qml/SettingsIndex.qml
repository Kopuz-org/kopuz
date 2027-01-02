pragma Singleton
import QtQuick
import Kopuz

QtObject {
    id: index
    property var target: null
    property bool themes: false
    readonly property bool gainEnabled: !!Store.config.replayGain?.mode && Store.config.replayGain.mode !== "REPLAY_GAIN_MODE_OFF"

    function categoryFor(slug) {
        const name = ({ appearance: "general", audio: "sound", library: "interface", marketplace: "plugins",
            connectivity: "integrations", offline: "general", metadata: "playback", player: "playback", tools: "advanced" })[slug] || slug
        return categories.some(category => category.id === name) ? name : "general"
    }

    function open(category, title) {
        target = title ? { category, title } : null
        Nav.settings = category
        Nav.go("settings")
    }

    readonly property var categories: [
        { id: "general", icon: "settings", label: Api.t("settings_general"), page: "SettingsGeneral.qml" },
        { id: "interface", icon: "tune", label: Api.t("settings_interface"), page: "SettingsInterface.qml" },
        { id: "playback", icon: "play", label: Api.t("settings_group_playback"), page: "SettingsPlayback.qml" },
        { id: "sound", icon: "tune", label: Api.t("mac_sound"), page: "SettingsSound.qml" },
        { id: "lyrics", icon: "lyrics", label: Api.t("lyrics"), page: "SettingsLyrics.qml" },
        { id: "sources", first: true, icon: "library", label: Api.t("sources"), page: "SettingsSources.qml" },
        { id: "account", icon: "person", label: Api.t("source_account"), page: "SettingsAccount.qml" },
        { id: "integrations", icon: "link", label: Api.t("mac_integrations"), page: "SettingsIntegrations.qml" },
        { id: "plugins", first: true, icon: "extension", label: Api.t("marketplace"), page: "SettingsPlugins.qml" },
        { id: "advanced", icon: "build", label: Api.t("mac_advanced"), page: "SettingsAdvanced.qml" }
    ].concat(Hyprland.available ? [{ id: "hyprland", first: true, icon: "graphic_eq", label: Api.t("qt_hyprland"), page: "SettingsHyprland.qml" }] : [])

    // The palette can search settings without constructing every page or starting its reads.
    readonly property var labels: ({
        general: [
            Api.t("theme_editor"), Api.t("appearance"), Api.t("language"), Api.t("ui_style"), Api.t("qt_theme_source"),
            (Theme.source === "palette") && Api.t("settings_group_theme"),
            (Theme.source === "live") && Api.t("live_theme_file"), Api.t("custom_font"),
            (Theme.supportsBackdrop) && Api.t("cover_art_background"),
            (Theme.supportsBackdrop) && Api.t("custom_background"),
            (Theme.backdrop) && Api.t("cover_art_darkening"), (Theme.backdrop) && Api.t("cover_art_blur"),
            Api.t("mac_setup"), Api.t("mac_updates"), Api.t("mac_check_for_updates_automatically"), Api.t("library"),
            Api.t("mac_fetch_missing_artwork_automatically"),
            (Store.capabilities.sync || Store.capabilities.scanFolders) && Api.t("sync_interval"),
            (Store.capabilities.sync || Store.capabilities.scanFolders) && Api.t("refresh_music_library"),
            Api.t("mac_network"), Api.t("mac_work_offline"), Api.t("offline_cache"), Api.t("offline_cache_enabled"),
            Api.t("offline_cache_max_size"), Api.t("library_column_quality"), Api.t("menu_window"),
            Api.t("minimize_to_tray"), Api.t("qt_player_size"), Api.t("interface_motion"),
            Api.t("reduce_animations")
        ],
        interface: [
            Api.t("qt_corner_radius"), Api.t("qt_spacing"), Api.t("qt_scroll_sensitivity"), Api.t("qt_hero_image"),
            Api.t("qt_hero_height"), Api.t("qt_dial_rows"),
            (!UiPrefs.catalog && ("quickDialRandom" in UiPrefs.defaults)) && (Api.t("qt_dial") + " · " + Api.t("shuffle")),
            Api.t("interface_general"), Api.t("qt_interface_file"), Api.t("interface_motion"), Api.t("interface_accent"),
            Api.t("accent"),
            (Theme.accentMode === "on") && Api.t("interface_ambient"), Api.t("interface_scale"), Api.t("interface_snow"),
            Api.t("interface_page_width"), Api.t("interface_font"), Api.t("interface_similar_artists"),
            Api.t("show_source_toggle"), Api.t("show_row_images"), Api.t("settings_layout"),
            !Desktop.mac && Api.t("titlebar_mode"), !Desktop.touchNavigation && Api.t("keyboard_shortcuts"),
            !Desktop.touchNavigation && Api.t("shortcuts_editor_hint"),
            Api.t("interface_nav"), !Theme.sectioned && Api.t("interface_nav_position"),
            (Nav.effectivePosition === "left") && Api.t("interface_nav_controls_up_top"), Api.t("interface_nav_start"),
            Api.t("interface_sidebar"), Api.t("interface_panel"),
            !UiPrefs.values.panelAlwaysVisible && Api.t("interface_panel_shown"), Api.t("interface_panel_side"),
            Api.t("interface_panel_width"), (!Store.visiblePins.length) && Api.t("interface_panel_no_pins"),
            Api.t("interface_panel_show_pins"), Api.t("interface_panel_show_playlists"),
            Api.t("interface_panel_playlist_covers"), Api.t("interface_player"), Api.t("player_bar_position"),
            Api.t("interface_player_size"), Api.t("interface_player_cover"), Api.t("interface_player_shuffle"),
            Api.t("interface_player_repeat"), Api.t("interface_player_volume"), Api.t("interface_player_queue"),
            Api.t("interface_player_lyrics"), Api.t("interface_player_favorite"),
            Api.t("interface_player_quality"), Api.t("interface_player_mini_frameless"),
            Api.t("interface_player_mini_hides_main"), Api.t("interface_player_tray_lyrics"),
            Api.t("interface_sheet"), Api.t("fullscreen_use_player_bar"), Api.t("interface_sheet_tab"),
            Api.t("interface_sheet_side"), Api.t("interface_queue_side"), Api.t("qt_queue_width"),
            Api.t("qt_lyrics_width"), Api.t("interface_queue_style"), Api.t("interface_lyrics_size"),
            Api.t("interface_sheet_backdrop"), Api.t("visualizer"),
            (UiPrefs.values.visualizer !== "off") && Api.t("visualizer_place"),
            (UiPrefs.values.visualizer !== "off") && Api.t("visualizer_intensity"),
            Api.t("interface_library"),
            Api.t("library_density"), Api.t("library_default_view"), Api.t("library_tile_size"), Api.t("home"),
            Api.t("interface_palette"), Api.t("palette_history"), Api.t("palette_recents"),
            Api.t("palette_current_track_first"), Api.t("interface_notifications"),
            Api.t("interface_notifications_errors"), Api.t("interface_notifications_track"),
            Api.t("notifications")
        ].concat(Theme.sectioned ? [] : Nav.destinations.map(item => item.label), UiPrefs.home.map(item => item.label),
            UiPrefs.jobKinds.map(item => item.label), Store.visiblePins.map(item => item.title)),
        playback: [
            Api.t("settings_group_output"), Api.t("output_device"),
            (Store.config.outputDevice || Store.config.exclusiveOutput) && Api.t("mac_exclusive_access"),
            Api.t("sample_rate"), Api.t("mac_when_the_output_device_changes"), Api.t("mac_channels"), Api.t("mac_transitions"),
            Api.t("crossfade"), Store.config.crossfadeSeconds > 0 && Api.t("smart_crossfade"), Api.t("soft_switch"), Api.t("mac_previous_button"),
            !Desktop.touchNavigation && Api.t("volume_scroll_step"),
            Api.t("settings_group_streaming"),
            (Store.capabilities.streamQuality) && Api.t("library_column_quality"), Api.t("mac_autoplay"),
            Api.t("skip_sponsors"), (Store.capabilities.explicitFlags) && Api.t("mac_skip_explicit_songs"),
            (Store.capabilities.watchHistory) && Api.t("mac_pause_listening_history")
        ],
        sound: [
            Api.t("replay_gain"), Api.t("qt_mode"), gainEnabled && Api.t("replay_gain_prevent_clipping"),
            Api.t("mac_normalize_streamed_music"), gainEnabled && Api.t("replay_gain_preamp"),
            gainEnabled && Api.t("mac_gain_for_untagged_songs"),
            Api.t("equalizer"), Api.t("eq_preset"), Api.t("eq_preamp")
        ],
        lyrics: [
            Api.t("lyrics"), Api.t("prefer_word_synced_lyrics"), Api.t("prefer_local_lyrics"),
            Api.t("romanize_lyrics"), Api.t("mac_timing"), Api.t("lyrics_offset_auto"), Api.t("lyrics_offset"),
            Api.t("appearance"), Api.t("lyrics_depth_blur"), !!Store.config.lyricsDepthBlur && Api.t("lyrics_depth_blur_strength")
        ],
        advanced: [
            Api.t("mac_remote_access"), Api.t("mac_address"), Api.t("logs"),
            Api.t("enable_tracing"), Api.t("open_logs_folder"), Api.t("export_logs"), Api.t("log_collection"),
            Api.t("log_collection_url"), Api.t("track_version"),
            Api.t("daemon_version"), Api.t("daemon_uptime")
        ],
        hyprland: [
            Api.t("qt_hypr"), Api.t("qt_rounding"),
            Api.t("qt_accent"), Api.t("qt_lyrics"),
            Api.t("qt_synced"), Api.t("mac_position"), Api.t("qt_shortcuts"),
            Api.t("qt_enable"), (UiPrefs.values.hyprShortcuts) && Api.t("search_filter_all"),
            Api.t("qt_colors"), Api.t("qt_share"),
            (UiPrefs.values.hyprExport) && Api.t("qt_hyprland"), (UiPrefs.values.hyprExport) && Api.t("qt_hyprlock"),
            (UiPrefs.values.hyprExport) && Api.t("qt_waybar")
        ],
        sources: Store.activeSource ? [Api.t("mac_service"), Api.t("mac_status"),
            Store.activeSource.capabilities?.uploads && Api.t("upload_music"),
            !Store.activeSource.permanent && Api.t("mac_remove_the_selected_source")] : [],
        account: [Api.t("hub_account"), Api.t("hub_server_url"), Api.t("hub_sync_enabled"),
            Api.t("hub_remote_control_enabled"), Hub.signedIn && !Hub.isPublic && Api.t("hub_passkeys"),
            Hub.signedIn && Api.t("hub_key_title"), Hub.signedIn && Api.t("hub_devices")],
        integrations: [Api.t("mac_integrations"), Api.t("radio_registries")]
    })

    readonly property var entries: {
        const list = [
            {label:Api.t("marketplace_themes"),detail:Api.t("marketplace"),icon:"edit",
             run:() => { index.themes = true; index.open("plugins","") }, key:"s:marketplace:themes"},
            {label:Api.t("plugins"),detail:Api.t("marketplace"),icon:"extension",
             run:() => { index.themes = false; index.open("plugins","") }, key:"s:marketplace:plugins"}
        ]
        for (const section of categories) {
            const id = section.id
            list.push({ label:section.label, detail:Api.t("settings"), icon:section.icon,
                run:() => index.open(id, ""), key:"s:" + id })
            for (const label of new Set(labels[id] || [])) {
                if (label && label !== section.label)
                    list.push({ label, detail:section.label, icon:section.icon,
                        run:() => index.open(id, label), key:"s:" + id + ":" + label })
            }
        }
        return list
    }
}
