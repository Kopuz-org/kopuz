import KopuzProto
import SwiftUI

@MainActor @Observable
final class Setup {
    static let shared = Setup()
    private(set) var run: UUID?
    private(set) var firstRun = false
    private(set) var saving = false
    private(set) var error: String?
    private let daemon: Daemon
    private var revision = 0

    init(daemon: Daemon = .shared) {
        self.daemon = daemon
    }

    var step: SetupStep = .language
    var added: String?
    var previous: String?
    var originalIDs = Set<String>()

    private func start(firstRun: Bool) {
        self.firstRun = firstRun
        step = .language
        added = nil
        previous = nil
        originalIDs = []
        run = UUID()
    }

    func restore(_ prefs: [Kopuz_V1_FrontendPref]) {
        if Self.complete(prefs) { run = nil }
        else if run == nil { start(firstRun: !prefs.contains { $0.key == "setup_complete" }) }
    }

    static func complete(_ prefs: [Kopuz_V1_FrontendPref]) -> Bool {
        prefs.first { $0.key == "setup_complete" }?.value.trimmingCharacters(in: .whitespacesAndNewlines) == "true"
    }

    func removeAddedSource() async throws -> Bool {
        guard let added, let api = daemon.api else { return false }
        if let previous, previous != added, !(await daemon.activateSource(previous)) { return false }
        if !originalIDs.contains(added) {
            _ = try await api.deleteSource(.with { $0.id = added })
            daemon.raise(.init(level: .info, text: fluent("mac_removed_the_source_added_during_setup")))
        }
        self.added = nil
        await daemon.loadSources()
        return true
    }

    func read() async {
        let version = revision
        guard let api = daemon.api,
              let list = try? await api.getFrontendPrefs(.with { $0.frontend = Pins.frontend }),
              !Task.isCancelled, version == revision, !saving else { return }
        restore(list.prefs)
    }

    func write(complete: Bool) async -> Bool {
        guard !saving, let api = daemon.api else { return false }
        revision += 1
        saving = true
        error = nil
        defer { saving = false }
        do {
            _ = try await api.setFrontendPrefs(.with {
                $0.frontend = Pins.frontend
                $0.entries = [.with { $0.key = "setup_complete"; $0.value = String(complete) }]
            })
            if complete { run = nil }
            else { start(firstRun: false) }
            return true
        } catch {
            self.error = Daemon.describe(error)
            daemon.raise(.failure(error))
            return false
        }
    }
}

