import KopuzProto
import SwiftUI
import Synchronization

struct SettingEntry: Identifiable, Sendable {
    let tab: String
    let id: String
    let title: String
    let detail: String

    init(_ tab: String, _ id: String, _ title: String, _ detail: String) {
        self.tab = tab
        self.id = id
        self.title = title
        self.detail = detail
    }

    init(_ command: Command) {
        tab = "shortcuts"
        id = "shortcut.\(command.rawValue)"
        title = command.title
        detail = fluent("mac_keyboard_shortcut")
    }

    var tabTitle: String {
        switch tab {
        case "general": fluent("general")
        case "appearance": fluent("appearance")
        case "playback": fluent("settings_group_playback")
        case "sound": fluent("mac_sound")
        case "lyrics": fluent("lyrics")
        case "sources": fluent("sources")
        case "account": fluent("source_account")
        case "integrations": fluent("mac_integrations")
        case "plugins": fluent("plugins")
        case "shortcuts": fluent("mac_shortcuts")
        case "advanced": fluent("mac_advanced")
        default: tab
        }
    }

    func matches(_ text: String) -> Bool {
        let terms = text.split(whereSeparator: \.isWhitespace)
        let words = "\(tabTitle) \(title) \(detail)"
        return terms.allSatisfy { words.localizedStandardContains(String($0)) }
    }

    @MainActor func open(_ action: OpenSettingsAction? = nil) {
        UserDefaults.standard.set(tab, forKey: "settings.tab")
        SettingsSelection.shared.query = ""
        SettingsSelection.shared.target = id
        if let action { action() }
    }

    @MainActor static var available: [Self] {
        let capabilities = Daemon.shared.capabilities
        return entries.filter { row in
            switch row.id {
            case "streamQuality": capabilities.streamQuality
            case "skipExplicit": capabilities.explicitFlags
            case "pauseWatchHistory": capabilities.watchHistory
            case "syncIntervalMinutes": capabilities.sync || capabilities.scanFolders
            default: true
            }
        }
    }

    private static let index = Mutex((language: "", rows: [SettingEntry]()))

    static var entries: [SettingEntry] {
        let language = Strings.selected
        return index.withLock { cached in
            if cached.language != language {
                cached = (language, makeEntries())
            }
            return cached.rows
        }
    }

