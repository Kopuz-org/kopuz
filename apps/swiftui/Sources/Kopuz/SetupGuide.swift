import KopuzProto
import SwiftUI

@MainActor @Observable
final class Setup {
    static let shared = Setup()
    private(set) var run: UUID?
    private(set) var firstRun = false
    private(set) var saving = false
    private(set) var error: String?
    private var revision = 0

    static func complete(_ prefs: [Kopuz_V1_FrontendPref]) -> Bool {
        prefs.first { $0.key == "setup_complete" }?.value.trimmingCharacters(in: .whitespacesAndNewlines) == "true"
    }

    func read() async {
        let version = revision
        guard let api = Daemon.shared.api,
              let list = try? await api.getFrontendPrefs(.with { $0.frontend = Pins.frontend }),
              !Task.isCancelled, version == revision, !saving else { return }
        if Self.complete(list.prefs) { run = nil }
        else if run == nil {
            firstRun = !list.prefs.contains { $0.key == "setup_complete" }
            run = UUID()
        }
    }

    func write(complete: Bool) async -> Bool {
        guard !saving, let api = Daemon.shared.api else { return false }
        revision += 1
        saving = true
        error = nil
        defer { saving = false }
        do {
            _ = try await api.setFrontendPrefs(.with {
                $0.frontend = Pins.frontend
                $0.entries = [.with { $0.key = "setup_complete"; $0.value = String(complete) }]
            })
            firstRun = false
            run = complete ? nil : UUID()
            return true
        } catch {
            self.error = Daemon.describe(error)
            Daemon.shared.raise(.init(level: .error, text: Daemon.describe(error)))
            return false
        }
    }
}

struct RunSetupButton: View {
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        LabeledContent("Setup") {
            Button("Run Setup Again…") {
                Task {
                    if await Setup.shared.write(complete: false) {
                        dismiss()
                        PlayerWindow.showLibrary(openWindow)
                    }
                }
            }
            .disabled(Setup.shared.saving)
        }
    }
}

struct SetupGate: ViewModifier {
    func body(content: Content) -> some View {
        let daemon = Daemon.shared
        Group {
            if let run = Setup.shared.run, daemon.connected {
                SetupGuide().id(run)
                    .modifier(AppAppearance())
                    .background(LibraryWindowReader())
                    .overlay(alignment: .top) {
                        if let notice = daemon.notices.visible.last {
                            NoticeToast(notice: notice).padding()
                        }
                    }
            } else {
                content
            }
        }
        .task(id: daemon.connected) {
            if daemon.connected { await Setup.shared.read() }
        }
    }
}

enum SetupStep: Int, CaseIterable {
    case language, music, appearance, playback, services, privacy, ready

    var title: String {
        switch self {
        case .language: "Language"
        case .music: "Music"
        case .appearance: "Appearance"
        case .playback: "Playback"
        case .services: "Services"
        case .privacy: "Privacy"
        case .ready: "Ready"
        }
    }

    static func hasMusic(_ source: Source?, tracks: UInt32) -> Bool {
        guard let source, source.authenticated || source.anonymous, tracks > 0 else { return false }
        guard source.capabilities.scanFolders else { return true }
        return source.settings.contains { field in
            guard field.kind.tag == .directories,
                  let paths = try? JSONDecoder().decode([String].self, from: Data(field.value.utf8)) else { return false }
            return !paths.isEmpty
        }
    }

    static func fraction(_ jobs: [Kopuz_V1_JobProgress]) -> Double? {
        guard !jobs.isEmpty, jobs.allSatisfy({ $0.hasCurrent && $0.total > 0 }) else { return nil }
        return jobs.reduce(0.0) { $0 + Double(min($1.current, $1.total)) / Double($1.total) } / Double(jobs.count)
    }
}

