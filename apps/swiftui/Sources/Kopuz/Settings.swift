import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

/// The daemon's settings as it last reported them, and the one way to change them: a typed
/// edit, applied here at once and then replaced by what the daemon says it stored.
@MainActor
@Observable
final class Preferences {
    static let shared = Preferences()

    let window = WindowPreferences()
    private(set) var view: Kopuz_V1_ConfigView? {
        didSet {
            window.update(config)
            if self === Self.shared, oldValue?.config.language != view?.config.language {
                Strings.useLanguage(config.language)
            }
        }
    }
    private(set) var error: String?
    private(set) var saved: [Kopuz_V1_SettingKey: Date] = [:]
    private let daemon: Daemon

    init(daemon: Daemon = .shared) {
        self.daemon = daemon
    }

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
            view = try await api.getConfig(.init())
            error = nil
        } catch {
            self.error = Daemon.describe(error)
        }
    }

    /// Why `key` can't be changed here: the file or variable that pins it.
    func lock(_ key: Kopuz_V1_SettingKey) -> String? {
        guard let lock = view?.locks.first(where: { $0.key == key }) else { return nil }
        return switch lock.by {
        case .managedFile(let path): fluent("mac_set_in_arg1_which_kopuz_can_t_write", ["v1": "\(path)"])
        case .dropIn(let path): fluent("mac_set_by_the_drop_in_arg1", ["v1": "\(path)"])
        case .envVar(let name): fluent("mac_set_by_the_arg1_environment_variable", ["v1": "\(name)"])
        case nil: fluent("mac_locked")
        }
    }

    func edit(_ edit: Kopuz_V1_ConfigEdit.OneOf_Edit, apply: (inout Kopuz_V1_Config) -> Void = { _ in }) {
        editAll([edit], apply: apply)
    }

    func editAll(_ edits: [Kopuz_V1_ConfigEdit.OneOf_Edit], apply: (inout Kopuz_V1_Config) -> Void = { _ in }) {
        if view != nil { apply(&view!.config) }
        Task {
            let report = await daemon.perform { api in
                try await api.editConfig(.with { $0.edits = edits.map { edit in .with { $0.edit = edit } } })
            }
            guard let report else {
                await load()
                return
            }
            view = report.view
            for (edit, outcome) in zip(edits, report.outcomes) {
                switch outcome.outcome {
                case .applied:
                    if let key = edit.settingKey { saved[key] = .now }
                case .locked:
                    daemon.raise(.init(level: .warning, text: fluent("mac_that_setting_is_locked_by_a_settings_file")))
                case .invalid(let invalid):
                    daemon.raise(.init(level: .error, text: invalid.reason))
                default:
                    break
                }
            }
        }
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

struct SettingsView: View {
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }
    @AppStorage("settings.tab") private var tab = "general"

    // Color the selected gear's strokes directly to avoid the toolbar's tint halo.
    private static let selectedGear: Image = {
        guard let gear = NSImage(systemSymbolName: "gear", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(paletteColors: [.controlAccentColor])) else {
            return Image(systemName: "gear")
        }
        return Image(nsImage: gear)
    }()

    var body: some View {
        @Bindable var selection = SettingsSelection.shared
        Group {
            if !daemon.connected || preferences.view == nil {
                ContentUnavailableView {
                    Label(fluent("mac_settings_unavailable"), systemImage: "bolt.horizontal.circle")
                } description: {
                    Text(preferences.error ?? fluent("mac_settings_appear_once_kopuz_connects_to"))
                } actions: {
                    Button(fluent("retry")) {
                        if daemon.connected { Task { await preferences.load() } }
                        else { daemon.retryNow() }
                    }
                }
                .frame(width: 820, height: 500)
            } else {
                let query = selection.query.trimmingCharacters(in: .whitespacesAndNewlines)
                tabs
                    .accessibilityHidden(!query.isEmpty)
                    .overlay {
                        if !query.isEmpty {
                            SettingResults(query: query).frame(maxWidth: .infinity, maxHeight: .infinity)
                                .background(.windowBackground)
                        }
                    }
                    .searchable(text: $selection.query, prompt: Strings.label("settings_search", "Search Settings"))
                    .environment(\.settingsLocks, preferences.view?.locks ?? [])
            }
        }
        .modifier(InterfaceScale())
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") { await preferences.load() }
    }

    private var tabs: some View {
        TabView(selection: $tab) {
            Group {
                Tab(value: "general") { GeneralSettings() } label: {
                    Label { Text(fluent("general")) } icon: {
                        tab == "general" ? Self.selectedGear : Image(systemName: "gear")
                    }
                }
                Tab(fluent("appearance"), systemImage: "paintpalette", value: "appearance") { AppearanceSettings() }
                Tab(fluent("playback_extras"), systemImage: "play.circle", value: "playback") { PlaybackSettings() }
            }
            Tab(fluent("mac_sound"), systemImage: "slider.vertical.3", value: "sound") { SoundSettings() }
            Tab(fluent("lyrics"), systemImage: "quote.bubble", value: "lyrics") { LyricsSettings() }
            Tab(fluent("sources"), systemImage: "music.note.house", value: "sources") { SourcesSettings() }
            Tab(fluent("source_account"), systemImage: "person.crop.circle", value: "account") { AccountSettings() }
            Tab(fluent("mac_integrations"), systemImage: "link", value: "integrations") { IntegrationsSettings() }
            Tab(fluent("plugins"), systemImage: "puzzlepiece.extension", value: "plugins") { PluginsSettings() }
            Tab(fluent("mac_shortcuts"), systemImage: "keyboard", value: "shortcuts") { ShortcutsSettings() }
            Tab(fluent("mac_advanced"), systemImage: "wrench.and.screwdriver", value: "advanced") { AdvancedSettings() }
        }
        .frame(width: 820)

    }
}

