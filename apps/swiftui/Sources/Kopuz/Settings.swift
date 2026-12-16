import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

/// The daemon's settings as it last reported them, and the one way to change them: a typed
/// edit, applied here at once and then replaced by what the daemon says it stored.
@MainActor
@Observable
final class Preferences {
    static let shared = Preferences()

    private(set) var view: Kopuz_V1_ConfigView? {
        didSet {
            if oldValue?.config.language != view?.config.language { Strings.useLanguage(config.language) }
        }
    }
    private(set) var error: String?
    private(set) var saved: [Kopuz_V1_SettingKey: Date] = [:]
    private var daemon: Daemon { .shared }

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
        case .managedFile(let path): String(localized: "Set in \(path), which Kopuz can't write")
        case .dropIn(let path): String(localized: "Set by the drop-in \(path)")
        case .envVar(let name): String(localized: "Set by the \(name) environment variable")
        case nil: String(localized: "Locked")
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
                    daemon.raise(.init(level: .warning, text: String(localized: "That setting is locked by a settings file.")))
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
                    Label("Settings Unavailable", systemImage: "bolt.horizontal.circle")
                } description: {
                    Text(preferences.error ?? String(localized: "Settings appear once Kopuz connects to the music service."))
                } actions: {
                    Button("Retry") {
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
                    .safeAreaInset(edge: .top, spacing: 0) {
                        VStack(alignment: .leading, spacing: 8) {
                            HStack {
                                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                                TextField("Search Settings", text: $selection.query).textFieldStyle(.plain)
                                if !selection.query.isEmpty {
                                    Button("Clear Search", systemImage: "xmark.circle.fill") { selection.query = "" }
                                        .buttonStyle(.plain).labelStyle(.iconOnly).foregroundStyle(.secondary)
                                }
                            }
                            .padding(7).background(.quaternary.opacity(0.6), in: .rect(cornerRadius: 8))
                            if let locks = preferences.view?.locks, !locks.isEmpty {
                                ManagedSettings(locks: locks)
                            }
                        }
                        .padding(.horizontal, 20).padding(.vertical, 10)
                        .background(.windowBackground)
                    }
            }
        }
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
            Tab("Sound", systemImage: "slider.vertical.3", value: "sound") { SoundSettings() }
            Tab(fluent("lyrics"), systemImage: "quote.bubble", value: "lyrics") { LyricsSettings() }
            Tab(fluent("sources"), systemImage: "music.note.house", value: "sources") { SourcesSettings() }
            Tab(fluent("source_account"), systemImage: "person.crop.circle", value: "account") { AccountSettings() }
            Tab("Integrations", systemImage: "link", value: "integrations") { IntegrationsSettings() }
            Tab(fluent("plugins"), systemImage: "puzzlepiece.extension", value: "plugins") { PluginsSettings() }
            Tab("Shortcuts", systemImage: "keyboard", value: "shortcuts") { ShortcutsSettings() }
            Tab("Advanced", systemImage: "wrench.and.screwdriver", value: "advanced") { AdvancedSettings() }
        }
        .frame(width: 820)

    }
}

@available(macOS 26.0, *)
private struct SettingsGlassButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundStyle(configuration.role == .destructive ? Color.red : Color.primary)
            .padding(.horizontal, 14)
            .frame(minHeight: 32)
            .contentShape(.capsule)
            .glassEffect(.regular.interactive(enabled), in: .capsule)
            .opacity(enabled ? 1 : 0.5)
    }
}