private struct SetupGuide: View {
    private var daemon: Daemon { .shared }
    private var setup: Setup { .shared }
    private var prefs: Preferences { .shared }
    @Environment(\.accessibilityReduceMotion) private var reduced
    @State private var step = SetupStep.language
    @State private var service: Kopuz_V1_ServiceInfo?
    @State private var form: Kopuz_V1_ServiceInfo?
    @State private var draft: Kopuz_V1_SourceDraft?
    @State private var previous: String?
    @State private var originalIDs = Set<String>()
    @State private var added: String?
    @State private var login: Source?
    @State private var slow = false
    @State private var scanning = false
    @State private var filling = false
    @State private var busy = false
    @State private var failure: String?
    @State private var summary: String?
    @State private var tracks: UInt32 = 0
    @State private var jobIDs = Set<String>()
    @State private var pass = 0
    @FocusState private var nextFocused: Bool
    @AccessibilityFocusState private var headingFocused: Bool

    private var selected: Source? { daemon.sources.first { $0.id == added } }
    private var jobs: [Kopuz_V1_JobProgress] {
        daemon.runningJobs.filter { jobIDs.contains($0.id) }
    }
    private var canContinue: Bool {
        guard step == .music else { return true }
        if added != nil { return scanning }
        return SetupStep.hasMusic(daemon.activeSource, tracks: tracks)
    }