private extension EnvironmentValues {
    @Entry var settingsLocks: [Kopuz_V1_SettingLock] = []
}

struct GroupedSettingsForm<Content: View>: View {
    @Environment(\.settingsLocks) private var locks
    @ViewBuilder var content: Content

    var body: some View {
        Form { content }
        .formStyle(.grouped)
        .playingPaneEdges(fade: 22) {
            if !locks.isEmpty { ManagedSettings(locks: locks).padding(.top, 8) }
        }
    }
}

/// A grouped form at the height its content needs, the shape every settings pane takes.
struct SettingsForm<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        ScrollViewReader { reader in
            GroupedSettingsForm { content }
                .frame(minHeight: 460, idealHeight: 560)
                .task(id: SettingsSelection.shared.target) {
                    guard let id = SettingsSelection.shared.target else { return }
                    await Task.yield()
                    if !Task.isCancelled { reader.scrollTo(id, anchor: .center) }
                }
        }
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
    @State private var saved = false

    func body(content: Content) -> some View {
        let lock = Preferences.shared.lock(key)
        VStack(alignment: .leading, spacing: 4) {
            content.disabled(lock != nil)
            if let lock {
                LockNote(text: lock)
            } else if saved {
                Label(fluent("setting_saved"), systemImage: "checkmark.circle.fill").font(.caption).foregroundStyle(.green)
            }
        }
        .settingTarget(String(describing: key))
        .task(id: Preferences.shared.saved[key]) {
            guard let date = Preferences.shared.saved[key] else { return }
            let remaining = 2 + date.timeIntervalSinceNow
            guard remaining > 0 else { return }
            saved = true
            try? await Task.sleep(for: .seconds(remaining))
            if !Task.isCancelled { saved = false }
        }
    }
}

struct LockNote: View {
    let text: String

    var body: some View {
        Label(text, systemImage: "lock.fill")
            .font(.caption)
            .foregroundStyle(.secondary)
    }
}

