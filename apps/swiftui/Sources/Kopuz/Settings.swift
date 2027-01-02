import AppKit
import KopuzProto
import SwiftUI

/// The daemon's settings as it last reported them, and the one way to change them: a typed
/// edit, applied here at once and then replaced by what the daemon says it stored.
@MainActor
@Observable
final class Preferences {
    static let shared = Preferences()

    private(set) var view: Kopuz_V1_ConfigView? {
        didSet {
            let next = config.language
            if oldValue?.config.language != next {
                languageTask?.cancel()
                languageTask = Task { await Strings.useLanguageAsync(next) }
            }
        }
    }
    private(set) var error: String?
    private var daemon: Daemon { .shared }
    @ObservationIgnored private var writes: Task<Void, Never>?
    @ObservationIgnored private var languageTask: Task<Void, Never>?
    @ObservationIgnored private var unsettled = 0

    var config: Kopuz_V1_Config { view?.config ?? .init() }

    var outputDeviceBinding: Binding<String> {
        Binding(
            get: { self.config.hasOutputDevice ? self.config.outputDevice : "" },
            set: { id in
                self.edit(.outputDevice(.with { if !id.isEmpty { $0.value = id } })) {
                    if id.isEmpty { $0.clearOutputDevice() } else { $0.outputDevice = id }
                }
            }
        )
    }

    func load() async {
        guard let api = daemon.api else { return }
        do {
            let stored = try await api.getConfig(.init())
            error = nil
            if unsettled == 0, stored.revision >= view?.revision ?? 0 { view = stored }
        } catch {
            self.error = Daemon.describe(error)
        }
    }

    /// Why `key` can't be changed here: the file or variable that pins it.
    func lock(_ key: Kopuz_V1_SettingKey) -> String? {
        guard let lock = view?.locks.first(where: { $0.key == key }) else { return nil }
        return Self.describeLock(lock)
    }

    private static func describeLock(_ lock: Kopuz_V1_SettingLock) -> String {
        switch lock.by {
        case .managedFile(let path): String(localized: "Set in \(path), which Kopuz can't write")
        case .dropIn(let path): String(localized: "Set by the drop-in \(path)")
        case .envVar(let name): String(localized: "Set by the \(name) environment variable")
        case nil: String(localized: "Locked")
        }
    }

    /// The settings by their key in the TOML file.
    private static let settingKeysByName: [String: Kopuz_V1_SettingKey] = [
        "theme": .theme,
        "live_theme_path": .liveThemePath,
        "language": .language,
        "reduce_animations": .reduceAnimations,
        "fullscreen_use_player_bar": .fullscreenUsePlayerBar,
        "cover_art_background": .coverArtBackground,
        "cover_art_darkening": .coverArtDarkening,
        "cover_art_blur": .coverArtBlur,
        "custom_background_path": .customBackgroundPath,
        "custom_font_path": .customFontPath,
        "tracing_enabled": .tracingEnabled,
        "auto_check_updates": .autoCheckUpdates,
        "minimize_to_tray": .minimizeToTray,
        "show_source_toggle": .showSourceToggle,
        "show_row_images": .showRowImages,
        "volume_scroll_step": .volumeScrollStep,
        "crossfade_seconds": .crossfadeSeconds,
        "custom_themes": .customThemes,
        "back_behavior": .backBehavior,
        "channel_mode": .channelMode,
        "equalizer": .equalizer,
        "device_change_behavior": .deviceChangeBehavior,
        "sample_rate_mode": .sampleRateMode,
        "titlebar_mode": .titlebarMode,
        "offline_quality": .offlineQuality,
        "player_bar_position": .playerBarPosition,
        "ui_style": .uiStyle,
        "settings_layout": .settingsLayout,
        "auto_fetch_covers": .autoFetchCovers,
        "cover_fetch_strategy": .coverFetchStrategy,
        "radio_registries": .radioRegistries,
        "prefer_local_lyrics": .preferLocalLyrics,
        "romanize_lyrics": .romanizeLyrics,
        "lyrics_offset_ms": .lyricsOffsetMs,
        "lyrics_offset_auto": .lyricsOffsetAuto,
        "lyrics_depth_blur": .lyricsDepthBlur,
        "lyrics_depth_blur_strength": .lyricsDepthBlurStrength,
        "local_sources": .localSources,
        "folder_sources": .localSources,
        "replay_gain": .replayGain,
        "stream_quality": .streamQuality,
        "autoplay_radio": .autoplayRadio,
        "skip_explicit": .skipExplicit,
        "skip_sponsors": .skipSponsors,
        "soft_switch": .softSwitch,
        "pause_watch_history": .pauseWatchHistory,
        "smart_crossfade": .smartCrossfade,
        "sync_interval_minutes": .syncIntervalMinutes,
        "discord_presence": .discordPresence,
        "discord_presence_source": .discordPresenceSource,
        "spotify_browser": .spotifyBrowser,
        "spotify_prefer_active_device": .spotifyPreferActiveDevice,
        "ytdlp_output_dir": .downloaderOutputDir,
        "downloader_output_dir": .downloaderOutputDir,
        "ytdlp_options": .downloaderOptions,
        "downloader_options": .downloaderOptions,
        "connectivity_check_urls": .connectivityCheckUrls,
        "offline_cache_enabled": .offlineCacheEnabled,
        "offline_cache_max_bytes": .offlineCacheMaxBytes,
        "listen_address": .listenAddress,
        "discord_presence_upload_cover": .discordPresenceUploadCover,
        "discord_presence_listen_button": .discordPresenceListenButton,
        "output_device": .outputDevice,
        "exclusive_output": .exclusiveOutput,
        "prefer_word_synced_lyrics": .preferWordSyncedLyrics,
        "hub_url": .hubURL,
        "hub_sync_enabled": .hubSyncEnabled,
        "hub_remote_control_enabled": .hubRemoteControlEnabled,
        "hub_public_remote_control_enabled": .hubPublicRemoteControlEnabled,
        "log_collection_enabled": .logCollectionEnabled,
        "log_collection_url": .logCollectionURL,
    ]

    /// The same for a form field, which names its setting by its key in the settings file.
    func lock(named name: String) -> String? {
        guard let key = Self.settingKeysByName[name.lowercased()] else { return nil }
        return lock(key)
    }

    /// Save one edit; the task answers why it was refused, or nil once it is stored.
    @discardableResult
    func edit(_ edit: Kopuz_V1_ConfigEdit.OneOf_Edit, apply: (inout Kopuz_V1_Config) -> Void = { _ in }) -> Task<String?, Never> {
        editAll([edit], apply: apply)
    }

    @discardableResult
    func editAll(_ edits: [Kopuz_V1_ConfigEdit.OneOf_Edit], apply: (inout Kopuz_V1_Config) -> Void = { _ in }) -> Task<String?, Never> {
        write(apply) { api in
            let report = try await api.editConfig(.with { $0.edits = edits.map { edit in .with { $0.edit = edit } } })
            var refusals: [String] = []
            for outcome in report.outcomes {
                switch outcome.outcome {
                case .locked:
                    let text = String(localized: "That setting is locked by configuration.")
                    if !refusals.contains(text) { refusals.append(text) }
                case .invalid(let invalid):
                    if !refusals.contains(invalid.reason) { refusals.append(invalid.reason) }
                default: break
                }
            }
            return (report.view, refusals.isEmpty ? nil : refusals.joined(separator: " "))
        }
    }

    /// The daemon refuses this one as a config edit: its artwork service owns it.
    func setAutoFetchCovers(_ on: Bool) {
        write { $0.autoFetchCovers = on } _: { api in
            _ = try await api.setArtworkSettings(.with {
                $0.values = [.with { $0.key = "auto_fetch_covers"; $0.value = on ? "true" : "false" }]
            })
            return (nil, nil)
        }
    }