    private static func makeEntries() -> [SettingEntry] {
        [
            .init("general", "font", fluent("interface_font"), fluent("mac_choose_an_installed_family_by_name")),
            .init("appearance", "customFontPath", Strings.label("mac_font_file", "Font file"), fluent("mac_choose_or_remove_a_font_file")),
            .init("general", "scale", fluent("interface_scale"), fluent("mac_adjust_text_controls_and_list_row_height")),
            .init("general", "similar", fluent("mac_show_similar_artists"), fluent("mac_suggest_related_artists_on_artist_pages")),
            .init("general", "setup", Strings.label("onboarding_run_again", "Run Setup Again"), fluent("mac_choose_a_language_add_music_and")),
            .init("general", "start", fluent("mac_start_page"), fluent("mac_open_a_specific_library_page_when")),
            .init("general", "width", fluent("interface_page_width"), fluent("mac_standard_wide_or_full_width")),
            .init("general", "showSourceToggle", fluent("mac_show_source_switcher"), fluent("mac_choose_a_music_source_from_the_sidebar")),
            .init("general", "sidebar", fluent("interface_sidebar"), fluent("mac_reorder_destinations_and_show_or_hide")),
            .init("general", "playlists", Strings.label("interface_panel", "Playlists Panel"), fluent("mac_pinned_items_playlist_covers_side_and_width")),
            .init("general", "home", fluent("customize_home"), fluent("mac_move_or_hide_shelves_resize_the")),
            .init("general", "mini", Strings.label("mini_player", "Mini Player"), fluent("mac_hide_the_title_bar_or_minimize")),
            .init("general", "menu", fluent("mac_menu_bar"), fluent("mac_show_playback_controls_and_lyrics_in")),
            .init("general", "playerBarPosition", fluent("mac_player_position"), fluent("mac_show_playback_controls_at_the_top_or_bottom")),
            .init("general", "fullscreenUsePlayerBar", fluent("mac_use_player_bar_in_full_screen"), fluent("mac_keep_playback_controls_visible_in_now_playing")),
            .init("general", "bar", fluent("interface_player"), fluent("mac_size_cover_shuffle_repeat_lyrics_favorite")),
            .init("general", "sheet", Strings.label("interface_notifications_track", "Now Playing"), fluent("mac_opening_tab_panel_side_queue_style")),
            .init("general", "paletteHistory", fluent("mac_remember_history"), fluent("mac_keep_recent_commands_and_searches_in")),
            .init("general", "paletteLimit", fluent("mac_recent_items_kept"), fluent("mac_set_the_command_palette_history_length")),
            .init("general", "paletteCurrent", fluent("mac_current_track_first"), fluent("mac_show_the_playing_song_s_commands")),
            .init("general", "notifications", fluent("notifications"), fluent("mac_show_messages_in_kopuz_or_as")),
            .init("general", "version", fluent("mac_kopuz_version"), fluent("mac_copy_build_information_and_check_for_updates")),
            .init("general", "autoCheckUpdates", fluent("mac_check_for_updates_automatically"), fluent("mac_check_for_a_newer_release")),
            .init("general", "grid", fluent("mac_library_view"), fluent("mac_grid_list_or_tile_size_for")),
            .init("general", "density", Strings.label("mac_song_density", "Song density"), fluent("mac_comfortable_or_compact_rows")),
            .init("general", "showRowImages", fluent("mac_show_artwork_in_lists"), fluent("mac_album_covers_in_song_and_queue_rows")),
            .init("general", "autoFetchCovers", fluent("mac_fetch_missing_artwork_automatically"), fluent("mac_download_album_covers")),
            .init("general", "syncIntervalMinutes", fluent("mac_library_sync_interval"), fluent("mac_rescan_folders_or_sync_with_the")),
            .init("general", "offline", Strings.label("mac_work_offline", "Work offline"), fluent("mac_only_play_local_music_or_songs")),
            .init("general", "offlineCacheEnabled", fluent("mac_keep_recently_played_songs_offline"), fluent("mac_cache_streamed_songs_on_this_mac")),
            .init("general", "offlineCacheMaxBytes", fluent("mac_offline_cache_size"), fluent("mac_set_a_storage_limit_or_clear_the_cache")),
            .init("general", "offlineQuality", fluent("mac_offline_quality"), fluent("mac_bitrate_for_downloads")),
            .init("general", "motion", fluent("interface_motion"), fluent("mac_full_reduced_or_off")),
            .init("general", "artworkAccent", fluent("interface_accent"), fluent("mac_use_the_playing_cover_in_now")),
            .init("general", "reduceAnimations", Strings.label("reduce_animations", "Reduce animations"), fluent("mac_reduce_motion_throughout_the_app")),
            .init("appearance", "language", fluent("language"), fluent("mac_choose_a_display_language")),
            .init("appearance", "theme", fluent("settings_group_theme"), fluent("mac_appearance_colors_light_dark_and_album_artwork")),
            .init("appearance", "liveThemePath", Strings.label("mac_live_theme", "Live theme"), fluent("mac_reload_a_theme_file_when_it_changes")),
            .init("appearance", "customThemes", fluent("mac_custom_themes"), fluent("mac_install_and_manage_themes")),
            .init("appearance", "coverArtBackground", Strings.label("mac_window_background", "Window background"), fluent("mac_use_the_playing_cover_darken_it_or_blur_it")),
            .init("appearance", "customBackgroundPath", Strings.label("mac_custom_image", "Custom image"), fluent("mac_choose_or_remove_a_background_picture")),
            .init("playback", "volumeScrollStep", fluent("mac_volume_step"), fluent("mac_how_far_the_volume_moves_with_the_scroll_wheel")),
            .init("playback", "outputDevice", fluent("output_device"), fluent("mac_speakers_headphones_or_system_default")),
            .init("playback", "exclusiveOutput", fluent("mac_exclusive_access"), fluent("mac_take_the_device_for_kopuz_alone")),
            .init("playback", "sampleRateMode", fluent("sample_rate"), fluent("mac_follow_the_system_or_match_each_track")),
            .init("playback", "deviceChangeBehavior", fluent("mac_when_the_output_device_changes"), fluent("mac_keep_playing_or_pause")),
            .init("playback", "channelMode", fluent("mac_channels"), fluent("mac_stereo_mono_swap_left_or_right")),
            .init("playback", "crossfadeSeconds", fluent("crossfade"), fluent("mac_overlap_the_end_of_one_song")),
            .init("playback", "smartCrossfade", fluent("smart_crossfade"), fluent("mac_skip_the_fade_inside_an_album_and_over_silence")),
            .init("playback", "backBehavior", fluent("mac_previous_button"), fluent("mac_rewind_first_or_always_go_back")),
            .init("playback", "streamQuality", fluent("stream_quality"), fluent("mac_control_streaming_bitrate")),
            .init("playback", "autoplayRadio", fluent("mac_autoplay"), fluent("mac_keep_playing_similar_music_when_the_queue_ends")),
            .init("playback", "skipExplicit", fluent("mac_skip_explicit_songs"), fluent("mac_filter_explicit_tracks_from_playback")),
            .init("playback", "pauseWatchHistory", fluent("mac_pause_listening_history"), fluent("mac_keep_plays_out_of_your_history_on_the_service")),
            .init("sound", "gain", fluent("replay_gain"), fluent("mac_replaygain_album_gain_track_gain_and")),
            .init("sound", "equalizer", fluent("equalizer"), fluent("mac_presets_and_frequency_bands")),
            .init("lyrics", "preferWordSyncedLyrics", fluent("mac_prefer_word_by_word_lyrics"), fluent("mac_use_lyrics_timed_per_word_when")),
            .init("lyrics", "preferLocalLyrics", fluent("mac_prefer_lyrics_in_the_music_files"), fluent("mac_use_embedded_and_lrc_lyrics_before")),
            .init("lyrics", "romanizeLyrics", fluent("romanize_lyrics"), fluent("mac_show_a_latin_script_reading_under")),
            .init("lyrics", "lyricsDepthBlur", fluent("mac_blur_inactive_lines"), fluent("mac_soften_the_lyrics_around_the_current_line")),
            .init("lyrics", "lyricsDepthBlurStrength", fluent("mac_blur_strength"), fluent("mac_control_the_depth_blur_on_inactive_lyrics")),
            .init("lyrics", "lyricsOffsetAuto", fluent("mac_adjust_timing_automatically"), fluent("mac_compensate_for_the_measured_output_latency")),
            .init("lyrics", "lyricsOffsetMs", fluent("lyrics_offset"), fluent("mac_adjust_the_timing_in_milliseconds")),
            .init("sources", "sources", fluent("mac_music_sources"), fluent("mac_add_folders_and_servers_test_connections")),
            .init("account", "account", fluent("source_account"), fluent("mac_profile_sign_in_recovery_code_and")),
            .init("integrations", "integrations", fluent("mac_integrations"), fluent("mac_scrobbling_discord_and_connected_services")),
            .init("plugins", "plugins", fluent("plugins"), fluent("mac_install_update_and_remove_extensions_from")),
            .init("advanced", "radioRegistries", Strings.label("radio_registries", "Radio registries"), fluent("mac_add_or_remove_station_directories")),
            .init("advanced", "listenAddress", fluent("mac_remote_access"), fluent("mac_set_the_address_other_devices_use")),
            .init("advanced", "hubURL", fluent("mac_kopuz_hub_server"), fluent("mac_choose_a_synchronization_server")),
            .init("advanced", "hubSyncEnabled", fluent("mac_hub_sync"), fluent("mac_sync_your_account_between_devices")),
            .init("advanced", "hubRemoteControlEnabled", fluent("mac_remote_control"), fluent("mac_control_playback_from_connected_devices")),
            .init("advanced", "hubPublicRemoteControlEnabled", fluent("mac_public_remote_control"), fluent("mac_allow_remote_control_through_the_public_hub")),
            .init("advanced", "tracingEnabled", fluent("mac_detailed_logging"), fluent("mac_write_a_trace_of_what_the")),
            .init("advanced", "logs", Strings.label("export_logs", "Export logs"), fluent("mac_open_the_logs_folder_or_save")),
        ] + Command.allCases.map { SettingEntry($0) }
    }
}