private struct GeneralSettings: View {
    @WindowSetting("albums.list") private var list = false
    @WindowSetting("albums.tile") private var size = 180
    @WindowSetting("songs.compact") private var compact = false
    @State private var artwork = false
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }

    var body: some View {
        SettingsForm {
            RunSetupButton().settingTarget("setup")
            Section(fluent("mac_updates")) {
                Toggle(fluent("mac_check_for_updates_automatically"), isOn: preferences.binding(\.autoCheckUpdates) { .autoCheckUpdates($0) })
                    .setting(.autoCheckUpdates)
                UpdateRow().settingTarget("version")
            }
            InterfacePreferences()
            InterfaceEffects()
            SidebarSettings()
            HomeSettings()
            Section {
                GridOptions(list: Binding(get: { list }, set: { value in
                    for facet in ["albums", "artists", "playlists"] {
                        WindowSetting(wrappedValue: false, "\(facet).list").wrappedValue = value
                    }
                }), size: Binding(get: { size }, set: { value in
                    for facet in ["albums", "artists", "playlists"] {
                        WindowSetting(wrappedValue: 180, "\(facet).tile").wrappedValue = value
                    }
                }))
                .settingTarget("grid")
                Picker(fluent("mac_song_density"), selection: Binding(get: { compact }, set: { value in
                    for scope in ["songs", "favorites", "listening"] {
                        WindowSetting(wrappedValue: false, "\(scope).compact").wrappedValue = value
                    }
                })) {
                    Text(fluent("library_density_comfortable")).tag(false)
                    Text(fluent("library_density_compact")).tag(true)
                }
                .settingTarget("density")
                Toggle(fluent("mac_show_artwork_in_lists"), isOn: preferences.binding(\.showRowImages) { .showRowImages($0) })
                    .setting(.showRowImages)
                Toggle(fluent("mac_fetch_missing_artwork_automatically"), isOn: preferences.binding(\.autoFetchCovers) { .autoFetchCovers($0) })
                    .setting(.autoFetchCovers)
                Button(fluent("mac_artwork_settings") + "…") { artwork = true }
                    .sheet(isPresented: $artwork) { ServiceOptionsSheet(kind: .artwork) }
                if daemon.capabilities.sync || daemon.capabilities.scanFolders {
                    let current = preferences.config.syncIntervalMinutes
                    Picker(daemon.capabilities.sync ? fluent("mac_sync_with_the_server") : fluent("mac_rescan_folders"), selection: preferences.binding(\.syncIntervalMinutes) { .syncIntervalMinutes($0) }) {
                        Text(fluent("sync_interval_never")).tag(UInt32(0))
                        Text(fluent("mac_every_15_minutes")).tag(UInt32(15))
                        Text(fluent("mac_every_30_minutes")).tag(UInt32(30))
                        Text(fluent("mac_every_hour")).tag(UInt32(60))
                        Text(fluent("mac_every_6_hours")).tag(UInt32(360))
                        Text(fluent("mac_every_12_hours")).tag(UInt32(720))
                        Text(fluent("mac_every_day")).tag(UInt32(1440))
                        Text(fluent("mac_every_week")).tag(UInt32(10080))
                        if ![0, 15, 30, 60, 360, 720, 1440, 10080].contains(current) {
                            Text(fluent("mac_every_arg1_minutes", ["v1": "\(current)"])).tag(current)
                        }
                    }
                    .setting(.syncIntervalMinutes)
                }
                LabeledContent(fluent("library")) {
                    HStack {
                        if daemon.capabilities.scanFolders {
                            Button(fluent("mac_rescan")) { daemon.startJob(.scan) }
                        }
                        if daemon.capabilities.sync {
                            Button(Strings.label("hub_sync_now", "Sync Now")) { daemon.startJob(.librarySync) }
                        }
                    }
                    .disabled(daemon.jobs.values.contains { $0.kind == .scan || $0.kind == .librarySync })
                }
                InterfaceReset(.library)
            } header: {
                Text(fluent("library"))
            } footer: {
                ForEach(daemon.runningJobs, id: \.id) { job in
                    JobProgressView(job: job)
                }
            }
            NotificationSettings()
            PaletteSettings()
            PlayerBarSettings()
            NowPlayingSettings()
            Section(fluent("keyboard_shortcuts")) {
                Button(fluent("mac_edit_shortcuts") + "…") {
                    UserDefaults.standard.set("shortcuts", forKey: "settings.tab")
                }
                InterfaceReset(.shortcuts)
            }
            Section {
                Toggle(Strings.label("mac_work_offline", "Work offline"), isOn: Binding(
                    get: { daemon.network.offlineMode == .requested },
                    set: { daemon.setOffline($0) }
                )).settingTarget("offline")
            } header: {
                Text(fluent("mac_network"))
            } footer: {
                Text(daemon.network.internetDown
                    ? fluent("mac_the_internet_is_unreachable_kopuz_plays")
                    : fluent("mac_play_only_music_that_s_on"))
                    .foregroundStyle(.secondary)
            }
            OfflineSection()
            Section(fluent("interface_motion")) {
                Toggle(Strings.label("reduce_animations", "Reduce animations"), isOn: preferences.binding(\.reduceAnimations) { .reduceAnimations($0) })
                    .help(fluent(preferences.config.reduceAnimations ? "reduce_animations_overrides_motion" : "reduce_animations_description"))
                    .setting(.reduceAnimations)
            }
            Section { InterfaceReset(.all) }
        }
    }
}