    /// Writes go out one after another, and only the last one's answer replaces what is shown,
    /// so an answer that left before a newer change cannot put the old value back.
    @discardableResult
    private func write(
        _ apply: (inout Kopuz_V1_Config) -> Void,
        _ send: @escaping @Sendable (KopuzClient) async throws -> (Kopuz_V1_ConfigView?, String?)
    ) -> Task<String?, Never> {
        if var next = view {
            apply(&next.config)
            view = next
        }
        unsettled += 1
        let previous = writes
        let task = Task { () -> String? in
            await previous?.value
            var stored: Kopuz_V1_ConfigView?
            var refusal: String?
            if let api = daemon.api {
                do { (stored, refusal) = try await send(api) } catch { refusal = Daemon.describe(error) }
            } else {
                refusal = fluent("daemon_unreachable")
            }
            unsettled -= 1
            if let refusal { daemon.raise(.init(level: .error, text: refusal)) }
            if unsettled == 0 {
                if let stored { view = stored } else { await load() }
            }
            return refusal
        }
        writes = Task { _ = await task.value }
        return task
    }

    /// A control's binding to one setting: reads the stored value, writes through `edit`.
    func binding<Value>(
        _ keyPath: WritableKeyPath<Kopuz_V1_Config, Value>,
        _ edit: @escaping (Value) -> Kopuz_V1_ConfigEdit.OneOf_Edit
    ) -> Binding<Value> {
        Binding(
            get: { self.config[keyPath: keyPath] },
            set: { value in self.edit(edit(value)) { $0[keyPath: keyPath] = value } }
        )
    }
}

private enum SettingsTab: String, CaseIterable, Identifiable {
    case general, appearance, playback, sources, account, extensions, advanced

    var id: String { rawValue }

    static func from(storedTab raw: String) -> SettingsTab {
        switch raw {
        case "general": .general
        case "appearance": .appearance
        case "playback", "sound", "lyrics": .playback
        case "sources": .sources
        case "account": .account
        case "extensions", "integrations", "plugins": .extensions
        case "advanced", "shortcuts": .advanced
        default: .general
        }
    }
}

private enum PlaybackSubtab: String, CaseIterable, Identifiable {
    case playback, sound, lyrics

    var id: String { rawValue }

    var title: String {
        switch self {
        case .playback: fluent("playback_extras")
        case .sound: String(localized: "Sound")
        case .lyrics: fluent("lyrics")
        }
    }
}

private enum ExtensionsSubtab: String, CaseIterable, Identifiable {
    case integrations, plugins

    var id: String { rawValue }

    var title: String {
        switch self {
        case .integrations: String(localized: "Integrations")
        case .plugins: fluent("plugins")
        }
    }
}

private enum AdvancedSubtab: String, CaseIterable, Identifiable {
    case advanced, shortcuts

    var id: String { rawValue }

    var title: String {
        switch self {
        case .advanced: String(localized: "Advanced")
        case .shortcuts: String(localized: "Shortcuts")
        }
    }
}