    var body: some View {
        HStack(spacing: 40) {
            VStack(alignment: .leading, spacing: 22) {
                ForEach(SetupStep.allCases.dropLast(), id: \.self) { item in
                    Label {
                        Text(item.title).fontWeight(step == item ? .semibold : .regular)
                    } icon: {
                        Image(systemName: item.rawValue < step.rawValue ? "checkmark.circle.fill" : "\(item.rawValue + 1).circle")
                            .font(.title2)
                    }
                    .foregroundStyle(item == step ? Color.accentColor : Color.secondary)
                    .accessibilityLabel("Step \(item.rawValue + 1) of 6, \(item.title)")
                    .accessibilityAddTraits(step == item ? .isSelected : [])
                }
            }
            .frame(width: 156, alignment: .leading)
            VStack(alignment: .leading, spacing: 16) {
                Text(step == .language ? "Welcome to Kopuz" : step.title)
                    .font(.largeTitle.bold())
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityFocused($headingFocused)
                page
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .id(step)
                    .transition(.opacity)
                if let error = setup.error ?? failure {
                    Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.secondary)
                        .lineLimit(3).help(error)
                }
                HStack(spacing: 12) {
                    if step != .language { Button("Back", action: back).glassButton() }
                    if step != .ready { Button("Skip Setup") { finish(skip: true) }.buttonStyle(.link) }
                    Spacer()
                    if canContinue {
                        Button(step == .ready ? "Start Listening" : "Continue", action: advance)
                            .keyboardShortcut(.defaultAction)
                            .glassButton(prominent: true)
                            .focused($nextFocused)
                    }
                }
                .controlSize(.large)
                .disabled(busy || setup.saving)
            }
        }
        .padding(36)
        .frame(maxWidth: 950, maxHeight: 710)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .sheet(item: $form) { service in
            AddSourceSheet(initialService: service, restoredDraft: draft, remember: { value in
                var saved = value
                saved.secrets = []
                draft = saved
            }) { id in
                added = id
                pass += 1
            }
        }
        .sheet(item: $login) { SourceSignIn(source: $0) }
        .task {
            await prefs.load()
            await counts()
            let config = prefs.config
            if setup.firstRun, prefs.view != nil, !config.coverArtBackground, config.coverArtBlur == 0,
               config.coverArtDarkening == 60, config.customBackgroundPath.isEmpty,
               prefs.lock(.coverArtBackground) == nil, prefs.lock(.coverArtBlur) == nil {
                prefs.editAll([.coverArtBackground(true), .coverArtBlur(40)])
            }
        }
        .task(id: pass) {
            guard let added else { return }
            slow = false
            await connect(added)
        }
        .task(id: added) {
            guard added != nil else { return }
            do { try await Task.sleep(for: .seconds(8)) } catch { return }
            slow = true
        }
        .onChange(of: selected) { _, source in
            if let source, source.active, source.state == .online, source.authenticated || source.anonymous,
               !scanning, !busy { pass += 1 }
        }
        .onChange(of: step, initial: true) {
            headingFocused = true
            nextFocused = step != .music && step != .language
        }
        .animation(reduced || prefs.config.reduceAnimations ? nil : .easeInOut(duration: 0.18), value: step)
    }

    @ViewBuilder private var page: some View {
        switch step {
        case .language:
            VStack(alignment: .leading, spacing: 20) {
                Text("Choose your language, add music and set up playback. You can change these options later in Settings.")
                    .font(.title3).fixedSize(horizontal: false, vertical: true)
                Picker(fluent("language"), selection: prefs.binding(\.language) { .language($0) }) {
                    Text("Automatic").tag("auto")
                    ForEach(Strings.languages.keys.sorted(), id: \.self) { code in
                        Text(Strings.languages[code] ?? code).tag(code)
                    }
                }.setting(.language)
                Label("If you already use Kopuz on this Mac, your library is here.", systemImage: "music.note.house")
                    .foregroundStyle(.secondary)
            }
        case .music:
            if let added {
                if scanning { result }
                else { connection(added) }
            } else {
                SourcePicker { chosen in
                    previous = daemon.activeSource?.id
                    originalIDs = Set(daemon.sources.map(\.id))
                    service = chosen
                    draft = nil
                    form = chosen
                }
            }
        case .appearance: SetupAppearance()
        case .playback: SetupPlayback()
        case .services: IntegrationsSettings(collapsed: true)
        case .privacy:
            GroupedSettingsForm {
                Toggle(isOn: prefs.binding(\.autoCheckUpdates) { .autoCheckUpdates($0) }) {
                    Text("Check for updates automatically")
                    Text("Kopuz asks GitHub for the latest release.")
                }.setting(.autoCheckUpdates)
                if selected?.capabilities.watchHistory == true {
                    Toggle("Pause listening history", isOn: prefs.binding(\.pauseWatchHistory) { .pauseWatchHistory($0) })
                        .setting(.pauseWatchHistory)
                }
            }
        case .ready: result
        }
    }

    @ViewBuilder private func connection(_ id: String) -> some View {
        VStack(spacing: 16) {
            if let source = selected {
                Text(source.name).font(.title2.bold())
                if daemon.network.internetDown && !source.worksOffline {
                    Label("Check your internet connection.", systemImage: "wifi.slash")
                } else if source.requiresLogin {
                    Text(source.state == .authExpired ? "Sign in again to continue." : "Waiting for sign-in.")
                    Button("Sign In…") { login = source }.glassButton(prominent: true)
                } else if source.state == .offline {
                    Label("Can’t reach \(source.detail.isEmpty ? source.name : source.detail).", systemImage: "wifi.exclamationmark")
                } else {
                    ProgressView("Connecting…")
                    if slow {
                        Text(source.detail.isEmpty ? "This is taking longer than usual." : "Check the address \(source.detail).")
                    }
                }
                if slow || source.state == .offline || failure != nil {
                    HStack {
                        if !source.detail.isEmpty { Button("Edit URL…", action: back) }
                        Button("Retry") { pass += 1 }
                    }
                }
            } else if failure != nil {
                Button("Retry") { pass += 1 }
            } else { ProgressView("Connecting…") }
        }
    }

    private var result: some View {
        VStack(spacing: 14) {
            if step == .ready {
                Image(systemName: failure == nil ? "checkmark.circle" : "exclamationmark.triangle")
                    .font(.system(size: 44)).foregroundStyle(.secondary)
                Text("Ready to Listen").font(.title.bold())
            } else { Text("Building Your Library").font(.title2.bold()) }
            if busy || filling || !jobs.isEmpty {
                ProgressView(value: SetupStep.fraction(jobs)).progressViewStyle(.linear)
                ForEach(jobs, id: \.id) { job in JobProgressView(job: job) }
                Text("Your library will keep updating in the background.").foregroundStyle(.secondary)
            } else {
                if let summary { Text(summary) }
                else if added == nil { Text("No source added.") }
                if failure != nil {
                    Button("Retry") { pass += 1 }
                } else if tracks == 0, selected?.capabilities.scanFolders == true {
                    Text("No music was found in these folders.")
                    Button("Add Another Folder…", action: back)
                }
            }
        }
    }

    private func advance() {
        if step == .ready { finish(skip: false) }
        else if let next = SetupStep(rawValue: step.rawValue + 1) { step = next }
    }

    private func finish(skip: Bool) {
        Task {
            guard await setup.write(complete: true) else { return }
            if skip {
                daemon.raise(.init(level: .info, text: "Run setup again in Settings › General."))
            } else {
                Shell.shared.select(.library)
            }
        }
    }

    private func back() {
        guard step == .music, let added else {
            if let previous = SetupStep(rawValue: step.rawValue - 1) { step = previous }
            return
        }
        guard let api = daemon.api else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                if let previous, previous != added {
                    guard await daemon.activateSource(previous) else { failure = "Couldn’t restore your previous source."; return }
                }
                if !originalIDs.contains(added) {
                    _ = try await api.deleteSource(.with { $0.id = added })
                    daemon.raise(.init(level: .info, text: "Removed the source added during setup."))
                }
                self.added = nil
                scanning = false
                filling = false
                failure = nil
                jobIDs = []
                await daemon.loadSources()
                await counts()
                form = service
            } catch { failure = Daemon.describe(error) }
        }
    }

    private func counts() async {
        guard let api = daemon.api else { return }
        do {
            async let songs = api.getTracks(.with { $0.page.limit = 1 })
            async let albums = api.getAlbums(.with { $0.page.limit = 1 })
            let totals = try await (songs.total, albums.total)
            guard !Task.isCancelled else { return }
            tracks = totals.0
            summary = "\(counted(totals.0, "song")) · \(counted(totals.1, "album"))"
        } catch { if !Task.isCancelled { failure = Daemon.describe(error) } }
    }

    private func connect(_ id: String) async {
        guard let api = daemon.api else { return }
        busy = true
        failure = nil
        defer { if !Task.isCancelled { busy = false } }
        do {
            guard await daemon.activateSource(id) else { failure = "Couldn’t select this source."; return }
            guard !Task.isCancelled, let source = selected else { return }
            if source.requiresLogin {
                if source.loginKind == .password { login = source }
                return
            }
            guard source.authenticated || source.anonymous else { return }
            if source.state != .online {
                let state = try await api.validateSource(.with { $0.id = id })
                await daemon.loadSources()
                guard state.state == .online else { return }
            }
            guard !Task.isCancelled, daemon.activeSource?.id == id else { return }
            scanning = true
            summary = nil
            filling = true
            defer { if !Task.isCancelled { filling = false } }
            let kinds: [Kopuz_V1_JobKind] = source.capabilities.scanFolders ? [.scan] :
                (source.capabilities.sync ? [.librarySync, .playlistSync, .favoritesSync] : [])
            let running = try await api.getJobs(.init()).jobs.filter { $0.state == .running }
            jobIDs = []
            for kind in kinds {
                if let job = running.first(where: { $0.kind == kind }) {
                    jobIDs.insert(job.id)
                } else {
                    let ref = try await api.startJob(.with { $0.kind = kind })
                    jobIDs.insert(ref.jobID)
                }
            }
            busy = false
            while !jobIDs.isEmpty {
                let snapshot = try await api.getJobs(.init()).jobs.filter { jobIDs.contains($0.id) }
                guard !Task.isCancelled, added == id else { return }
                if snapshot.contains(where: { $0.state == .running }) {
                    try await Task.sleep(for: .milliseconds(500))
                    continue
                }
                if snapshot.contains(where: { $0.state != .finished }) { failure = "The library update didn’t finish." }
                break
            }
            await counts()
        } catch { if !Task.isCancelled { failure = Daemon.describe(error) } }
    }
}