/// Songs kept on this Mac for listening without a connection, and how much room they may take.
private struct OfflineSection: View {
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }
    @State private var status: Kopuz_V1_OfflineCacheStatus?
    @State private var confirmClear = false

    var body: some View {
        let config = preferences.config
        Section {
            Toggle(isOn: Binding(
                get: { !config.hasOfflineCacheEnabled || config.offlineCacheEnabled },
                set: { value in preferences.edit(.offlineCacheEnabled(value)) { $0.offlineCacheEnabled = value } }
            )) {
                Text(fluent("mac_keep_recently_played_songs_offline"))
                Text(fluent("mac_streamed_songs_stay_on_this_mac"))
            }
            .setting(.offlineCacheEnabled)
            Picker(fluent("mac_use_up_to"), selection: Binding(
                get: { config.offlineCacheMaxBytes },
                set: { value in preferences.edit(.offlineCacheMaxBytes(value)) { $0.offlineCacheMaxBytes = value } }
            )) {
                ForEach([1, 2, 5, 10, 20, 50] as [UInt64], id: \.self) { gigabytes in
                    Text(Int64(gigabytes << 30).formatted(.byteCount(style: .binary).locale(Strings.locale)))
                        .tag(gigabytes << 30)
                }
                if ![1, 2, 5, 10, 20, 50].map({ UInt64($0) << 30 }).contains(config.offlineCacheMaxBytes) {
                    Text(Int64(config.offlineCacheMaxBytes).formatted(.byteCount(style: .binary).locale(Strings.locale)))
                        .tag(config.offlineCacheMaxBytes)
                }
            }
            .setting(.offlineCacheMaxBytes)
            Picker(fluent("library_column_quality"), selection: preferences.binding(\.offlineQuality) { .offlineQuality($0) }) {
                Text("128 kbps").tag(Kopuz_V1_OfflineQuality.kbps128)
                Text("160 kbps").tag(Kopuz_V1_OfflineQuality.kbps160)
                Text("192 kbps").tag(Kopuz_V1_OfflineQuality.kbps192)
                Text("256 kbps").tag(Kopuz_V1_OfflineQuality.kbps256)
                Text("320 kbps").tag(Kopuz_V1_OfflineQuality.kbps320)
                Text(fluent("offline_quality_original")).tag(Kopuz_V1_OfflineQuality.original)
            }
            .setting(.offlineQuality)
            if let status {
                LabeledContent {
                    Button(Strings.label("offline_cache_clear", "Clear Cache") + "…") { confirmClear = true }
                        .disabled(status.tracks == 0)
                        .confirmationDialog(fluent("mac_clear_cached_songs_question"), isPresented: $confirmClear) {
                            Button(Strings.label("offline_cache_clear", "Clear Cache"), role: .destructive) {
                                Task {
                                    _ = await daemon.perform { try await $0.clearOfflineCache(.init()) }
                                    await load()
                                }
                            }
                        } message: { Text(fluent("mac_songs_you_downloaded_will_stay_on_this_mac")) }
                } label: {
                    Text(fluent("mac_in_use"))
                    Text(counted(status.tracks, .song))
                    Text(fluent("offline_cache_used", [
                        "used": Int64(clamping: status.usedBytes).formatted(.byteCount(style: .binary).locale(Strings.locale)),
                        "max": Int64(clamping: config.offlineCacheMaxBytes).formatted(.byteCount(style: .binary).locale(Strings.locale))
                    ]))
                }
            }
        } header: {
            Text(fluent("offline_mark"))
        }
        .task(id: daemon.configRevision) { await load() }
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
        HStack {
            progress
            if stopping {
                Text(fluent("mac_stopping") + "…").font(.caption).foregroundStyle(.secondary)
            } else {
                Button(fluent("stop"), systemImage: "xmark.circle.fill") { daemon.cancelJob(job.id) }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
                    .accessibilityLabel(fluent("mac_stop_arg1", ["v1": job.kind.title])).help(fluent("stop"))
            }
        }
    }

    @ViewBuilder private var progress: some View {
        if job.hasTotal, job.total > 0 {
            ProgressView(value: Double(min(job.current, job.total)), total: Double(job.total)) {
                Text(job.kind.title)
            } currentValueLabel: {
                Text(job.hasMessage ? job.message : fluent("mac_arg1_of_arg2", ["v1": "\(job.current)", "v2": "\(job.total)"]))
            }
        } else {
            VStack(alignment: .leading) {
                ProgressView(job.kind.title).progressViewStyle(.linear)
                if job.hasMessage { Text(job.message).font(.caption).foregroundStyle(.secondary) }
            }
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
                Button(fluent("mac_copy_version"), systemImage: "doc.on.doc") {
                    if LogReport.copy(version, to: .general) {
                        daemon.raise(.init(level: .info, text: fluent("mac_version_copied")))
                    } else {
                        daemon.raise(.init(level: .error, text: fluent("mac_couldn_t_copy_version_information")))
                    }
                }
                .labelStyle(.iconOnly)
                .help(fluent("mac_copy_version_information"))
                switch daemon.update?.state {
                case .available(let update) where update.installable:
                    Button(fluent("mac_install_arg1", ["v1": update.version])) { daemon.installUpdate() }
                case .available(let update):
                    Link(fluent("mac_get_arg1", ["v1": update.version]), destination: URL(string: update.releaseURL) ?? URL(string: "https://github.com/Kopuz-org/kopuz/releases")!)
                case .downloading(let download):
                    ProgressView(value: Double(download.done), total: Double(max(download.total, download.done, 1)))
                        .frame(width: 120)
                case .ready:
                    Button(fluent("mac_quit_to_update")) { NSApp.terminate(nil) }
                default:
                    if checking {
                        ProgressView().controlSize(.small)
                    } else {
                        Button(fluent("mac_check_now")) { check() }
                    }
                }
            }
        } label: {
            Text(version.isEmpty ? "Kopuz" : "Kopuz \(version)\(LogReport.revision)")
            Text(statusText)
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
        case .current: fluent("mac_up_to_date")
        case .available(let update): fluent("mac_version_arg1_is_available", ["v1": update.version])
        case .downloading(let download): fluent("mac_downloading_arg1", ["v1": download.version]) + "…"
        case .ready: fluent("mac_ready_to_install")
        case .failed(let update): fluent("mac_couldn_t_update_to_arg1", ["v1": update.version])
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
    @State private var deviceFailure: String?
    @State private var retry = 0

    var body: some View {
        let config = preferences.config
        SettingsForm {
            Section(fluent("settings_group_output")) {
                VolumeStep()
                Picker(fluent("output_device"), selection: preferences.outputDeviceBinding) {
                    Text(Strings.label("output_device_system_default", "System Default")).tag("")
                    Divider()
                    ForEach(devices, id: \.id) { device in
                        Text(device.name).tag(device.id)
                    }
                    if config.hasOutputDevice, !config.outputDevice.isEmpty,
                       !devices.contains(where: { $0.id == config.outputDevice }) {
                        Text(fluent("mac_arg1_unavailable", ["v1": "\(config.outputDevice)"])).tag(config.outputDevice)
                    }
                }
                .setting(.outputDevice)
                if let deviceFailure {
                    HStack {
                        Text(deviceFailure).font(.callout).foregroundStyle(.secondary)
                        Button(fluent("retry")) { retry += 1 }
                    }
                }
                if config.exclusiveOutput || devices.contains(where: { $0.exclusive && $0.id == config.outputDevice }) {
                    Toggle(isOn: preferences.binding(\.exclusiveOutput) { .exclusiveOutput($0) }) {
                        Text(fluent("mac_exclusive_access"))
                        Text(Strings.label("mac_take_the_device_for_kopuz_alone", "Take the device for Kopuz alone so nothing else mixes into the signal."))
                    }
                    .setting(.exclusiveOutput)
                }
                Picker(fluent("sample_rate"), selection: preferences.binding(\.sampleRateMode) { .sampleRateMode($0) }) {
                    Text(fluent("mac_follow_the_system")).tag(Kopuz_V1_SampleRateMode.system)
                    Text(fluent("mac_match_each_track")).tag(Kopuz_V1_SampleRateMode.source)
                }
                .setting(.sampleRateMode)
                Picker(fluent("mac_when_the_output_device_changes"), selection: preferences.binding(\.deviceChangeBehavior) { .deviceChangeBehavior($0) }) {
                    Text(fluent("device_change_resume")).tag(Kopuz_V1_DeviceChangeBehavior.resume)
                    Text(fluent("device_change_pause")).tag(Kopuz_V1_DeviceChangeBehavior.pause)
                }
                .setting(.deviceChangeBehavior)
                Picker(fluent("mac_channels"), selection: preferences.binding(\.channelMode) { .channelMode($0) }) {
                    Text(fluent("channel_mode_stereo")).tag(Kopuz_V1_ChannelMode.stereo)
                    Text(fluent("channel_mode_mono")).tag(Kopuz_V1_ChannelMode.mono)
                    Text(fluent("channel_mode_left_only")).tag(Kopuz_V1_ChannelMode.leftOnly)
                    Text(fluent("channel_mode_right_only")).tag(Kopuz_V1_ChannelMode.rightOnly)
                    Text(fluent("mac_swap_left_and_right")).tag(Kopuz_V1_ChannelMode.swapLeftRight)
                }
                .setting(.channelMode)
            }
            Section(fluent("mac_transitions")) {
                CrossfadeRow()
                Toggle(isOn: Binding(
                    get: { config.smartCrossfade },
                    set: { value in preferences.edit(.smartCrossfade(value)) { $0.smartCrossfade = value } }
                )) {
                    Text(fluent("smart_crossfade"))
                    Text(fluent("mac_skip_the_fade_inside_an_album_and_over_silence"))
                }
                .setting(.smartCrossfade)
                .disabled(config.crossfadeSeconds == 0)
                Picker(fluent("mac_previous_button"), selection: preferences.binding(\.backBehavior) { .backBehavior($0) }) {
                    Text(fluent("mac_rewind_then_go_back")).tag(Kopuz_V1_BackBehavior.rewindThenPrev)
                    Text(fluent("mac_always_go_back")).tag(Kopuz_V1_BackBehavior.alwaysPrev)
                }
                .setting(.backBehavior)
            }
            Section(fluent("settings_group_streaming")) {
                if daemon.capabilities.streamQuality {
                    Picker(fluent("library_column_quality"), selection: preferences.binding(\.streamQuality) { .streamQuality($0) }) {
                        Text(fluent("stream_quality_low")).tag(Kopuz_V1_StreamQuality.low)
                        Text(fluent("stream_quality_normal")).tag(Kopuz_V1_StreamQuality.normal)
                        Text(fluent("stream_quality_high")).tag(Kopuz_V1_StreamQuality.high)
                    }
                    .setting(.streamQuality)
                }
                Toggle(isOn: preferences.binding(\.autoplayRadio) { .autoplayRadio($0) }) {
                    Text(fluent("mac_autoplay"))
                    Text(fluent("mac_keep_playing_similar_music_when_the_queue_ends"))
                }
                .setting(.autoplayRadio)
                if daemon.capabilities.explicitFlags {
                    Toggle(fluent("mac_skip_explicit_songs"), isOn: preferences.binding(\.skipExplicit) { .skipExplicit($0) })
                        .setting(.skipExplicit)
                }
                if daemon.capabilities.watchHistory {
                    Toggle(isOn: preferences.binding(\.pauseWatchHistory) { .pauseWatchHistory($0) }) {
                        Text(fluent("mac_pause_listening_history"))
                        Text(fluent("mac_don_t_add_what_you_play"))
                    }
                    .setting(.pauseWatchHistory)
                }
            }
        }
        .task(id: retry) {
            guard let api = daemon.api else { return }
            do {
                devices = try await api.getOutputDevices(.init()).devices
                deviceFailure = nil
            } catch {
                if !Task.isCancelled { deviceFailure = Daemon.describe(error) }
            }
        }
    }
}