private struct SubtabContainer<Tab: Hashable & CaseIterable & Identifiable, Content: View>: View
where Tab.AllCases: RandomAccessCollection {
    let label: LocalizedStringKey
    @Binding var selection: Tab
    let pickerWidth: CGFloat
    let title: (Tab) -> String
    @ViewBuilder var content: (Tab) -> Content

    var body: some View {
        VStack(spacing: 0) {
            Picker(label, selection: $selection) {
                ForEach(Tab.allCases) { tab in
                    Text(title(tab)).tag(tab)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(maxWidth: pickerWidth)
            .padding(.vertical, 10)
            Divider()
            content(selection)
                .contentMargins(.top, 10, for: .scrollContent)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

struct SettingsView: View {
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }
    @AppStorage("settings.tab") private var tab = SettingsTab.general.rawValue
    @State private var playbackSubtab: PlaybackSubtab = .playback
    @State private var extensionsSubtab: ExtensionsSubtab = .integrations
    @State private var advancedSubtab: AdvancedSubtab = .advanced
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool {
        preferences.config.reduceAnimations || accessibilityReduceMotion
    }

    private var topTab: Binding<SettingsTab> {
        Binding(
            get: { SettingsTab.from(storedTab: tab) },
            set: { next in
                switch next {
                case .playback: tab = playbackSubtab.rawValue
                case .extensions: tab = extensionsSubtab.rawValue
                case .advanced: tab = advancedSubtab.rawValue
                default: tab = next.rawValue
                }
            }
        )
    }

    private var playbackSubtabBinding: Binding<PlaybackSubtab> {
        Binding(
            get: { PlaybackSubtab(rawValue: tab) ?? playbackSubtab },
            set: { next in
                playbackSubtab = next
                tab = next.rawValue
            }
        )
    }

    private var extensionsSubtabBinding: Binding<ExtensionsSubtab> {
        Binding(
            get: { ExtensionsSubtab(rawValue: tab) ?? extensionsSubtab },
            set: { next in
                extensionsSubtab = next
                tab = next.rawValue
            }
        )
    }

    private var advancedSubtabBinding: Binding<AdvancedSubtab> {
        Binding(
            get: { AdvancedSubtab(rawValue: tab) ?? advancedSubtab },
            set: { next in
                advancedSubtab = next
                tab = next.rawValue
            }
        )
    }

    var body: some View {
        TabView(selection: topTab) {
            Tab(fluent("general"), systemImage: "gearshape", value: SettingsTab.general) {
                GeneralSettings()
            }
            Tab(fluent("appearance"), systemImage: "paintbrush", value: SettingsTab.appearance) {
                AppearanceSettings()
            }
            Tab(fluent("playback_extras"), systemImage: "speaker.wave.2", value: SettingsTab.playback) {
                SubtabContainer(label: "Playback section", selection: playbackSubtabBinding, pickerWidth: 340, title: \.title) { sub in
                    switch sub {
                    case .playback: PlaybackSettings()
                    case .sound: SoundSettings()
                    case .lyrics: LyricsSettings()
                    }
                }
            }
            Tab(fluent("sources"), systemImage: "music.note.house", value: SettingsTab.sources) {
                SourcesSettings()
            }
            Tab(fluent("source_account"), systemImage: "person.crop.circle", value: SettingsTab.account) {
                AccountSettings()
            }
            Tab("Extensions", systemImage: "puzzlepiece.extension", value: SettingsTab.extensions) {
                SubtabContainer(label: "Extensions section", selection: extensionsSubtabBinding, pickerWidth: 260, title: \.title) { sub in
                    switch sub {
                    case .integrations: IntegrationsSettings()
                    case .plugins: PluginsSettings()
                    }
                }
            }
            Tab("Advanced", systemImage: "wrench.and.screwdriver", value: SettingsTab.advanced) {
                SubtabContainer(label: "Advanced section", selection: advancedSubtabBinding, pickerWidth: 260, title: \.title) { sub in
                    switch sub {
                    case .advanced: AdvancedSettings()
                    case .shortcuts: ShortcutsSettings()
                    }
                }
            }
        }
        .frame(minWidth: 680, idealWidth: 720, minHeight: 480, idealHeight: 540)
        .onChange(of: tab, initial: true) { _, value in
            syncSubtab(value)
        }
        .overlay {
            if !daemon.connected {
                ContentUnavailableView(
                    "Kopuz Isn't Running",
                    systemImage: "bolt.horizontal.circle",
                    description: Text("Settings appear once the app connects to its music service.")
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(.windowBackground)
            } else if preferences.view == nil {
                if let error = preferences.error {
                    ContentUnavailableView {
                        Label("Couldn't Read Settings", systemImage: "exclamationmark.triangle")
                    } description: {
                        Text(error)
                    } actions: {
                        Button("Try Again") { Task { await preferences.load() } }
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(.windowBackground)
                } else {
                    ProgressView()
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(.windowBackground)
                }
            }
        }
        // The main window's toast can be closed or behind this one.
        .overlay(alignment: .bottom) {
            if let notice = daemon.notice {
                HStack(spacing: 6) {
                    NoticeToast(notice: notice)
                    Button {
                        daemon.notice = nil
                    } label: {
                        Image(systemName: "xmark")
                            .font(.caption.weight(.semibold))
                    }
                    .chromeButton(circle: true)
                    .controlSize(.small)
                    .accessibilityLabel("Dismiss notification")
                }
                .frame(maxWidth: 560)
                .padding(.horizontal, 16)
                .padding(.top, 16)
                .padding(.bottom, SettingsTab.from(storedTab: tab) == .sources ? 52 : 16)
                .onHover { daemon.setNoticeHovering($0) }
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(reduceMotion ? nil : .snappy, value: daemon.notice)
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") { await preferences.load() }
    }

    private func syncSubtab(_ raw: String) {
        if let sub = PlaybackSubtab(rawValue: raw) {
            playbackSubtab = sub
        } else if let sub = ExtensionsSubtab(rawValue: raw) {
            extensionsSubtab = sub
        } else if let sub = AdvancedSubtab(rawValue: raw) {
            advancedSubtab = sub
        }
    }
}

struct GroupedSettingsForm<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        Form {
            content
        }
        .formStyle(.grouped)
    }
}

struct SettingsForm<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        GroupedSettingsForm { content }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

extension View {
    /// Disable a control whose setting a file or variable pins, and say which one.
    func setting(_ key: Kopuz_V1_SettingKey) -> some View {
        modifier(SettingLockModifier(key: key))
    }
}

private struct SettingLockModifier: ViewModifier {
    let key: Kopuz_V1_SettingKey

    @ViewBuilder
    func body(content: Content) -> some View {
        if let lock = Preferences.shared.lock(key) {
            VStack(alignment: .leading, spacing: 4) {
                content
                    .disabled(true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                LockNote(text: lock)
            }
        } else {
            content
        }
    }
}

struct LockNote: View {
    let text: String

    var body: some View {
        Label(text, systemImage: "lock.fill")
            .font(.caption)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}

/// A setting's label, subtitle and lock notice. They are separate views, as a grouped form lays out
/// its rows from them.
@MainActor
@ViewBuilder
private func settingLabel(
    _ title: LocalizedStringKey,
    subtitle: LocalizedStringKey? = nil,
    lock: String? = nil
) -> some View {
    Text(title)
    if let subtitle {
        Text(subtitle)
    }
    if let lock {
        LockNote(text: lock)
    }
}

@MainActor
@ViewBuilder
private func settingLabel(
    verbatim title: String,
    subtitle: String? = nil,
    lock: String? = nil
) -> some View {
    Text(verbatim: title)
    if let subtitle, !subtitle.isEmpty {
        Text(verbatim: subtitle)
    }
    if let lock {
        LockNote(text: lock)
    }
}

private struct GeneralSettings: View {
    private static let intervals: [UInt32] = [0, 15, 30, 60, 360, 720, 1440, 10080]
    @AppStorage(SnowOverlay.key) private var snows = true
    @AppStorage(VisualizerStyle.key) private var visualizerStyle = VisualizerStyle.off.rawValue
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }

    var body: some View {
        let updatesLock = preferences.lock(.autoCheckUpdates)
        let coversLock = preferences.lock(.autoFetchCovers)
        let syncLock = preferences.lock(.syncIntervalMinutes)
        let motionLock = preferences.lock(.reduceAnimations)
        let libraryJobs = daemon.runningJobs.filter { $0.kind == .scan || $0.kind == .librarySync }

        SettingsForm {
            Section("Updates") {
                Toggle(isOn: preferences.binding(\.autoCheckUpdates) { .autoCheckUpdates($0) }) {
                    settingLabel("Check for updates automatically", lock: updatesLock)
                }
                .disabled(updatesLock != nil)
                UpdateRow()
            }
            Section {
                Toggle(isOn: Binding(
                    get: { preferences.config.autoFetchCovers },
                    set: { preferences.setAutoFetchCovers($0) }
                )) {
                    settingLabel("Fetch missing artwork automatically", lock: coversLock)
                }
                .disabled(coversLock != nil)
                if daemon.capabilities.sync || daemon.capabilities.scanFolders {
                    let syncLabel = daemon.capabilities.sync
                        ? String(localized: "Sync with the server")
                        : String(localized: "Rescan folders")
                    LabeledContent {
                        Picker(syncLabel, selection: preferences.binding(\.syncIntervalMinutes) { .syncIntervalMinutes($0) }) {
                            Text("Never").tag(UInt32(0))
                            Text("Every 15 minutes").tag(UInt32(15))
                            Text("Every 30 minutes").tag(UInt32(30))
                            Text("Every hour").tag(UInt32(60))
                            Text("Every 6 hours").tag(UInt32(360))
                            Text("Every 12 hours").tag(UInt32(720))
                            Text("Every day").tag(UInt32(1440))
                            Text("Every week").tag(UInt32(10080))
                            let current = preferences.config.syncIntervalMinutes
                            if !Self.intervals.contains(current) {
                                Text("Every \(counted(current, "minute"))").tag(current)
                            }
                        }
                        .labelsHidden()
                        .disabled(syncLock != nil)
                    } label: {
                        settingLabel(verbatim: syncLabel, lock: syncLock)
                    }
                }
                if daemon.capabilities.scanFolders || daemon.capabilities.sync {
                    LabeledContent("Refresh") {
                        HStack {
                            if daemon.capabilities.scanFolders {
                                Button("Rescan") { daemon.startJob(.scan) }
                            }
                            if daemon.capabilities.sync {
                                Button("Sync Now") { daemon.startJob(.librarySync) }
                            }
                        }
                        .disabled(!libraryJobs.isEmpty)
                    }
                }
            } header: {
                Text("Library")
            } footer: {
                if !libraryJobs.isEmpty {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(libraryJobs, id: \.id) { job in
                            JobProgressView(job: job)
                        }
                    }
                }
            }
            Section {
                Toggle("Work offline", isOn: Binding(
                    get: { daemon.network.offlineMode == .requested },
                    set: { daemon.setOffline($0) }
                ))
            } header: {
                Text("Network")
            } footer: {
                Text(daemon.network.internetDown
                    ? "The internet is unreachable. Kopuz plays what it has offline until it's back."
                    : "Play only music that's on this Mac or saved for offline listening.")
                    .foregroundStyle(.secondary)
            }
            OfflineSection()
            Section("Motion") {
                Toggle(isOn: preferences.binding(\.reduceAnimations) { .reduceAnimations($0) }) {
                    settingLabel("Reduce animations", lock: motionLock)
                }
                .disabled(motionLock != nil)
                Toggle(isOn: $snows) {
                    settingLabel(verbatim: fluent("interface_snow"), subtitle: fluent("interface_snow_description"))
                }
                LabeledContent {
                    Picker(fluent("visualizer"), selection: $visualizerStyle) {
                        ForEach(VisualizerStyle.allCases, id: \.rawValue) { style in
                            Text(verbatim: style.title).tag(style.rawValue)
                        }
                    }
                    .labelsHidden()
                } label: {
                    settingLabel(
                        verbatim: fluent("visualizer"),
                        subtitle: preferences.config.reduceAnimations
                            ? fluent("visualizer_needs_motion")
                            : fluent("visualizer_description")
                    )
                }
            }
        }
    }
}

/// Songs kept on this Mac for listening without a connection, and how much room they may take.
private struct OfflineSection: View {
    private static let capGigabytes: [UInt64] = [1, 2, 5, 10, 20, 50]
    private static let gigabyte: UInt64 = 1_000_000_000

    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }
    @State private var status: Kopuz_V1_OfflineCacheStatus?
    @State private var clearing = false

    var body: some View {
        let config = preferences.config
        let offlineEnabled = !config.hasOfflineCacheEnabled || config.offlineCacheEnabled
        let enabledLock = preferences.lock(.offlineCacheEnabled)
        let capLock = preferences.lock(.offlineCacheMaxBytes)
        let qualityLock = preferences.lock(.offlineQuality)
        let presetBytes = Self.capGigabytes.map { $0 * Self.gigabyte }

        Section {
            Toggle(isOn: Binding(
                get: { offlineEnabled },
                set: { value in preferences.edit(.offlineCacheEnabled(value)) { $0.offlineCacheEnabled = value } }
            )) {
                settingLabel(
                    "Keep recently played songs offline",
                    subtitle: "Streamed songs stay on this Mac so they play without a connection.",
                    lock: enabledLock
                )
            }
            .disabled(enabledLock != nil)

            LabeledContent {
                let currentCap = config.offlineCacheMaxBytes > 0 ? config.offlineCacheMaxBytes : 5 * Self.gigabyte
                Picker("Use up to", selection: Binding(
                    get: { currentCap },
                    set: { value in preferences.edit(.offlineCacheMaxBytes(value)) { $0.offlineCacheMaxBytes = value } }
                )) {
                    ForEach(presetBytes, id: \.self) { bytes in
                        Text(ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file))
                            .tag(bytes)
                    }
                    if !presetBytes.contains(currentCap) {
                        Text(ByteCountFormatter.string(fromByteCount: Int64(currentCap), countStyle: .file))
                            .tag(currentCap)
                    }
                }
                .labelsHidden()
                .disabled(!offlineEnabled || capLock != nil)
            } label: {
                settingLabel("Use up to", lock: capLock)
            }

            LabeledContent {
                Picker("Quality", selection: preferences.binding(\.offlineQuality) { .offlineQuality($0) }) {
                    Text("128 kbps").tag(Kopuz_V1_OfflineQuality.kbps128)
                    Text("160 kbps").tag(Kopuz_V1_OfflineQuality.kbps160)
                    Text("192 kbps").tag(Kopuz_V1_OfflineQuality.kbps192)
                    Text("256 kbps").tag(Kopuz_V1_OfflineQuality.kbps256)
                    Text("320 kbps").tag(Kopuz_V1_OfflineQuality.kbps320)
                    Text("Original").tag(Kopuz_V1_OfflineQuality.original)
                }
                .labelsHidden()
                .disabled(!offlineEnabled || qualityLock != nil)
            } label: {
                settingLabel("Quality", lock: qualityLock)
            }

            if let status {
                LabeledContent {
                    Button("Clear") { clearing = true }
                        .disabled(status.tracks == 0)
                        .confirmationDialog("Clear the songs kept offline?", isPresented: $clearing) {
                            Button("Clear", role: .destructive) {
                                Task {
                                    _ = await daemon.perform { try await $0.clearOfflineCache(.init()) }
                                    await load()
                                }
                            }
                        } message: {
                            Text("They won't play without a connection until they are streamed again. Your downloads are kept.")
                        }
                } label: {
                    Text("In use")
                    Text("\(counted(status.tracks, "song")), \(ByteCountFormatter.string(fromByteCount: Int64(status.usedBytes), countStyle: .file))")
                }
            }
        } header: {
            Text("Offline")
        }
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") { await load() }
    }

    private func load() async {
        status = await daemon.perform { try await $0.getOfflineCacheStatus(.init()) }
    }
}

struct JobProgressView: View {
    let job: Kopuz_V1_JobProgress

    var body: some View {
        let daemon = Daemon.shared
        let stopping = daemon.stoppingJobs.contains(job.id)
        HStack(spacing: 8) {
            progress
            if stopping {
                ProgressView()
                    .controlSize(.small)
                    .frame(width: 24, height: 24)
                    .help("Stopping…")
            } else {
                Button {
                    daemon.cancelJob(job.id)
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(.secondary)
                        .frame(width: 24, height: 24)
                        .contentShape(.rect)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel("Cancel \(job.kind.title)")
                .help("Cancel")
            }
        }
    }

    @ViewBuilder private var progress: some View {
        if job.hasTotal, job.total > 0 {
            ProgressView(value: Double(min(job.current, job.total)), total: Double(job.total)) {
                Text(job.kind.title)
            } currentValueLabel: {
                Text(job.hasMessage && !job.message.isEmpty ? job.message : "\(job.current) of \(job.total)")
            }
        } else {
            ProgressView {
                Text(job.hasMessage && !job.message.isEmpty ? "\(job.kind.title): \(job.message)" : job.kind.title)
            }
            .progressViewStyle(.linear)
        }
    }
}

private struct UpdateRow: View {
    private var daemon: Daemon { .shared }
    @State private var version = ""
    @State private var checking = false

    var body: some View {
        LabeledContent {
            HStack {
                switch daemon.update?.state {
                case .available(let update) where update.installable:
                    Button("Install \(update.version)") { daemon.installUpdate() }
                case .available(let update):
                    Link("Get \(update.version)", destination: URL(string: update.releaseURL) ?? URL(string: "https://github.com/Kopuz-org/kopuz/releases")!)
                case .downloading(let download):
                    if download.total > 0 {
                        ProgressView(value: Double(min(download.done, download.total)), total: Double(download.total))
                            .frame(width: 120)
                    } else {
                        ProgressView()
                            .progressViewStyle(.linear)
                            .frame(width: 120)
                    }
                case .ready:
                    Button("Quit to Update") { NSApp.terminate(nil) }
                default:
                    if checking {
                        ProgressView().controlSize(.small)
                    } else {
                        Button("Check Now") { check() }
                    }
                }
            }
        } label: {
            Text(version.isEmpty ? "Kopuz" : "Kopuz \(version)")
            if !statusText.isEmpty {
                Text(statusText)
            }
        }
        .task(id: daemon.connected) {
            guard daemon.connected else { return }
            if let status = await daemon.perform({ try await $0.getStatus(.init()) }) {
                version = status.version
            }
        }
    }

    private var statusText: String {
        switch daemon.update?.state {
        case .current: String(localized: "Up to date")
        case .available(let update): String(localized: "Version \(update.version) is available")
        case .downloading(let download): String(localized: "Downloading \(download.version)…")
        case .ready: String(localized: "Ready to install")
        case .failed(let update): String(localized: "Couldn't update to \(update.version)")
        case nil: ""
        }
    }

    private func check() {
        checking = true
        Task {
            _ = await daemon.perform { try await $0.checkForUpdate(.init()) }
            checking = false
        }
    }
}

private struct PlaybackSettings: View {
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }
    @State private var devices: [Kopuz_V1_OutputDevice] = []
    @State private var refreshingDevices = false

    var body: some View {
        let config = preferences.config
        let deviceLock = preferences.lock(.outputDevice)
        let exclusiveLock = preferences.lock(.exclusiveOutput)
        let sampleRateLock = preferences.lock(.sampleRateMode)
        let deviceChangeLock = preferences.lock(.deviceChangeBehavior)
        let channelLock = preferences.lock(.channelMode)
        let smartCrossfadeLock = preferences.lock(.smartCrossfade)
        let softSwitchLock = preferences.lock(.softSwitch)
        let backLock = preferences.lock(.backBehavior)
        let qualityLock = preferences.lock(.streamQuality)
        let autoplayLock = preferences.lock(.autoplayRadio)
        let skipSponsorsLock = preferences.lock(.skipSponsors)
        let explicitLock = preferences.lock(.skipExplicit)
        let historyLock = preferences.lock(.pauseWatchHistory)

        SettingsForm {
            Section("Output") {
                let savedDevice = config.hasOutputDevice ? config.outputDevice : ""
                LabeledContent {
                    HStack(spacing: 6) {
                        Picker("Output device", selection: preferences.outputDeviceBinding) {
                            Text("System Default").tag("")
                            Divider()
                            ForEach(devices, id: \.id) { device in
                                Text(device.name).tag(device.id)
                            }
                            if !savedDevice.isEmpty, !devices.contains(where: { $0.id == savedDevice }) {
                                Text("\(savedDevice) (Unavailable)").tag(savedDevice)
                            }
                        }
                        .labelsHidden()
                        .disabled(deviceLock != nil)
                        if refreshingDevices {
                            ProgressView()
                                .controlSize(.small)
                                .frame(width: 24, height: 24)
                        } else {
                            Button {
                                Task { await loadDevices() }
                            } label: {
                                Image(systemName: "arrow.clockwise")
                                    .foregroundStyle(.secondary)
                                    .frame(width: 24, height: 24)
                                    .contentShape(.rect)
                            }
                            .buttonStyle(.borderless)
                            .disabled(!daemon.connected)
                            .help("Refresh Output Devices")
                            .accessibilityLabel("Refresh Output Devices")
                        }
                    }
                } label: {
                    settingLabel("Output device", lock: deviceLock)
                }

                Toggle(isOn: preferences.binding(\.exclusiveOutput) { .exclusiveOutput($0) }) {
                    settingLabel(
                        "Exclusive access",
                        subtitle: "Take the device for Kopuz alone, so nothing else mixes into the signal.",
                        lock: exclusiveLock
                    )
                }
                .disabled(exclusiveLock != nil)

                LabeledContent {
                    Picker("Sample rate", selection: preferences.binding(\.sampleRateMode) { .sampleRateMode($0) }) {
                        Text("Follow the system").tag(Kopuz_V1_SampleRateMode.system)
                        Text("Match each track").tag(Kopuz_V1_SampleRateMode.source)
                    }
                    .labelsHidden()
                    .disabled(sampleRateLock != nil)
                } label: {
                    settingLabel("Sample rate", lock: sampleRateLock)
                }

                LabeledContent {
                    Picker("When the output device changes", selection: preferences.binding(\.deviceChangeBehavior) { .deviceChangeBehavior($0) }) {
                        Text("Keep playing").tag(Kopuz_V1_DeviceChangeBehavior.resume)
                        Text("Pause").tag(Kopuz_V1_DeviceChangeBehavior.pause)
                    }
                    .labelsHidden()
                    .disabled(deviceChangeLock != nil)
                } label: {
                    settingLabel("When the output device changes", lock: deviceChangeLock)
                }

                LabeledContent {
                    Picker("Channels", selection: preferences.binding(\.channelMode) { .channelMode($0) }) {
                        Text("Stereo").tag(Kopuz_V1_ChannelMode.stereo)
                        Text("Mono").tag(Kopuz_V1_ChannelMode.mono)
                        Text("Left only").tag(Kopuz_V1_ChannelMode.leftOnly)
                        Text("Right only").tag(Kopuz_V1_ChannelMode.rightOnly)
                        Text("Swap left and right").tag(Kopuz_V1_ChannelMode.swapLeftRight)
                    }
                    .labelsHidden()
                    .disabled(channelLock != nil)
                } label: {
                    settingLabel("Channels", lock: channelLock)
                }
            }

            Section("Transitions") {
                CrossfadeRow()
                Toggle(isOn: Binding(
                    get: { config.smartCrossfade },
                    set: { value in preferences.edit(.smartCrossfade(value)) { $0.smartCrossfade = value } }
                )) {
                    settingLabel(
                        "Smart crossfade",
                        subtitle: "Skip the fade inside an album and over silence.",
                        lock: smartCrossfadeLock
                    )
                }
                .disabled(config.crossfadeSeconds == 0 || smartCrossfadeLock != nil)

                Toggle(isOn: Binding(
                    get: { config.softSwitch },
                    set: { value in preferences.edit(.softSwitch(value)) { $0.softSwitch = value } }
                )) {
                    settingLabel(
                        verbatim: fluent("soft_switch"),
                        subtitle: fluent("soft_switch_description"),
                        lock: softSwitchLock
                    )
                }
                .disabled(softSwitchLock != nil)

                LabeledContent {
                    Picker("Previous button", selection: preferences.binding(\.backBehavior) { .backBehavior($0) }) {
                        Text("Rewind, then go back").tag(Kopuz_V1_BackBehavior.rewindThenPrev)
                        Text("Always go back").tag(Kopuz_V1_BackBehavior.alwaysPrev)
                    }
                    .labelsHidden()
                    .disabled(backLock != nil)
                } label: {
                    settingLabel("Previous button", lock: backLock)
                }
            }

            Section("Streaming") {
                if daemon.capabilities.streamQuality {
                    LabeledContent {
                        Picker("Quality", selection: preferences.binding(\.streamQuality) { .streamQuality($0) }) {
                            Text("Low").tag(Kopuz_V1_StreamQuality.low)
                            Text("Normal").tag(Kopuz_V1_StreamQuality.normal)
                            Text("High").tag(Kopuz_V1_StreamQuality.high)
                        }
                        .labelsHidden()
                        .disabled(qualityLock != nil)
                    } label: {
                        settingLabel("Quality", lock: qualityLock)
                    }
                }
                Toggle(isOn: preferences.binding(\.autoplayRadio) { .autoplayRadio($0) }) {
                    settingLabel(
                        "Autoplay",
                        subtitle: "Keep playing similar music when the queue ends.",
                        lock: autoplayLock
                    )
                }
                .disabled(autoplayLock != nil)
                Toggle(isOn: Binding(
                    get: { config.skipSponsors },
                    set: { value in preferences.edit(.skipSponsors(value)) { $0.skipSponsors = value } }
                )) {
                    settingLabel(
                        verbatim: fluent("skip_sponsors"),
                        subtitle: fluent("skip_sponsors_hint"),
                        lock: skipSponsorsLock
                    )
                }
                .disabled(skipSponsorsLock != nil)
                if daemon.capabilities.explicitFlags {
                    Toggle(isOn: preferences.binding(\.skipExplicit) { .skipExplicit($0) }) {
                        settingLabel("Skip explicit songs", lock: explicitLock)
                    }
                    .disabled(explicitLock != nil)
                }
                if daemon.capabilities.watchHistory {
                    Toggle(isOn: preferences.binding(\.pauseWatchHistory) { .pauseWatchHistory($0) }) {
                        settingLabel(
                            "Pause listening history",
                            subtitle: "Don't add what you play to your history on the service.",
                            lock: historyLock
                        )
                    }
                    .disabled(historyLock != nil)
                }
            }
        }
        .task(id: daemon.connected) {
            guard daemon.connected else { return }
            await loadDevices()
        }
    }

    private func loadDevices() async {
        refreshingDevices = true
        defer { refreshingDevices = false }
        if let list = await daemon.perform({ try await $0.getOutputDevices(.init()) }) {
            devices = list.devices
        }
    }
}

private struct CrossfadeRow: View {
    private var preferences: Preferences { .shared }
    @State private var seconds: Double?
    @State private var isDragging = false
    @State private var commitTask: Task<Void, Never>?

    var body: some View {
        let lock = preferences.lock(.crossfadeSeconds)
        let stored = Double(preferences.config.crossfadeSeconds)
        let shown = seconds ?? stored
        LabeledContent {
            HStack {
                Slider(
                    value: Binding(
                        get: { shown },
                        set: { value in
                            seconds = value
                            if !isDragging { scheduleCommit() }
                        }
                    ),
                    in: 0...12,
                    step: 1
                ) { editing in
                    isDragging = editing
                    if editing {
                        commitTask?.cancel()
                    } else {
                        commitNow()
                    }
                }
                .frame(width: 190)
                .disabled(lock != nil)
                .accessibilityLabel("Crossfade")
                .accessibilityValue(shown == 0 ? String(localized: "Off") : "\(Int(shown.rounded())) s")
                Text(shown == 0 ? "Off" : "\(Int(shown.rounded())) s")
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .frame(minWidth: 38, alignment: .trailing)
            }
        } label: {
            settingLabel(
                "Crossfade",
                subtitle: "Overlap the end of one song with the start of the next.",
                lock: lock
            )
        }
        .onDisappear { commitNow() }
    }

    private func scheduleCommit() {
        commitTask?.cancel()
        commitTask = Task {
            do { try await Task.sleep(for: .milliseconds(250)) } catch { return }
            commitNow()
        }
    }

    private func commitNow() {
        commitTask?.cancel()
        commitTask = nil
        guard let value = seconds else { return }
        let whole = UInt32(value.rounded())
        seconds = nil
        preferences.edit(.crossfadeSeconds(whole)) { $0.crossfadeSeconds = whole }
    }
}

private struct SoundSettings: View {
    private var preferences: Preferences { .shared }

    var body: some View {
        let gain = preferences.config.replayGain
        let equalizer = preferences.config.equalizer
        let gainLock = preferences.lock(.replayGain)
        let equalizerLock = preferences.lock(.equalizer)
        SettingsForm {
            Section {
                Group {
                    Picker("Use", selection: replayGain(\.mode)) {
                        Text("Off").tag(Kopuz_V1_ReplayGainMode.off)
                        Text("Track gain").tag(Kopuz_V1_ReplayGainMode.track)
                        Text("Album gain").tag(Kopuz_V1_ReplayGainMode.album)
                        Text("Album gain for albums, track gain otherwise").tag(Kopuz_V1_ReplayGainMode.auto)
                    }
                    Toggle("Prevent clipping", isOn: replayGain(\.preventClipping))
                        .disabled(gain.mode == .off)
                    Toggle(isOn: Binding(
                        get: { !gain.hasNormalizeLoudness || gain.normalizeLoudness },
                        set: { value in
                            var settings = preferences.config.replayGain
                            settings.normalizeLoudness = value
                            preferences.edit(.replayGain(settings)) { $0.replayGain = settings }
                        }
                    )) {
                        Text("Normalize streamed music")
                        Text("Level songs from streaming services by their loudness, even without tags.")
                    }
                    DecibelSlider(title: "Pre-amp", value: gain.preampDb, range: -15...15, edit: { value in
                        var settings = preferences.config.replayGain
                        settings.preampDb = value
                        return .replayGain(settings)
                    }, apply: { config, value in
                        config.replayGain.preampDb = value
                    })
                    .disabled(gain.mode == .off)
                    DecibelSlider(title: "Gain for untagged songs", value: gain.fallbackGainDb, range: -15...15, edit: { value in
                        var settings = preferences.config.replayGain
                        settings.fallbackGainDb = value
                        return .replayGain(settings)
                    }, apply: { config, value in
                        config.replayGain.fallbackGainDb = value
                    })
                    .disabled(gain.mode == .off)
                }
                .disabled(gainLock != nil)
            } header: {
                Text("Volume normalization")
            } footer: {
                if let gainLock { LockNote(text: gainLock) }
            }
            Section {
                Group {
                    Toggle("Equalizer", isOn: equalizerBinding(\.enabled))
                    Picker("Preset", selection: Binding(
                        get: { equalizer.preset },
                        set: { preset in
                            var settings = preferences.config.equalizer
                            settings.preset = preset
                            if let preamp = preset.preamp { settings.preampDb = preamp }
                            preferences.edit(.equalizer(settings)) { $0.equalizer = settings }
                        }
                    )) {
                        ForEach(Kopuz_V1_EqPreset.choices, id: \.self) { preset in
                            Text(preset.title).tag(preset)
                        }
                    }
                    .disabled(!equalizer.enabled)
                    DecibelSlider(title: "Pre-amp", value: equalizer.preampDb, range: -12...6, edit: { value in
                        var settings = preferences.config.equalizer
                        settings.preampDb = value
                        return .equalizer(settings)
                    }, apply: { config, value in
                        config.equalizer.preampDb = value
                    })
                    .disabled(!equalizer.enabled)
                    EqualizerBands(settings: equalizer)
                }
                .disabled(equalizerLock != nil)
            } header: {
                Text("Equalizer")
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(equalizer.enabled ? "Moving a band switches the preset to Custom." : "Turn the equalizer on to hear these changes.")
                        .foregroundStyle(.secondary)
                    if let equalizerLock { LockNote(text: equalizerLock) }
                }
            }
        }
    }

    private func replayGain<Value>(_ keyPath: WritableKeyPath<Kopuz_V1_ReplayGainSettings, Value>) -> Binding<Value> {
        Binding(
            get: { preferences.config.replayGain[keyPath: keyPath] },
            set: { value in
                var settings = preferences.config.replayGain
                settings[keyPath: keyPath] = value
                preferences.edit(.replayGain(settings)) { $0.replayGain = settings }
            }
        )
    }

    private func equalizerBinding<Value>(_ keyPath: WritableKeyPath<Kopuz_V1_EqualizerSettings, Value>) -> Binding<Value> {
        Binding(
            get: { preferences.config.equalizer[keyPath: keyPath] },
            set: { value in
                var settings = preferences.config.equalizer
                settings[keyPath: keyPath] = value
                preferences.edit(.equalizer(settings)) { $0.equalizer = settings }
            }
        )
    }
}

/// A gain in decibels, heard while dragging and saved when it settles.
private struct DecibelSlider: View {
    let title: LocalizedStringKey
    let value: Float
    let range: ClosedRange<Float>
    let edit: (Float) -> Kopuz_V1_ConfigEdit.OneOf_Edit
    let apply: (inout Kopuz_V1_Config, Float) -> Void
    @State private var dragging: Float?
    @State private var isDragging = false
    @State private var previewTask: Task<Void, Never>?
    @State private var commitTask: Task<Void, Never>?

    var body: some View {
        let shown = dragging ?? value
        LabeledContent(title) {
            HStack {
                Slider(
                    value: Binding(
                        get: { shown },
                        set: { raw in
                            let snapped = (raw * 2).rounded() / 2
                            dragging = snapped
                            preview(snapped)
                            if !isDragging { scheduleCommit() }
                        }
                    ),
                    in: range
                ) { editing in
                    isDragging = editing
                    if editing {
                        commitTask?.cancel()
                    } else {
                        commitNow()
                    }
                }
                .frame(width: 190)
                .accessibilityLabel(title)
                .accessibilityValue(decibels(shown))
                Text(decibels(shown))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .frame(minWidth: 62, alignment: .trailing)
            }
        }
        .onDisappear { commitNow() }
        .onChange(of: value) { if !isDragging { discard() } }
    }

    /// A preset picked meanwhile sets its own gain, which the waiting one must not replace.
    private func discard() {
        commitTask?.cancel()
        previewTask?.cancel()
        dragging = nil
    }

    private func preview(_ value: Float) {
        previewTask?.cancel()
        let next = edit(value)
        previewTask = Task {
            do { try await Task.sleep(for: .milliseconds(40)) } catch { return }
            switch next {
            case .replayGain(let gain):
                _ = try? await Daemon.shared.api?.previewReplayGain(gain)
            case .equalizer(let eq):
                _ = try? await Daemon.shared.api?.previewEqualizer(eq)
            default:
                break
            }
        }
    }

    private func scheduleCommit() {
        commitTask?.cancel()
        commitTask = Task {
            do { try await Task.sleep(for: .milliseconds(250)) } catch { return }
            commitNow()
        }
    }

    private func commitNow() {
        commitTask?.cancel()
        commitTask = nil
        previewTask?.cancel()
        previewTask = nil
        guard let final = dragging else { return }
        dragging = nil
        Preferences.shared.edit(edit(final)) { apply(&$0, final) }
    }
}

func decibels(_ value: Float) -> String {
    let normalized = abs(value) < 0.05 ? Float(0) : value
    return String(format: normalized > 0 ? "+%.1f dB" : "%.1f dB", normalized)
}

/// Ten bands, heard while dragging and saved as Custom when they settle.
private struct EqualizerBands: View {
    let settings: Kopuz_V1_EqualizerSettings
    @State private var dragging: [Float]?
    @State private var previewTask: Task<Void, Never>?
    @State private var commitTask: Task<Void, Never>?
    private static let frequencies = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"]

    var body: some View {
        let bands = dragging ?? settings.resolvedBands
        HStack(alignment: .bottom, spacing: 6) {
            VStack(spacing: 6) {
                Text("dB")
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
                    .frame(height: 14)
                VStack(spacing: 0) {
                    Text("+12")
                    Spacer(minLength: 0)
                    Text("0")
                    Spacer(minLength: 0)
                    Text("-12")
                }
                .font(.caption2.monospacedDigit())
                .foregroundStyle(.tertiary)
                .frame(height: 120)
                Text("Hz")
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
                    .frame(height: 14)
            }
            .frame(width: 24, alignment: .trailing)
            .opacity(settings.enabled ? 1 : 0.45)
            .accessibilityHidden(true)

            HStack(alignment: .bottom, spacing: 0) {
                ForEach(Array(Self.frequencies.enumerated()), id: \.offset) { index, frequency in
                    let gain = bands[index]
                    let nonZero = abs(gain) >= 0.05
                    VStack(spacing: 6) {
                        Text(Self.bandLabel(gain))
                            .font(.caption2.monospacedDigit())
                            .foregroundStyle(nonZero && settings.enabled ? HierarchicalShapeStyle.primary : .secondary)
                            .opacity(settings.enabled ? 1 : 0.45)
                            .lineLimit(1)
                            .frame(height: 14)
                        VerticalBandSlider(
                            value: gain,
                            frequency: frequency,
                            onDrag: { value in updateBand(index, to: value, commit: .none) },
                            onCommit: { value in updateBand(index, to: value, commit: .immediate) },
                            onStep: { value in updateBand(index, to: value, commit: .debounced) }
                        )
                        .frame(width: 30, height: 120)
                        Text(frequency)
                            .font(.caption2.monospacedDigit())
                            .foregroundStyle(.secondary)
                            .opacity(settings.enabled ? 1 : 0.45)
                            .lineLimit(1)
                            .frame(height: 14)
                    }
                    .frame(maxWidth: .infinity)
                }
            }
            .background {
                Rectangle()
                    .fill(Color.primary.opacity(settings.enabled ? 0.12 : 0.06))
                    .frame(height: 1)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
        }
        .padding(.vertical, 8)
        .disabled(!settings.enabled)
        .onDisappear { flushCommit() }
        .onChange(of: settings.preset) { discard() }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Equalizer bands")
    }

    /// A preset picked while an edit waits to be saved wins over it.
    private func discard() {
        commitTask?.cancel()
        previewTask?.cancel()
        dragging = nil
    }

    private enum CommitMode { case none, debounced, immediate }

    private func updateBand(_ index: Int, to value: Float, commit: CommitMode) {
        var next = dragging ?? settings.resolvedBands
        next[index] = value
        dragging = next
        preview(next)
        switch commit {
        case .none:
            commitTask?.cancel()
        case .debounced:
            commitTask?.cancel()
            commitTask = Task {
                do { try await Task.sleep(for: .milliseconds(250)) } catch { return }
                flushCommit()
            }
        case .immediate:
            flushCommit()
        }
    }

    private func flushCommit() {
        commitTask?.cancel()
        commitTask = nil
        previewTask?.cancel()
        previewTask = nil
        guard let final = dragging else { return }
        dragging = nil
        var saved = Preferences.shared.config.equalizer
        saved.preset = .custom
        saved.bands = final
        Preferences.shared.edit(.equalizer(saved)) { $0.equalizer = saved }
    }

    private static func bandLabel(_ value: Float) -> String {
        let normalized = abs(value) < 0.05 ? Float(0) : value
        if normalized == 0 { return "0" }
        return normalized.truncatingRemainder(dividingBy: 1) == 0
            ? String(format: "%+.0f", normalized)
            : String(format: "%+.1f", normalized)
    }

    private func preview(_ bands: [Float]) {
        previewTask?.cancel()
        var next = Preferences.shared.config.equalizer
        next.preset = .custom
        next.bands = bands
        let preview = next
        previewTask = Task {
            do { try await Task.sleep(for: .milliseconds(40)) } catch { return }
            _ = try? await Daemon.shared.api?.previewEqualizer(preview)
        }
    }
}

/// `NSSlider`, because a rotated SwiftUI slider ignores Up and Down and reads wrong in VoiceOver.
private struct VerticalBandSlider: NSViewRepresentable {
    let value: Float
    let frequency: String
    let onDrag: (Float) -> Void
    let onCommit: (Float) -> Void
    let onStep: (Float) -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(self)
    }

    func makeNSView(context: Context) -> NSSlider {
        let slider = NSSlider(
            value: Double(value),
            minValue: -12,
            maxValue: 12,
            target: context.coordinator,
            action: #selector(Coordinator.changed(_:))
        )
        slider.isVertical = true
        slider.controlSize = .small
        slider.tickMarkPosition = .leading
        slider.numberOfTickMarks = 5
        slider.allowsTickMarkValuesOnly = false
        slider.isContinuous = true
        slider.setAccessibilityLabel("\(frequency) Hz")
        slider.setAccessibilityValue(decibels(value))
        return slider
    }

    func updateNSView(_ slider: NSSlider, context: Context) {
        context.coordinator.parent = self
        slider.isEnabled = context.environment.isEnabled
        if !context.coordinator.isDragging, abs(slider.doubleValue - Double(value)) > 0.01 {
            slider.doubleValue = Double(value)
        }
        slider.setAccessibilityLabel("\(frequency) Hz")
        slider.setAccessibilityValue(decibels(value))
    }

    @MainActor
    final class Coordinator: NSObject {
        var parent: VerticalBandSlider
        var isDragging = false

        init(_ parent: VerticalBandSlider) {
            self.parent = parent
        }

        @objc func changed(_ sender: NSSlider) {
            let snapped = Float((sender.doubleValue * 2).rounded() / 2)
            sender.doubleValue = Double(snapped)
            sender.setAccessibilityValue(decibels(snapped))
            switch NSApp.currentEvent?.type {
            case .leftMouseDown, .leftMouseDragged:
                isDragging = true
                parent.onDrag(snapped)
            case .leftMouseUp:
                isDragging = false
                parent.onCommit(snapped)
            default:
                isDragging = false
                parent.onStep(snapped)
            }
        }
    }
}

extension Kopuz_V1_EqualizerSettings {
    /// The curve the preset plays, as `EqPreset::gains` in the config crate spells it.
    var resolvedBands: [Float] {
        if preset == .custom {
            return bands.count == 10 ? bands : Array(repeating: 0, count: 10)
        }
        return preset.gains
    }
}

extension Kopuz_V1_EqPreset {
    static let choices: [Self] = [.flat, .bassBoost, .trebleBoost, .vocalBoost, .loudness, .custom]

    var title: LocalizedStringKey {
        switch self {
        case .bassBoost: "Bass Boost"
        case .trebleBoost: "Treble Boost"
        case .vocalBoost: "Vocal Boost"
        case .loudness: "Loudness"
        case .custom: "Custom"
        default: "Flat"
        }
    }

    var gains: [Float] {
        switch self {
        case .bassBoost: [7.0, 6.5, 5.0, 3.5, 1.0, -0.5, -1.0, -1.5, -1.5, -1.5]
        case .trebleBoost: [-1.5, -1.5, -1.0, -0.5, 0.0, 0.5, 2.0, 4.0, 6.0, 6.5]
        case .vocalBoost: [-2.5, -2.0, -1.5, 0.0, 2.5, 3.5, 3.0, 2.5, 0.5, -0.5]
        case .loudness: [5.0, 4.5, 3.0, 1.5, 0.5, 0.0, 1.0, 2.5, 4.0, 4.5]
        default: Array(repeating: 0, count: 10)
        }
    }

    var preamp: Float? {
        switch self {
        case .flat: 0
        case .bassBoost: -4
        case .trebleBoost: -2
        case .vocalBoost: -1.5
        case .loudness: -5
        default: nil
        }
    }
}

private struct LyricsSettings: View {
    private var preferences: Preferences { .shared }

    var body: some View {
        let config = preferences.config
        let wordSyncedLock = preferences.lock(.preferWordSyncedLyrics)
        let localLock = preferences.lock(.preferLocalLyrics)
        let romanizeLock = preferences.lock(.romanizeLyrics)
        let blurLock = preferences.lock(.lyricsDepthBlur)
        let strengthLock = preferences.lock(.lyricsDepthBlurStrength)
        let autoOffsetLock = preferences.lock(.lyricsOffsetAuto)
        let offsetLock = preferences.lock(.lyricsOffsetMs)

        SettingsForm {
            Section("Sources") {
                Toggle(isOn: preferences.binding(\.preferWordSyncedLyrics) { .preferWordSyncedLyrics($0) }) {
                    settingLabel(
                        "Prefer word-by-word lyrics",
                        subtitle: "Use lyrics timed per word when a provider has them.",
                        lock: wordSyncedLock
                    )
                }
                .disabled(wordSyncedLock != nil)

                Toggle(isOn: preferences.binding(\.preferLocalLyrics) { .preferLocalLyrics($0) }) {
                    settingLabel(
                        "Prefer lyrics in the music files",
                        subtitle: "Use embedded and .lrc lyrics before looking online.",
                        lock: localLock
                    )
                }
                .disabled(localLock != nil)

                Toggle(isOn: preferences.binding(\.romanizeLyrics) { .romanizeLyrics($0) }) {
                    settingLabel(
                        "Romanize lyrics",
                        subtitle: "Show a Latin-script reading under Japanese, Korean, Chinese and Cyrillic lines.",
                        lock: romanizeLock
                    )
                }
                .disabled(romanizeLock != nil)
            }
            Section("Display") {
                Toggle(isOn: preferences.binding(\.lyricsDepthBlur) { .lyricsDepthBlur($0) }) {
                    settingLabel("Blur inactive lines", lock: blurLock)
                }
                .disabled(blurLock != nil)

                LabeledContent {
                    Stepper(
                        value: preferences.binding(\.lyricsDepthBlurStrength) { .lyricsDepthBlurStrength($0) },
                        in: 10...200,
                        step: 10
                    ) {
                        Text("\(config.lyricsDepthBlurStrength)%")
                            .monospacedDigit()
                    }
                    .disabled(!config.lyricsDepthBlur || strengthLock != nil)
                } label: {
                    settingLabel("Blur strength", lock: strengthLock)
                }
            }
            Section("Timing") {
                Toggle(isOn: preferences.binding(\.lyricsOffsetAuto) { .lyricsOffsetAuto($0) }) {
                    settingLabel(
                        "Adjust timing automatically",
                        subtitle: "Compensate for the output device's delay.",
                        lock: autoOffsetLock
                    )
                }
                .disabled(autoOffsetLock != nil)

                LabeledContent {
                    Stepper(
                        value: preferences.binding(\.lyricsOffsetMs) { .lyricsOffsetMs($0) },
                        in: -5000...5000,
                        step: 100
                    ) {
                        Text(config.lyricsOffsetMs == 0 ? "None" : String(format: "%+.1f s", Double(config.lyricsOffsetMs) / 1000))
                            .monospacedDigit()
                    }
                    .disabled(config.lyricsOffsetAuto || offsetLock != nil)
                } label: {
                    settingLabel("Offset", lock: offsetLock)
                }
            }
        }
    }
}

private struct AdvancedSettings: View {
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }
    @State private var listen = ""
    @State private var status: Kopuz_V1_DaemonStatus?
    @State private var refused: (text: String, reason: String)?
    @State private var savingListen = false
    @FocusState private var listenFocused: Bool

    var body: some View {
        let config = preferences.config
        let listenLock = preferences.lock(.listenAddress)
        let tracingLock = preferences.lock(.tracingEnabled)
        let logLock = preferences.lock(.logCollectionEnabled)
        let dirtyListen = listen != config.listenAddress

        SettingsForm {
            RadioRegistries()
            Section {
                LabeledContent {
                    HStack(spacing: 8) {
                        TextField("Address", text: $listen, prompt: Text("Off"))
                            .textFieldStyle(.roundedBorder)
                            .labelsHidden()
                            .autocorrectionDisabled()
                            .frame(width: 210)
                            .focused($listenFocused)
                            .disabled(listenLock != nil || savingListen)
                            .onSubmit { commitListen(retry: true) }
                        if savingListen {
                            ProgressView().controlSize(.small)
                        }
                        Button("Apply") { commitListen(retry: true) }
                            .buttonStyle(.borderedProminent)
                            .disabled(!dirtyListen || savingListen || listenLock != nil)
                    }
                } label: {
                    Text("Address")
                    if let listenLock {
                        LockNote(text: listenLock)
                    }
                    if let refused, refused.text == listen {
                        Label(refused.reason, systemImage: "exclamationmark.circle.fill")
                            .font(.caption)
                            .foregroundStyle(.red)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            } header: {
                Text("Remote access")
            } footer: {
                Text("Let other devices reach this Mac's Kopuz at an address like 0.0.0.0:7878. Leave it empty to keep Kopuz on this Mac only.")
                    .foregroundStyle(.secondary)
            }
            Section("Diagnostics") {
                Toggle(isOn: preferences.binding(\.tracingEnabled) { .tracingEnabled($0) }) {
                    settingLabel(
                        "Detailed logging",
                        subtitle: "Write a trace of what the music service does, for bug reports.",
                        lock: tracingLock
                    )
                }
                .disabled(tracingLock != nil)

                Toggle(isOn: Binding(
                    get: { config.logCollectionEnabled },
                    set: { on in preferences.edit(.logCollectionEnabled(.with { $0.value = on })) { $0.logCollectionEnabled = on } }
                )) {
                    settingLabel(
                        verbatim: fluent("log_collection"),
                        subtitle: fluent("log_collection_description"),
                        lock: logLock
                    )
                }
                .disabled(logLock != nil)

                if let status {
                    LabeledContent("Version", value: status.version)
                    LabeledContent("Running for", value: Duration.seconds(Int64(status.uptimeSecs)).formatted(.units(allowed: [.days, .hours, .minutes], width: .wide, maximumUnitCount: 2)))
                }
                LabeledContent("Socket") {
                    Text(Daemon.socketPath)
                        .textSelection(.enabled)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.trailing)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .task(id: preferences.view?.revision) {
            if !listenFocused { listen = config.listenAddress }
            status = await daemon.perform { try await $0.getStatus(.init()) }
        }
    }

    private func commitListen(retry: Bool = false) {
        guard listen != preferences.config.listenAddress,
              retry || listen != refused?.text,
              preferences.lock(.listenAddress) == nil else { return }
        let value = listen
        savingListen = true
        let saved = preferences.edit(.listenAddress(value)) { $0.listenAddress = value }
        Task {
            refused = await saved.value.map { (value, $0) }
            savingListen = false
        }
    }
}