private struct SetupAppearance: View {
    private var prefs: Preferences { .shared }
    @WindowSetting("queue.left") private var queueLeft = false

    var body: some View {
        let config = prefs.config
        @Bindable var sidebar = SidebarLayout.shared
        GroupedSettingsForm {
            Section("Theme") {
                Picker("Colors", selection: prefs.binding(\.theme) { .theme($0) }) {
                    Text("System").tag(config.theme == "default" ? "default" : "system")
                    Text("Album Artwork").tag("album-art")
                    Text("Live Theme").tag("live")
                    ForEach(ThemeColors.builtIns, id: \.id) { item in
                        Text(ThemeColors.title(item.id)).tag(item.id == "default" ? "default-dark" : item.id)
                    }
                    ForEach(config.customThemes.keys.sorted(), id: \.self) { id in
                        Text(config.customThemes[id]?.name ?? id).tag(id)
                    }
                }.setting(.theme)
                Picker("Background", selection: Binding(
                    get: { !config.coverArtBackground ? 0 : config.coverArtBlur == 0 ? 1 : 2 },
                    set: { value in
                        var edits: [Kopuz_V1_ConfigEdit.OneOf_Edit] = [.coverArtBackground(value != 0)]
                        if value != 0 {
                            edits.append(.coverArtBlur(value == 1 ? 0 : config.coverArtBlur == 0 ? 40 : config.coverArtBlur))
                        }
                        prefs.editAll(edits)
                    }
                )) {
                    Text("Off").tag(0)
                    Text("Cover").tag(1)
                    Text("Blurred").tag(2)
                }.setting(.coverArtBackground).setting(.coverArtBlur)
            }
            Section("Layout") {
                Picker("Player", selection: prefs.binding(\.playerBarPosition) { .playerBarPosition($0) }) {
                    Text("Top").tag(Kopuz_V1_PlayerBarPosition.top)
                    Text("Bottom").tag(Kopuz_V1_PlayerBarPosition.bottom)
                }.setting(.playerBarPosition)
                Picker("Playlists", selection: $sidebar.right) {
                    Text("Left").tag(false)
                    Text("Right").tag(true)
                }
                Picker("Queue", selection: $queueLeft) {
                    Text("Left").tag(true)
                    Text("Right").tag(false)
                }
            }
        }
    }
}