private struct CrossfadeRow: View {
    private var preferences: Preferences { .shared }
    @State private var seconds: Double?

    var body: some View {
        let stored = Double(preferences.config.crossfadeSeconds)
        let shown = seconds ?? stored
        LabeledContent {
            HStack {
                Slider(value: Binding(get: { shown }, set: { seconds = $0 }), in: 0...12, step: 1) { editing in
                    guard !editing, let value = seconds else { return }
                    let whole = UInt32(value.rounded())
                    preferences.edit(.crossfadeSeconds(whole)) { $0.crossfadeSeconds = whole }
                    seconds = nil
                }
                .frame(width: 200)
                Text(shown == 0 ? fluent("crossfade_off") : "\(Int(shown)) s")
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .frame(width: 34, alignment: .trailing)
            }
        } label: {
            Text(fluent("crossfade"))
            Text(fluent("mac_overlap_the_end_of_one_song"))
        }
        .setting(.crossfadeSeconds)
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
                Picker(fluent("browser_session_use"), selection: replayGain(\.mode)) {
                    Text(fluent("replay_gain_mode_off")).tag(Kopuz_V1_ReplayGainMode.off)
                    Text(fluent("mac_track_gain")).tag(Kopuz_V1_ReplayGainMode.track)
                    Text(fluent("mac_album_gain")).tag(Kopuz_V1_ReplayGainMode.album)
                    Text(fluent("mac_album_gain_for_albums_track_gain_otherwise")).tag(Kopuz_V1_ReplayGainMode.auto)
                }
                .settingTarget("gain")
                Toggle(fluent("replay_gain_prevent_clipping"), isOn: replayGain(\.preventClipping))
                    .disabled(gain.mode == .off)
                Toggle(isOn: Binding(
                    get: { !gain.hasNormalizeLoudness || gain.normalizeLoudness },
                    set: { value in
                        var settings = gain
                        settings.normalizeLoudness = value
                        preferences.edit(.replayGain(settings)) { $0.replayGain = settings }
                    }
                )) {
                    Text(fluent("mac_normalize_streamed_music"))
                    Text(fluent("mac_level_songs_from_streaming_services_by"))
                }
                DecibelSlider(title: fluent("replay_gain_preamp"), value: gain.preampDb, range: -15...15) { value in
                    var settings = gain
                    settings.preampDb = value
                    return .replayGain(settings)
                }
                .disabled(gain.mode == .off)
                DecibelSlider(title: fluent("mac_gain_for_untagged_songs"), value: gain.fallbackGainDb, range: -15...15) { value in
                    var settings = gain
                    settings.fallbackGainDb = value
                    return .replayGain(settings)
                }
                .disabled(gain.mode == .off)
            } header: {
                Text(fluent("replay_gain"))
            } footer: {
                if let gainLock { LockNote(text: gainLock) }
            }
            .disabled(gainLock != nil)
            Section {
                Toggle(fluent("equalizer"), isOn: equalizerBinding(\.enabled)).settingTarget("equalizer")
                Picker(fluent("eq_preset"), selection: Binding(
                    get: { equalizer.preset },
                    set: { preset in
                        var settings = equalizer
                        settings.preset = preset
                        if let preamp = preset.preamp { settings.preampDb = preamp }
                        preferences.edit(.equalizer(settings)) { $0.equalizer = settings }
                    }
                )) {
                    ForEach(Kopuz_V1_EqPreset.choices, id: \.self) { preset in
                        Text(preset.title).tag(preset)
                    }
                }
                DecibelSlider(title: fluent("replay_gain_preamp"), value: equalizer.preampDb, range: -12...6) { value in
                    var settings = equalizer
                    settings.preampDb = value
                    return .equalizer(settings)
                }
                EqualizerBands(settings: equalizer)
            } header: {
                Text(fluent("equalizer"))
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(equalizer.enabled ? fluent("mac_moving_a_band_switches_the_preset_to_custom") : fluent("eq_applies_when_on"))
                        .foregroundStyle(.secondary)
                    if let equalizerLock { LockNote(text: equalizerLock) }
                }
            }
            .disabled(equalizerLock != nil)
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