@MainActor @Observable
final class SettingsSelection {
    static let shared = SettingsSelection()
    var query = ""
    var target: String?
}

extension View {
    func settingTarget(_ id: String) -> some View {
        modifier(SettingTarget(id: id))
    }
}

private struct SettingTarget: ViewModifier {
    let id: String

    func body(content: Content) -> some View {
        let active = SettingsSelection.shared.target == id
        content
            .id(id)
            .background {
                if active {
                    RoundedRectangle(cornerRadius: 6).fill(.tint.opacity(0.16)).padding(-5)
                }
            }
            .task(id: active) {
                guard active else { return }
                try? await Task.sleep(for: .seconds(2))
                if !Task.isCancelled, SettingsSelection.shared.target == id { SettingsSelection.shared.target = nil }
            }
    }
}

struct SettingResults: View {
    let query: String

    var body: some View {
        let matches = SettingEntry.available.filter { $0.matches(query) }
        let groups = Dictionary(grouping: matches, by: \.tab)
        if matches.isEmpty {
            ContentUnavailableView.search(text: query)
        } else {
            GroupedSettingsForm {
                ForEach(groups.keys.sorted(), id: \.self) { tab in
                    Section(groups[tab]?.first?.tabTitle ?? tab) {
                        ForEach(groups[tab] ?? []) { entry in
                            Button { entry.open() } label: {
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(entry.title)
                                        Text(entry.detail).font(.callout).foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.forward").foregroundStyle(.tertiary)
                                }
                                .contentShape(.rect)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
        }
    }
}

extension Kopuz_V1_ConfigEdit.OneOf_Edit {
    var settingKey: Kopuz_V1_SettingKey? {
        switch self {
        case .autoCheckUpdates: .autoCheckUpdates
        case .autoFetchCovers: .autoFetchCovers
        case .autoplayRadio: .autoplayRadio
        case .backBehavior: .backBehavior
        case .channelMode: .channelMode
        case .crossfadeSeconds: .crossfadeSeconds
        case .customThemes: .customThemes
        case .deviceChangeBehavior: .deviceChangeBehavior
        case .exclusiveOutput: .exclusiveOutput
        case .fullscreenUsePlayerBar: .fullscreenUsePlayerBar
        case .hubPublicRemoteControlEnabled: .hubPublicRemoteControlEnabled
        case .hubRemoteControlEnabled: .hubRemoteControlEnabled
        case .hubSyncEnabled: .hubSyncEnabled
        case .hubURL: .hubURL
        case .language: .language
        case .listenAddress: .listenAddress
        case .liveThemePath: .liveThemePath
        case .lyricsDepthBlur: .lyricsDepthBlur
        case .lyricsDepthBlurStrength: .lyricsDepthBlurStrength
        case .lyricsOffsetAuto: .lyricsOffsetAuto
        case .lyricsOffsetMs: .lyricsOffsetMs
        case .offlineCacheEnabled: .offlineCacheEnabled
        case .offlineCacheMaxBytes: .offlineCacheMaxBytes
        case .offlineQuality: .offlineQuality
        case .outputDevice: .outputDevice
        case .pauseWatchHistory: .pauseWatchHistory
        case .playerBarPosition: .playerBarPosition
        case .preferLocalLyrics: .preferLocalLyrics
        case .preferWordSyncedLyrics: .preferWordSyncedLyrics
        case .radioRegistries: .radioRegistries
        case .reduceAnimations: .reduceAnimations
        case .romanizeLyrics: .romanizeLyrics
        case .sampleRateMode: .sampleRateMode
        case .showRowImages: .showRowImages
        case .showSourceToggle: .showSourceToggle
        case .skipExplicit: .skipExplicit
        case .smartCrossfade: .smartCrossfade
        case .streamQuality: .streamQuality
        case .syncIntervalMinutes: .syncIntervalMinutes
        case .theme: .theme
        case .coverArtBackground: .coverArtBackground
        case .coverArtDarkening: .coverArtDarkening
        case .coverArtBlur: .coverArtBlur
        case .customBackgroundPath: .customBackgroundPath
        case .customFontPath: .customFontPath
        case .tracingEnabled: .tracingEnabled
        case .volumeScrollStep: .volumeScrollStep
        default: nil
        }
    }
}

struct ManagedSettings: View {
    let locks: [Kopuz_V1_SettingLock]

    var body: some View {
        let managed = locks.filter { if case .managedFile = $0.by { true } else { false } }.count
        let files = locks.filter { if case .dropIn = $0.by { true } else { false } }.count
        let environment = locks.filter { if case .envVar = $0.by { true } else { false } }.count
        HStack(spacing: 14) {
            if managed > 0 { Label(fluent("mac_managed_file_arg1", ["v1": "\(managed)"]), systemImage: "lock") }
            if files > 0 { Label(fluent("mac_drop_in_files_arg1", ["v1": "\(files)"]), systemImage: "doc.on.doc") }
            if environment > 0 { Label(fluent("mac_environment_arg1", ["v1": "\(environment)"]), systemImage: "terminal") }
        }
        .foregroundStyle(.secondary).font(.callout)
    }
}