struct GroupedSettingsForm<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        Form {
            if #available(macOS 26.0, *) {
                content.buttonStyle(SettingsGlassButtonStyle())
            } else {
                content
            }
        }
        .formStyle(.grouped)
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
                Label("Saved", systemImage: "checkmark.circle.fill").font(.caption).foregroundStyle(.green)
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
    @WindowSetting("library.compact") private var compact = false
    @State private var artwork = false
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }

    var body: some View {
        SettingsForm {
            SidebarSettings()
            PlayerBarSettings()
            NowPlayingSettings()
            HomeSettings()
            NotificationSettings()
            PaletteSettings()
            Section("Updates") {
                Toggle("Check for updates automatically", isOn: preferences.binding(\.autoCheckUpdates) { .autoCheckUpdates($0) })
                    .setting(.autoCheckUpdates)
                UpdateRow().settingTarget("version")
            }
            Section {
                GridOptions(list: Binding(get: { list }, set: { value in
                    for facet in ["albums", "artists", "playlists"] { UserDefaults.standard.set(value, forKey: "\(facet).list") }
                }), size: Binding(get: { size }, set: { value in
                    for facet in ["albums", "artists", "playlists"] { UserDefaults.standard.set(value, forKey: "\(facet).tile") }
                }))
                .settingTarget("grid")
                Picker("Song Density", selection: $compact) {
                    Text("Comfortable").tag(false)
                    Text("Compact").tag(true)
                }
                .settingTarget("density")
                Toggle("Show artwork in lists", isOn: preferences.binding(\.showRowImages) { .showRowImages($0) })
                    .setting(.showRowImages)
                Toggle("Fetch missing artwork automatically", isOn: preferences.binding(\.autoFetchCovers) { .autoFetchCovers($0) })
                    .setting(.autoFetchCovers)
                Button("Artwork Settings…") { artwork = true }
                    .sheet(isPresented: $artwork) { ServiceOptionsSheet(kind: .artwork) }
                if daemon.capabilities.sync || daemon.capabilities.scanFolders {
                    let current = preferences.config.syncIntervalMinutes
                    Picker(daemon.capabilities.sync ? "Sync with the server" : "Rescan folders", selection: preferences.binding(\.syncIntervalMinutes) { .syncIntervalMinutes($0) }) {
                        Text("Never").tag(UInt32(0))
                        Text("Every 15 minutes").tag(UInt32(15))
                        Text("Every 30 minutes").tag(UInt32(30))
                        Text("Every hour").tag(UInt32(60))
                        Text("Every 6 hours").tag(UInt32(360))
                        Text("Every 12 hours").tag(UInt32(720))
                        Text("Every day").tag(UInt32(1440))
                        Text("Every week").tag(UInt32(10080))
                        if ![0, 15, 30, 60, 360, 720, 1440, 10080].contains(current) {
                            Text("Every \(current) minutes").tag(current)
                        }
                    }
                    .setting(.syncIntervalMinutes)
                }
                LabeledContent("Library") {
                    HStack {
                        if daemon.capabilities.scanFolders {
                            Button("Rescan") { daemon.startJob(.scan) }
                        }
                        if daemon.capabilities.sync {
                            Button("Sync Now") { daemon.startJob(.librarySync) }
                        }
                    }
                    .disabled(daemon.jobs.values.contains { $0.kind == .scan || $0.kind == .librarySync })
                }
            } header: {
                Text("Library")
            } footer: {
                ForEach(daemon.runningJobs, id: \.id) { job in
                    JobProgressView(job: job)
                }
            }
            Section {
                Toggle("Work offline", isOn: Binding(
                    get: { daemon.network.offlineMode == .requested },
                    set: { daemon.setOffline($0) }
                )).settingTarget("offline")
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
                Toggle("Reduce animations", isOn: preferences.binding(\.reduceAnimations) { .reduceAnimations($0) })
                    .setting(.reduceAnimations)
            }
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
                Text("Keep recently played songs offline")
                Text("Streamed songs stay on this Mac so they play without a connection.")
            }
            .setting(.offlineCacheEnabled)
            Picker("Use up to", selection: Binding(
                get: { config.offlineCacheMaxBytes },
                set: { value in preferences.edit(.offlineCacheMaxBytes(value)) { $0.offlineCacheMaxBytes = value } }
            )) {
                ForEach([1, 2, 5, 10, 20, 50] as [UInt64], id: \.self) { gigabytes in
                    Text(ByteCountFormatter.string(fromByteCount: Int64(gigabytes << 30), countStyle: .file))
                        .tag(gigabytes << 30)
                }
                if ![1, 2, 5, 10, 20, 50].map({ UInt64($0) << 30 }).contains(config.offlineCacheMaxBytes) {
                    Text(ByteCountFormatter.string(fromByteCount: Int64(config.offlineCacheMaxBytes), countStyle: .file))
                        .tag(config.offlineCacheMaxBytes)
                }
            }
            .setting(.offlineCacheMaxBytes)
            Picker("Quality", selection: preferences.binding(\.offlineQuality) { .offlineQuality($0) }) {
                Text("128 kbps").tag(Kopuz_V1_OfflineQuality.kbps128)
                Text("160 kbps").tag(Kopuz_V1_OfflineQuality.kbps160)
                Text("192 kbps").tag(Kopuz_V1_OfflineQuality.kbps192)
                Text("256 kbps").tag(Kopuz_V1_OfflineQuality.kbps256)
                Text("320 kbps").tag(Kopuz_V1_OfflineQuality.kbps320)
                Text("Original").tag(Kopuz_V1_OfflineQuality.original)
            }
            .setting(.offlineQuality)
            if let status {
                LabeledContent {
                    Button("Clear Cache…") { confirmClear = true }
                        .disabled(status.tracks == 0)
                        .confirmationDialog("Clear cached songs?", isPresented: $confirmClear) {
                            Button("Clear Cache", role: .destructive) {
                                Task {
                                    _ = await daemon.perform { try await $0.clearOfflineCache(.init()) }
                                    await load()
                                }
                            }
                        } message: { Text("Songs you downloaded will stay on this Mac.") }
                } label: {
                    Text("In use")
                    Text("\(counted(status.tracks, "song")), \(ByteCountFormatter.string(fromByteCount: Int64(status.usedBytes), countStyle: .file)) of \(ByteCountFormatter.string(fromByteCount: Int64(config.offlineCacheMaxBytes), countStyle: .file))")
                }
            }
        } header: {
            Text("Offline")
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
                Text("Stopping…").font(.caption).foregroundStyle(.secondary)
            } else {
                Button("Stop", systemImage: "xmark.circle.fill") { daemon.cancelJob(job.id) }
                    .labelStyle(.iconOnly).buttonStyle(.borderless)
                    .accessibilityLabel("Stop \(job.kind.title)").help("Stop")
            }
        }
    }

    @ViewBuilder private var progress: some View {
        if job.hasTotal, job.total > 0 {
            ProgressView(value: Double(min(job.current, job.total)), total: Double(job.total)) {
                Text(job.kind.title)
            } currentValueLabel: {
                Text(job.hasMessage ? job.message : "\(job.current) of \(job.total)")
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
                Button("Copy Version", systemImage: "doc.on.doc") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(LogReport.summary(version), forType: .string)
                    daemon.raise(.init(level: .info, text: String(localized: "Version copied")))
                }
                .labelStyle(.iconOnly)
                .help("Copy Version Information")
                switch daemon.update?.state {
                case .available(let update) where update.installable:
                    Button("Install \(update.version)") { daemon.installUpdate() }
                case .available(let update):
                    Link("Get \(update.version)", destination: URL(string: update.releaseURL) ?? URL(string: "https://github.com/Kopuz-org/kopuz/releases")!)
                case .downloading(let download):
                    ProgressView(value: Double(download.done), total: Double(max(download.total, download.done, 1)))
                        .frame(width: 120)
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
    @State private var deviceFailure: String?
    @State private var retry = 0

    var body: some View {
        let config = preferences.config
        SettingsForm {
            Section("Output") {
                VolumeStep()
                Picker("Output device", selection: preferences.outputDeviceBinding) {
                    Text("System Default").tag("")
                    Divider()
                    ForEach(devices, id: \.id) { device in
                        Text(device.name).tag(device.id)
                    }
                    if config.hasOutputDevice, !config.outputDevice.isEmpty,
                       !devices.contains(where: { $0.id == config.outputDevice }) {
                        Text("\(config.outputDevice) (Unavailable)").tag(config.outputDevice)
                    }
                }
                .setting(.outputDevice)
                if let deviceFailure {
                    HStack {
                        Text(deviceFailure).font(.callout).foregroundStyle(.secondary)
                        Button("Retry") { retry += 1 }
                    }
                }
                Toggle(isOn: preferences.binding(\.exclusiveOutput) { .exclusiveOutput($0) }) {
                    Text("Exclusive access")
                    Text("Take the device for Kopuz alone, so nothing else mixes into the signal.")
                }
                .setting(.exclusiveOutput)
                Picker("Sample rate", selection: preferences.binding(\.sampleRateMode) { .sampleRateMode($0) }) {
                    Text("Follow the system").tag(Kopuz_V1_SampleRateMode.system)
                    Text("Match each track").tag(Kopuz_V1_SampleRateMode.source)
                }
                .setting(.sampleRateMode)
                Picker("When the output device changes", selection: preferences.binding(\.deviceChangeBehavior) { .deviceChangeBehavior($0) }) {
                    Text("Keep playing").tag(Kopuz_V1_DeviceChangeBehavior.resume)
                    Text("Pause").tag(Kopuz_V1_DeviceChangeBehavior.pause)
                }
                .setting(.deviceChangeBehavior)
                Picker("Channels", selection: preferences.binding(\.channelMode) { .channelMode($0) }) {
                    Text("Stereo").tag(Kopuz_V1_ChannelMode.stereo)
                    Text("Mono").tag(Kopuz_V1_ChannelMode.mono)
                    Text("Left only").tag(Kopuz_V1_ChannelMode.leftOnly)
                    Text("Right only").tag(Kopuz_V1_ChannelMode.rightOnly)
                    Text("Swap left and right").tag(Kopuz_V1_ChannelMode.swapLeftRight)
                }
                .setting(.channelMode)
            }
            Section("Transitions") {
                CrossfadeRow()
                Toggle(isOn: Binding(
                    get: { config.smartCrossfade },
                    set: { value in preferences.edit(.smartCrossfade(value)) { $0.smartCrossfade = value } }
                )) {
                    Text("Smart crossfade")
                    Text("Skip the fade inside an album and over silence.")
                }
                .setting(.smartCrossfade)
                .disabled(config.crossfadeSeconds == 0)
                Picker("Previous button", selection: preferences.binding(\.backBehavior) { .backBehavior($0) }) {
                    Text("Rewind, then go back").tag(Kopuz_V1_BackBehavior.rewindThenPrev)
                    Text("Always go back").tag(Kopuz_V1_BackBehavior.alwaysPrev)
                }
                .setting(.backBehavior)
            }
            Section("Streaming") {
                if daemon.capabilities.streamQuality {
                    Picker("Quality", selection: preferences.binding(\.streamQuality) { .streamQuality($0) }) {
                        Text("Low").tag(Kopuz_V1_StreamQuality.low)
                        Text("Normal").tag(Kopuz_V1_StreamQuality.normal)
                        Text("High").tag(Kopuz_V1_StreamQuality.high)
                    }
                    .setting(.streamQuality)
                }
                Toggle(isOn: preferences.binding(\.autoplayRadio) { .autoplayRadio($0) }) {
                    Text("Autoplay")
                    Text("Keep playing similar music when the queue ends.")
                }
                .setting(.autoplayRadio)
                if daemon.capabilities.explicitFlags {
                    Toggle("Skip explicit songs", isOn: preferences.binding(\.skipExplicit) { .skipExplicit($0) })
                        .setting(.skipExplicit)
                }
                if daemon.capabilities.watchHistory {
                    Toggle(isOn: preferences.binding(\.pauseWatchHistory) { .pauseWatchHistory($0) }) {
                        Text("Pause listening history")
                        Text("Don't add what you play to your history on the service.")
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
                Text(shown == 0 ? "Off" : "\(Int(shown)) s")
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .frame(width: 34, alignment: .trailing)
            }
        } label: {
            Text("Crossfade")
            Text("Overlap the end of one song with the start of the next.")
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
                Picker("Use", selection: replayGain(\.mode)) {
                    Text("Off").tag(Kopuz_V1_ReplayGainMode.off)
                    Text("Track gain").tag(Kopuz_V1_ReplayGainMode.track)
                    Text("Album gain").tag(Kopuz_V1_ReplayGainMode.album)
                    Text("Album gain for albums, track gain otherwise").tag(Kopuz_V1_ReplayGainMode.auto)
                }
                .settingTarget("gain")
                Toggle("Prevent clipping", isOn: replayGain(\.preventClipping))
                    .disabled(gain.mode == .off)
                Toggle(isOn: Binding(
                    get: { !gain.hasNormalizeLoudness || gain.normalizeLoudness },
                    set: { value in
                        var settings = gain
                        settings.normalizeLoudness = value
                        preferences.edit(.replayGain(settings)) { $0.replayGain = settings }
                    }
                )) {
                    Text("Normalize streamed music")
                    Text("Level songs from streaming services by their loudness, even without tags.")
                }
                DecibelSlider(title: "Pre-amp", value: gain.preampDb, range: -15...15) { value in
                    var settings = gain
                    settings.preampDb = value
                    return .replayGain(settings)
                }
                .disabled(gain.mode == .off)
                DecibelSlider(title: "Gain for untagged songs", value: gain.fallbackGainDb, range: -15...15) { value in
                    var settings = gain
                    settings.fallbackGainDb = value
                    return .replayGain(settings)
                }
                .disabled(gain.mode == .off)
            } header: {
                Text("Volume normalization")
            } footer: {
                if let gainLock { LockNote(text: gainLock) }
            }
            .disabled(gainLock != nil)
            Section {
                Toggle("Equalizer", isOn: equalizerBinding(\.enabled)).settingTarget("equalizer")
                Picker("Preset", selection: Binding(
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
                DecibelSlider(title: "Pre-amp", value: equalizer.preampDb, range: -12...6) { value in
                    var settings = equalizer
                    settings.preampDb = value
                    return .equalizer(settings)
                }
                EqualizerBands(settings: equalizer)
            } header: {
                Text("Equalizer")
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(equalizer.enabled ? "Moving a band switches the preset to Custom." : "Turn the equalizer on to hear these changes.")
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
    let title: LocalizedStringKey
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
        .accessibilityLabel("Equalizer bands")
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
        SettingsForm {
            Section("Sources") {
                Toggle(isOn: preferences.binding(\.preferWordSyncedLyrics) { .preferWordSyncedLyrics($0) }) {
                    Text("Prefer word-by-word lyrics")
                    Text("Use lyrics timed per word when a provider has them.")
                }
                .setting(.preferWordSyncedLyrics)
                Toggle(isOn: preferences.binding(\.preferLocalLyrics) { .preferLocalLyrics($0) }) {
                    Text("Prefer lyrics in the music files")
                    Text("Use embedded and .lrc lyrics before looking online.")
                }
                .setting(.preferLocalLyrics)
                Toggle(isOn: preferences.binding(\.romanizeLyrics) { .romanizeLyrics($0) }) {
                    Text("Romanize lyrics")
                    Text("Show a Latin-script reading under Japanese, Korean, Chinese and Cyrillic lines.")
                }
                .setting(.romanizeLyrics)
            }
            Section("Display") {
                Toggle("Blur inactive lines", isOn: preferences.binding(\.lyricsDepthBlur) { .lyricsDepthBlur($0) })
                    .setting(.lyricsDepthBlur)
                Stepper("Blur strength: \(config.lyricsDepthBlurStrength)%",
                        value: preferences.binding(\.lyricsDepthBlurStrength) { .lyricsDepthBlurStrength($0) },
                        in: 10...200, step: 10)
                    .disabled(!config.lyricsDepthBlur)
                    .setting(.lyricsDepthBlurStrength)
            }
            Section("Timing") {
                let state = Daemon.shared.state
                let latency = state.hasOutputLatencyMs ? Int(state.outputLatencyMs) : 0
                Toggle(isOn: preferences.binding(\.lyricsOffsetAuto) { .lyricsOffsetAuto($0) }) {
                    Text("Adjust timing automatically")
                    Text("Compensate for the measured output delay of \(latency) ms.")
                }
                .setting(.lyricsOffsetAuto)
                let offset = config.lyricsOffsetAuto ? latency : Int(config.lyricsOffsetMs)
                LabeledContent("Offset") {
                    Slider(value: Binding(get: { Double(offset) }, set: { value in
                        preferences.edit(.lyricsOffsetMs(Int32(value))) { $0.lyricsOffsetMs = Int32(value) }
                    }), in: -1000...1000, step: 50)
                    .accessibilityLabel("Lyrics Offset")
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
                LabeledContent("Address") {
                    TextField("Address", text: $listen, prompt: Text("Off"))
                        .labelsHidden()
                        .frame(width: 220)
                        .onSubmit { preferences.edit(.listenAddress(listen)) { $0.listenAddress = listen } }
                }
                .setting(.listenAddress)
            } header: {
                Text("Remote access")
            } footer: {
                Text("Let other devices reach this Mac's Kopuz at an address like 0.0.0.0:7878. Leave it empty to keep Kopuz on this Mac only.")
                    .foregroundStyle(.secondary)
            }
            Section("Kopuz Hub") {
                LabeledContent("Server") {
                    TextField("Server", text: $hub, prompt: Text("https://public-sync.kopuz.moe"))
                        .labelsHidden()
                        .frame(width: 260)
                        .onSubmit { preferences.edit(.hubURL(hub)) { $0.hubURL = hub } }
                }
                .setting(.hubURL)
                HubControls()
            }
            Section("Diagnostics") {
                Toggle(isOn: preferences.binding(\.tracingEnabled) { .tracingEnabled($0) }) {
                    Text("Detailed logging")
                    Text("Write a trace of what the music service does, for bug reports.")
                }
                .setting(.tracingEnabled)
                LogActions(version: status?.version ?? "").settingTarget("logs")
                if let status {
                    LabeledContent("Version", value: status.version)
                    LabeledContent("Running for", value: Duration.seconds(Int64(status.uptimeSecs)).formatted(.units(allowed: [.days, .hours, .minutes], width: .wide, maximumUnitCount: 2)))
                }
                LabeledContent("Socket") {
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
            Button("Open Logs Folder") {
                if !NSWorkspace.shared.open(LogReport.directory) { message = String(localized: "The log folder is unavailable.") }
            }
            Button("Export Logs…") {
                let panel = NSSavePanel()
                panel.nameFieldStringValue = "kopuz-logs.txt"
                panel.allowedContentTypes = [.plainText]
                panel.begin { response in
                    guard response == .OK, let url = panel.url else { return }
                    Task {
                        do {
                            try await LogReport.export(from: LogReport.directory, to: url, version: version)
                            message = String(localized: "Logs exported")
                            Daemon.shared.raise(.init(level: .info, text: String(localized: "Logs exported")))
                        } catch { message = error.localizedDescription }
                    }
                }
            }
        } label: {
            Text("Logs")
            if let message { Text(message).foregroundStyle(.secondary) }
        }
    }
}