/// A gain in decibels that saves when the drag ends, not on every step.
private struct DecibelSlider: View {
    let title: String
    let value: Float
    let range: ClosedRange<Float>
    let edit: (Float) -> Kopuz_V1_ConfigEdit.OneOf_Edit
    @State private var dragging: Float?
    @State private var preview: Task<Void, Never>?

    var body: some View {
        let shown = dragging ?? value
        LabeledContent(title) {
            HStack {
                Slider(value: Binding(get: { shown }, set: { dragging = ($0 * 2).rounded() / 2 }), in: range) { editing in
                    guard !editing, let final = dragging else { return }
                    preview?.cancel()
                    Preferences.shared.edit(edit(final)) { _ in }
                    dragging = nil
                }
                .frame(width: 200)
                .accessibilityLabel(title)
                .accessibilityValue(decibels(shown))
                .onChange(of: dragging) { _, value in
                    preview?.cancel()
                    guard let value, case .replayGain(let gain) = edit(value) else { return }
                    preview = Task {
                        do { try await Task.sleep(for: .milliseconds(40)) } catch { return }
                        _ = try? await Daemon.shared.api?.previewReplayGain(gain)
                    }
                }
                Text(decibels(shown))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .frame(width: 58, alignment: .trailing)
            }
        }
    }
}