private struct SetupPlayback: View {
    private var prefs: Preferences { .shared }

    var body: some View {
        let config = prefs.config
        GroupedSettingsForm {
            Picker("Previous button", selection: prefs.binding(\.backBehavior) { .backBehavior($0) }) {
                Text("Rewind, then go back").tag(Kopuz_V1_BackBehavior.rewindThenPrev)
                Text("Always go back").tag(Kopuz_V1_BackBehavior.alwaysPrev)
            }.setting(.backBehavior)
            Toggle("Keep recently played songs offline", isOn: Binding(
                get: { !config.hasOfflineCacheEnabled || config.offlineCacheEnabled },
                set: { prefs.edit(.offlineCacheEnabled($0)) }
            )).setting(.offlineCacheEnabled)
            if !config.hasOfflineCacheEnabled || config.offlineCacheEnabled {
                Picker("Use up to", selection: Binding(
                    get: { config.offlineCacheMaxBytes },
                    set: { prefs.edit(.offlineCacheMaxBytes($0)) }
                )) {
                    let values = [1, 2, 5, 10, 20, 50].map { UInt64($0) << 30 }
                    ForEach(Set(values + [config.offlineCacheMaxBytes]).sorted(), id: \.self) { bytes in
                        Text(ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .file)).tag(bytes)
                    }
                }.setting(.offlineCacheMaxBytes)
            }
        }
    }
}