struct RunSetupButton: View {
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        LabeledContent(fluent("mac_setup")) {
            Button(Strings.label("onboarding_run_again", "Run Setup Again") + "…") {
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
            if let run = Setup.shared.run {
                SetupGuide()
                    .id(run)
                    .disabled(!daemon.connected)
                    .modifier(AppAppearance())
                    .background(LibraryWindowReader())
                    .overlay(alignment: .top) {
                        if !daemon.connected {
                            ProgressView(fluent("mac_connecting_to_kopuz") + "…")
                                .padding().background(.regularMaterial, in: .rect(cornerRadius: 12))
                        } else if let notice = daemon.notices.visible.last {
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
        case .language: fluent("language")
        case .music: fluent("music")
        case .appearance: fluent("appearance")
        case .playback: fluent("settings_group_playback")
        case .services: fluent("settings_group_services")
        case .privacy: fluent("onboarding_privacy_title")
        case .ready: fluent("mac_ready")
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
    private var step: SetupStep {
        get { setup.step }
        nonmutating set { setup.step = newValue }
    }
    private var added: String? { setup.added }
    @State private var service: Kopuz_V1_ServiceInfo?
    @State private var form: Kopuz_V1_ServiceInfo?
    @State private var draft: Kopuz_V1_SourceDraft?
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
        HStack(alignment: .top, spacing: 40) {
            VStack(alignment: .leading, spacing: 22) {
                ForEach(SetupStep.allCases.dropLast(), id: \.self) { item in
                    Label {
                        Text(item.title).fontWeight(step == item ? .semibold : .regular)
                    } icon: {
                        Image(systemName: item.rawValue < step.rawValue ? "checkmark.circle.fill" : "\(item.rawValue + 1).circle")
                            .font(.title2)
                    }
                    .foregroundStyle(item == step ? Color.accentColor : Color.secondary)
                    .accessibilityLabel(fluent("mac_step_arg1_of_6_arg2", ["v1": "\(item.rawValue + 1)", "v2": item.title]))
                    .accessibilityAddTraits(step == item ? .isSelected : [])
                }
            }
            .frame(width: 156, alignment: .leading)
            VStack(alignment: .leading, spacing: 16) {
                Text(step == .language ? fluent("welcome_title") : step.title)
                    .font(.largeTitle.bold())
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityFocused($headingFocused)
                page
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .id(step)
                    .transition(.opacity)
                if let error = setup.error ?? failure {
                    Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.secondary)
                        .lineLimit(3).help(error)
                }
                HStack(spacing: 12) {
                    if step != .language { Button(fluent("go_back"), action: back).glassButton() }
                    if step != .ready { Button(fluent("mac_skip_setup")) { finish(skip: true) }.buttonStyle(.link) }
                    Spacer()
                    if canContinue {
                        Button(step == .ready ? Strings.label("start_listening", "Start Listening") : fluent("continue"), action: advance)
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
                setup.added = id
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
        .task(id: daemon.connected ? pass : nil) {
            guard daemon.connected else { return }
            busy = false
            if scanning && !filling && failure == nil {
                await counts()
                return
            }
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
        .appAnimation(reduced || prefs.config.reduceAnimations ? nil : .easeInOut(duration: 0.18), value: step)
    }

    @ViewBuilder private var page: some View {
        switch step {
        case .language:
            VStack(alignment: .leading, spacing: 20) {
                Text(fluent("mac_choose_your_language_add_music_and"))
                    .font(.title3).fixedSize(horizontal: false, vertical: true)
                Picker(fluent("language"), selection: prefs.binding(\.language) { .language($0) }) {
                    Text(fluent("mac_automatic")).tag("auto")
                    ForEach(Strings.languages.keys.sorted(), id: \.self) { code in
                        Text(Strings.languages[code] ?? code).tag(code)
                    }
                }.setting(.language)
                Label(fluent("mac_if_you_already_use_kopuz_on"), systemImage: "music.note.house")
                    .foregroundStyle(.secondary)
            }
        case .music:
            if let added {
                if scanning { result }
                else { connection(added) }
            } else {
                SourcePicker { chosen in
                    setup.previous = daemon.activeSource?.id
                    setup.originalIDs = Set(daemon.sources.map(\.id))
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
                    Text(fluent("mac_check_for_updates_automatically"))
                    Text(fluent("mac_kopuz_asks_github_for_the_latest_release"))
                }.setting(.autoCheckUpdates)
                if selected?.capabilities.watchHistory == true {
                    Toggle(fluent("mac_pause_listening_history"), isOn: prefs.binding(\.pauseWatchHistory) { .pauseWatchHistory($0) })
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
                    Label(fluent("mac_check_your_internet_connection"), systemImage: "wifi.slash")
                } else if source.requiresLogin {
                    Text(source.state == .authExpired ? fluent("mac_sign_in_again_to_continue") : fluent("mac_waiting_for_sign_in") + ".")
                    Button(Strings.label("hub_sign_in", "Sign In") + "…") { login = source }.glassButton(prominent: true)
                } else if source.state == .offline {
                    Label(fluent("mac_can_t_reach_arg1", ["v1": source.detail.isEmpty ? source.name : source.detail]), systemImage: "wifi.exclamationmark")
                } else {
                    ProgressView(fluent("mac_connecting") + "…")
                    if slow {
                        Text(source.detail.isEmpty ? fluent("mac_this_is_taking_longer_than_usual") : fluent("mac_check_the_address_arg1", ["v1": source.detail]))
                    }
                }
                if slow || source.state == .offline || failure != nil {
                    HStack {
                        if !source.detail.isEmpty { Button(fluent("edit_url") + "…", action: back) }
                        Button(fluent("retry")) { scanning = false; pass += 1 }
                    }
                }
            } else if failure != nil {
                Button(fluent("retry")) { scanning = false; pass += 1 }
            } else { ProgressView(fluent("mac_connecting") + "…") }
        }
    }

    private var result: some View {
        VStack(alignment: .leading, spacing: 14) {
            if step == .ready {
                Image(systemName: failure == nil ? "checkmark.circle" : "exclamationmark.triangle")
                    .font(.system(size: 44)).foregroundStyle(.secondary)
                Text(fluent("mac_ready_to_listen")).font(.title.bold())
            } else { Text(Strings.label("first_run_sync_title", "Building Your Library")).font(.title2.bold()) }
            if busy || filling || !jobs.isEmpty {
                ProgressView(value: SetupStep.fraction(jobs)).progressViewStyle(.linear)
                ForEach(jobs, id: \.id) { job in JobProgressView(job: job) }
                Text(fluent("mac_your_library_will_keep_updating_in")).foregroundStyle(.secondary)
            } else {
                if let summary { Text(summary) }
                else if added == nil { Text(fluent("mac_no_source_added")) }
                if failure != nil {
                    Button(fluent("retry")) { scanning = false; pass += 1 }
                } else if tracks == 0, selected?.capabilities.scanFolders == true {
                    Text(fluent("mac_no_music_was_found_in_these_folders"))
                    Button(fluent("mac_add_another_folder") + "…", action: back)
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
                daemon.raise(.init(level: .info, text: fluent("mac_run_setup_again_in_settings_general")))
            } else {
                Shell.shared.select(.library)
            }
        }
    }

    private func back() {
        guard step == .music, added != nil else {
            if let previous = SetupStep(rawValue: step.rawValue - 1) { step = previous }
            return
        }
        busy = true
        Task {
            defer { busy = false }
            do {
                guard try await setup.removeAddedSource() else {
                    failure = fluent("mac_couldn_t_restore_your_previous_source")
                    return
                }
                scanning = false
                filling = false
                failure = nil
                jobIDs = []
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
            summary = "\(counted(totals.0, .song)) · \(counted(totals.1, .album))"
        } catch { if !Task.isCancelled { failure = Daemon.describe(error) } }
    }

    private func connect(_ id: String) async {
        guard let api = daemon.api else { return }
        busy = true
        failure = nil
        defer { if !Task.isCancelled { busy = false } }
        do {
            guard await daemon.activateSource(id) else { failure = fluent("mac_couldn_t_select_this_source"); return }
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
                if snapshot.contains(where: { $0.state != .finished }) { failure = fluent("mac_the_library_update_didn_t_finish") }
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
            Section(fluent("settings_group_theme")) {
                Picker(fluent("colors"), selection: prefs.binding(\.theme) { .theme($0) }) {
                    Text(fluent("theme_mode_system")).tag(config.theme == "default" ? "default" : "system")
                    Text(fluent("mac_album_artwork")).tag("album-art")
                    Text(fluent("mac_live_theme")).tag("live")
                    ForEach(ThemeColors.builtIns, id: \.id) { item in
                        Text(ThemeColors.title(item.id)).tag(item.id == "default" ? "default-dark" : item.id)
                    }
                    ForEach(config.customThemes.keys.sorted(), id: \.self) { id in
                        Text(config.customThemes[id]?.name ?? id).tag(id)
                    }
                }.setting(.theme)
                Picker(fluent("settings_group_background"), selection: Binding(
                    get: { !config.coverArtBackground ? 0 : config.coverArtBlur == 0 ? 1 : 2 },
                    set: { value in
                        var edits: [Kopuz_V1_ConfigEdit.OneOf_Edit] = [.coverArtBackground(value != 0)]
                        if value != 0 {
                            edits.append(.coverArtBlur(value == 1 ? 0 : config.coverArtBlur == 0 ? 40 : config.coverArtBlur))
                        }
                        prefs.editAll(edits)
                    }
                )) {
                    Text(fluent("crossfade_off")).tag(0)
                    Text(fluent("cover_art_background_cover")).tag(1)
                    Text(fluent("cover_art_background_blurred")).tag(2)
                }.setting(.coverArtBackground).setting(.coverArtBlur)
            }
            Section(fluent("listen_now_layout")) {
                Picker(fluent("settings_player"), selection: prefs.binding(\.playerBarPosition) { .playerBarPosition($0) }) {
                    Text(fluent("position_top")).tag(Kopuz_V1_PlayerBarPosition.top)
                    Text(fluent("position_bottom")).tag(Kopuz_V1_PlayerBarPosition.bottom)
                }.setting(.playerBarPosition)
                Picker(fluent("playlists"), selection: $sidebar.right) {
                    Text(fluent("interface_sheet_side_left")).tag(false)
                    Text(fluent("interface_sheet_side_right")).tag(true)
                }
                Picker(fluent("shortcuts_queue"), selection: $queueLeft) {
                    Text(fluent("interface_sheet_side_left")).tag(true)
                    Text(fluent("interface_sheet_side_right")).tag(false)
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
            Picker(fluent("mac_previous_button"), selection: prefs.binding(\.backBehavior) { .backBehavior($0) }) {
                Text(fluent("mac_rewind_then_go_back")).tag(Kopuz_V1_BackBehavior.rewindThenPrev)
                Text(fluent("mac_always_go_back")).tag(Kopuz_V1_BackBehavior.alwaysPrev)
            }.setting(.backBehavior)
            Toggle(fluent("mac_keep_recently_played_songs_offline"), isOn: Binding(
                get: { !config.hasOfflineCacheEnabled || config.offlineCacheEnabled },
                set: { prefs.edit(.offlineCacheEnabled($0)) }
            )).setting(.offlineCacheEnabled)
            if !config.hasOfflineCacheEnabled || config.offlineCacheEnabled {
                Picker(fluent("mac_use_up_to"), selection: Binding(
                    get: { config.offlineCacheMaxBytes },
                    set: { prefs.edit(.offlineCacheMaxBytes($0)) }
                )) {
                    let values = [1, 2, 5, 10, 20, 50].map { UInt64($0) << 30 }
                    ForEach(Set(values + [config.offlineCacheMaxBytes]).sorted(), id: \.self) { bytes in
                        Text(Int64(clamping: bytes).formatted(.byteCount(style: .binary).locale(Strings.locale))).tag(bytes)
                    }
                }.setting(.offlineCacheMaxBytes)
            }
        }
    }
}