func decibels(_ value: Float) -> String {
    String(format: value > 0 ? "+%.1f dB" : "%.1f dB", value)
}

/// Ten vertical band sliders. Dragging previews through the daemon so the change is heard at once;
/// releasing saves it as a custom curve.
private struct EqualizerBands: View {
    let settings: Kopuz_V1_EqualizerSettings
    @State private var dragging: [Float]?
    private static let frequencies = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"]

    var body: some View {
        let bands = dragging ?? settings.resolvedBands
        HStack(alignment: .bottom, spacing: 0) {
            ForEach(Array(Self.frequencies.enumerated()), id: \.offset) { index, frequency in
                VStack(spacing: 6) {
                    Text(String(format: "%+.0f", bands[index]))
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                    Slider(
                        value: Binding(
                            get: { bands[index] },
                            set: { value in
                                var next = dragging ?? settings.resolvedBands
                                next[index] = (value * 2).rounded() / 2
                                dragging = next
                                preview(next)
                            }
                        ),
                        in: -12...12
                    ) { editing in
                        guard !editing, let final = dragging else { return }
                        var saved = settings
                        saved.preset = .custom
                        saved.bands = final
                        Preferences.shared.edit(.equalizer(saved)) { $0.equalizer = saved }
                        dragging = nil
                    }
                    .controlSize(.small)
                    .frame(width: 120)
                    .rotationEffect(.degrees(-90))
                    .frame(width: 26, height: 120)
                    Text(frequency)
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity)
            }
        }
        .padding(.vertical, 6)
        .disabled(!settings.enabled)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(fluent("mac_equalizer_bands"))
    }

    private func preview(_ bands: [Float]) {
        var settings = settings
        settings.preset = .custom
        settings.bands = bands
        let preview = settings
        Task { _ = await Daemon.shared.perform { try await $0.previewEqualizer(preview) } }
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

    var title: String {
        switch self {
        case .bassBoost: fluent("eq_preset_bass_boost")
        case .trebleBoost: fluent("eq_preset_treble_boost")
        case .vocalBoost: fluent("eq_preset_vocal_boost")
        case .loudness: fluent("settings_group_loudness")
        case .custom: fluent("eq_preset_custom")
        default: fluent("eq_preset_flat")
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
        SettingsForm {
            Section(fluent("sources")) {
                Toggle(isOn: preferences.binding(\.preferWordSyncedLyrics) { .preferWordSyncedLyrics($0) }) {
                    Text(fluent("mac_prefer_word_by_word_lyrics"))
                    Text(fluent("mac_use_lyrics_timed_per_word_when"))
                }
                .setting(.preferWordSyncedLyrics)
                Toggle(isOn: preferences.binding(\.preferLocalLyrics) { .preferLocalLyrics($0) }) {
                    Text(fluent("mac_prefer_lyrics_in_the_music_files"))
                    Text(fluent("mac_use_embedded_and_lrc_lyrics_before"))
                }
                .setting(.preferLocalLyrics)
                Toggle(isOn: preferences.binding(\.romanizeLyrics) { .romanizeLyrics($0) }) {
                    Text(fluent("romanize_lyrics"))
                    Text(fluent("mac_show_a_latin_script_reading_under"))
                }
                .setting(.romanizeLyrics)
            }
            Section(fluent("mac_display")) {
                Toggle(fluent("mac_blur_inactive_lines"), isOn: preferences.binding(\.lyricsDepthBlur) { .lyricsDepthBlur($0) })
                    .setting(.lyricsDepthBlur)
                Stepper(fluent("mac_blur_strength_arg1", ["v1": "\(config.lyricsDepthBlurStrength)"]),
                        value: preferences.binding(\.lyricsDepthBlurStrength) { .lyricsDepthBlurStrength($0) },
                        in: 10...200, step: 10)
                    .disabled(!config.lyricsDepthBlur)
                    .setting(.lyricsDepthBlurStrength)
            }
            Section(fluent("mac_timing")) {
                let state = Daemon.shared.state
                let latency = state.hasOutputLatencyMs ? Int(state.outputLatencyMs) : 0
                Toggle(isOn: preferences.binding(\.lyricsOffsetAuto) { .lyricsOffsetAuto($0) }) {
                    Text(fluent("mac_adjust_timing_automatically"))
                    Text(fluent("mac_compensate_for_the_measured_output_delay", ["v1": "\(latency)"]))
                }
                .setting(.lyricsOffsetAuto)
                let offset = config.lyricsOffsetAuto ? latency : Int(config.lyricsOffsetMs)
                LabeledContent(fluent("mac_offset")) {
                    Slider(value: Binding(get: { Double(offset) }, set: { value in
                        preferences.edit(.lyricsOffsetMs(Int32(value))) { $0.lyricsOffsetMs = Int32(value) }
                    }), in: -1000...1000, step: 50)
                    .accessibilityLabel(Strings.label("lyrics_offset", "Lyrics Offset"))
                    .accessibilityValue(Text("\(offset) ms"))
                    Text("\(offset) ms").monospacedDigit().frame(width: 72, alignment: .trailing)
                }
                .disabled(config.lyricsOffsetAuto)
                .setting(.lyricsOffsetMs)
            }
        }
    }
}

private struct AdvancedSettings: View {
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }
    @State private var listen = ""
    @State private var hub = ""
    @State private var status: Kopuz_V1_DaemonStatus?

    var body: some View {
        let config = preferences.config
        SettingsForm {
            RadioRegistries()
            Section {
                LabeledContent(fluent("mac_address")) {
                    TextField(fluent("mac_address"), text: $listen, prompt: Text(fluent("mac_off")))
                        .labelsHidden()
                        .frame(width: 220)
                        .onSubmit { preferences.edit(.listenAddress(listen)) { $0.listenAddress = listen } }
                }
                .setting(.listenAddress)
            } header: {
                Text(fluent("mac_remote_access"))
            } footer: {
                Text(fluent("mac_let_other_devices_reach_this_mac"))
                    .foregroundStyle(.secondary)
            }
            Section("Kopuz Hub") {
                LabeledContent(fluent("server")) {
                    TextField(fluent("server"), text: $hub, prompt: Text("https://public-sync.kopuz.moe"))
                        .labelsHidden()
                        .frame(width: 260)
                        .onSubmit { preferences.edit(.hubURL(hub)) { $0.hubURL = hub } }
                }
                .setting(.hubURL)
                HubControls()
            }
            Section(fluent("mac_diagnostics")) {
                Toggle(isOn: preferences.binding(\.tracingEnabled) { .tracingEnabled($0) }) {
                    Text(fluent("mac_detailed_logging"))
                    Text(Strings.label("mac_write_a_trace_of_what_the", "Write a trace of what the music service does for bug reports."))
                }
                .setting(.tracingEnabled)
                LogActions(version: status?.version ?? "").settingTarget("logs")
                if let status {
                    LabeledContent(fluent("track_version"), value: status.version)
                    LabeledContent(fluent("daemon_uptime"), value: Duration.seconds(Int64(status.uptimeSecs)).formatted(.units(allowed: [.days, .hours, .minutes], width: .wide, maximumUnitCount: 2).locale(Strings.locale)))
                }
                LabeledContent(fluent("mac_socket")) {
                    Text(Daemon.socketPath)
                        .textSelection(.enabled)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                }
            }
        }
        .task(id: preferences.view?.revision) {
            listen = config.listenAddress
            hub = config.hasHubURL ? config.hubURL : ""
            status = await daemon.perform { try await $0.getStatus(.init()) }
        }
    }
}

enum LogReport {
    static var directory: URL { URL.cachesDirectory.appending(path: "kopuz/logs") }
    static var revision: String {
        guard let revision = Bundle.main.object(forInfoDictionaryKey: "KopuzRevision") as? String else { return "" }
        return " (\(revision))"
    }

    @MainActor static func copy(_ version: String, to pasteboard: NSPasteboard) -> Bool {
        pasteboard.clearContents()
        return pasteboard.setString(summary(version), forType: .string)
    }

    static func summary(_ version: String) -> String {
        "Kopuz \(version)\(revision)\nSwiftUI · \(ProcessInfo.processInfo.operatingSystemVersionString)"
    }

    static func export(from folder: URL, to url: URL, version: String) async throws {
        var report = Data((summary(version) + "\n").utf8)
        let files = try FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
        let crash = files.filter { $0.lastPathComponent.hasPrefix("crash-") && $0.pathExtension == "log" }
            .max { $0.lastPathComponent < $1.lastPathComponent }
        let logs = ["app-latest.log", "daemon-latest.log"].map { folder.appending(path: $0) } + [crash].compactMap { $0 }
        var found = false
        for log in logs where FileManager.default.fileExists(atPath: log.path) {
            found = true
            report.append(Data("\n=== \(log.lastPathComponent) ===\n".utf8))
            report.append(try Data(contentsOf: log))
        }
        guard found else { throw CocoaError(.fileReadNoSuchFile) }
        try report.write(to: url, options: .atomic)
    }
}

private struct LogActions: View {
    let version: String
    @State private var message: String?

    var body: some View {
        LabeledContent {
            Button(fluent("open_logs_folder")) {
                if !NSWorkspace.shared.open(LogReport.directory) { message = fluent("mac_the_log_folder_is_unavailable") }
            }
            Button(fluent("export_logs") + "…") {
                let panel = NSSavePanel()
                panel.nameFieldStringValue = "kopuz-logs.txt"
                panel.allowedContentTypes = [.plainText]
                panel.begin { response in
                    guard response == .OK, let url = panel.url else { return }
                    Task {
                        do {
                            try await LogReport.export(from: LogReport.directory, to: url, version: version)
                            message = fluent("mac_logs_exported")
                            Daemon.shared.raise(.init(level: .info, text: fluent("mac_logs_exported")))
                        } catch { message = error.localizedDescription }
                    }
                }
            }
        } label: {
            Text(fluent("logs"))
            if let message { Text(message).foregroundStyle(.secondary) }
        }
    }
}
