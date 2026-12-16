import KopuzProto
import SwiftUI

/// Every source the daemon knows, the active one marked: select one to see its state, sign in,
/// change its settings or remove it; add more with the plus button.
struct SourcesSettings: View {
    private var daemon: Daemon { .shared }
    @State private var selection: String?
    @State private var adding = false
    @State private var removal: Source?
    @State private var connecting: String?
    @State private var login: Source?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            List(daemon.sources, id: \.id, selection: $selection) { source in
                SourceRow(source: source)
                    .tag(source.id)
                    .contextMenu {
                        if !source.active {
                            Button(Strings.label("source_use", "Use This Source")) { activate(source) }
                        }
                    }
            }
            .overlay {
                if daemon.sources.isEmpty { Text(fluent("mac_no_saved_sources")).foregroundStyle(.secondary) }
            }
            .listStyle(.bordered)
            .alternatingRowBackgrounds()
            .frame(height: 200)
            ControlGroup {
                Button {
                    adding = true
                } label: {
                    Image(systemName: "plus").frame(width: 24, height: 20)
                }
                .help(Strings.label("mac_add_a_source", "Add a source"))
                Button {
                    removal = selected
                } label: {
                    Image(systemName: "minus").frame(width: 24, height: 20)
                }
                .help(fluent("mac_remove_the_selected_source"))
                .disabled(selected?.permanent ?? true)
            }
            .controlGroupStyle(.navigation)
            .fixedSize()
            .padding(.top, 4)
            Divider().padding(.vertical, 10)
            if let source = selected {
                SourceDetail(source: source, connecting: connecting == source.id) { activate(source) }
                    .id(source.id)
            } else {
                ContentUnavailableView(fluent("mac_no_source_selected"), systemImage: "music.note.house", description: Text(fluent("mac_select_a_source_to_see_its_settings")))
                    .frame(maxHeight: .infinity)
            }
        }
        .padding(20)
        .frame(minHeight: 560)
        .confirmationDialog(fluent("mac_remove_named_arg1_question", ["v1": removal?.name ?? ""]),
                            isPresented: Binding(get: { removal != nil }, set: { if !$0 { removal = nil } }),
                            titleVisibility: .visible, presenting: removal) { source in
            Button(fluent("remove"), role: .destructive) { remove(source) }
            Button(fluent("cancel"), role: .cancel) {}
        } message: { _ in
            Text(fluent("mac_its_library_goes_with_it_music"))
        }
        .sheet(item: $login) { SourceSignIn(source: $0) }
        .sheet(isPresented: $adding) {
            AddSourceSheet { id in selection = id }
        }
        .onAppear {
            if selection == nil { selection = daemon.activeSource?.id ?? daemon.sources.first?.id }
        }
    }

    private func activate(_ source: Source) {
        guard connecting == nil, !daemon.switching else { return }
        selection = source.id
        connecting = source.id
        Task {
            defer { connecting = nil }
            guard await daemon.activateSource(source.id) else { return }
            if let active = daemon.activeSource, active.id == source.id, active.requiresLogin { login = active }
        }
    }

    private var selected: Source? {
        daemon.sources.first { $0.id == selection }
    }

    private func remove(_ source: Source) {
        Task {
            _ = await daemon.perform { try await $0.deleteSource(.with { $0.id = source.id }) }
            await daemon.loadSources()
            selection = daemon.activeSource?.id
        }
    }
}

private struct SourceRow: View {
    let source: Source

    var body: some View {
        HStack(spacing: 10) {
            ServiceIcon(icon: source.service.icon, size: 18)
                .foregroundStyle(ThemeColors.readable(
                    Color(hex: source.service.accent) ?? .accentColor, on: Color(nsColor: .controlBackgroundColor)
                ))
            VStack(alignment: .leading, spacing: 1) {
                Text(source.name)
                Text(source.hasDetail ? source.detail : source.service.name.string)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer()
            if source.hasState {
                SourceStateBadge(state: source.state)
            }
            if source.active {
                Image(systemName: "checkmark")
                    .foregroundStyle(.tint)
                    .help(fluent("mac_the_source_kopuz_plays_from"))
            }
        }
        .padding(.vertical, 2)
    }
}

struct SourceStateBadge: View {
    let state: Kopuz_V1_SourceState

    var body: some View {
        Label(title, systemImage: symbol)
            .labelStyle(.iconOnly)
            .font(.system(size: 12))
            .foregroundStyle(state == .online ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
            .symbolEffect(.pulse, isActive: state == .checking)
            .help(title)
    }

    private var symbol: String {
        switch state {
        case .online: "checkmark.circle.fill"
        case .authExpired: "person.crop.circle.badge.exclamationmark"
        case .offline: "wifi.slash"
        case .checking: "clock"
        default: "questionmark.circle"
        }
    }

    var title: String {
        switch state {
        case .online: fluent("source_state_online")
        case .authExpired: Strings.label("mac_signed_out", "Signed out")
        case .offline: fluent("offline_mark")
        case .checking: fluent("mac_checking")
        default: ""
        }
    }


}

/// One source: use it, sign in or out, and its own settings as the daemon lists them.
private struct SourceDetail: View {
    private var daemon: Daemon { .shared }
    let source: Source
    @State private var signingIn = false
    let connecting: Bool
    let activate: () -> Void
    @State private var testing = false
    @State private var report: [String]?
    @State private var browserAvailable = true

    init(source: Source, connecting: Bool, activate: @escaping () -> Void) {
        self.source = source
        self.connecting = connecting
        self.activate = activate
    }

    var body: some View {
        GroupedSettingsForm {
            Section {
                LabeledContent(fluent("mac_service")) {
                    Text(source.service.name.string)
                }
                LabeledContent(fluent("mac_status")) {
                    HStack(spacing: 8) {
                        if source.hasState {
                            SourceStateBadge(state: source.state)
                            Text(SourceStateBadge(state: source.state).title)
                        }
                        Button(testing ? fluent("mac_testing") + "…" : Strings.label("connection_test", "Test Connection")) { test() }
                            .disabled(testing)
                    }
                }
                if let report {
                    ForEach(report, id: \.self) { line in
                        Text(line).font(.caption).foregroundStyle(.secondary)
                    }
                    Button(Strings.label("connection_copy_report", "Copy Report"), systemImage: "doc.on.doc") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(report.joined(separator: "\n"), forType: .string)
                    }
                }
                if source.capabilities.browserPlayback && !browserAvailable {
                    Label(fluent("mac_this_source_needs_a_browser_for_playback"), systemImage: "exclamationmark.triangle")
                }
                if source.loginKind != .none, source.loginKind != .unspecified {
                    LabeledContent(fluent("source_account")) {
                        if source.authenticated && source.state != .authExpired {
                            Button(Strings.label("sign_out", "Sign Out")) { signOut() }
                        } else {
                            Button(Strings.label("hub_sign_in", "Sign In") + "…") { signingIn = true }
                        }
                    }
                }
                if connecting {
                    ProgressView(fluent("mac_connecting") + "…").controlSize(.small)
                } else if !source.active {
                    Button(Strings.label("source_use", "Use This Source"), action: activate)
                }
            }
            if source.capabilities.storageQuota || source.capabilities.uploads {
                SourceStorage(source: source)
            }
            if !source.settings.isEmpty {
                SavedSchemaFields(fields: source.settings, remote: source.capabilities.browseFolders ? source : nil,
                                  secretsHeld: source.authenticated) { change in
                    guard let api = daemon.api else { throw URLError(.notConnectedToInternet) }
                    let updated = try await api.setSourceSettings(.with {
                        $0.id = source.id
                        $0.values = [change]
                    })
                    await daemon.loadSources()
                    return updated.settings
                }
            }
        }
        .scrollContentBackground(.hidden)
        .task {
            guard let api = daemon.api else { return }
            do { browserAvailable = try await api.canOpenBrowser(.init()).available }
            catch { if !Task.isCancelled { daemon.raise(.failure(error)) } }
        }
        .sheet(isPresented: $signingIn) { SourceSignIn(source: source) }
    }

    private func signOut() {
        Task {
            _ = await daemon.perform { try await $0.clearCredentials(.with { $0.id = source.id }) }
            await daemon.loadSources()
        }
    }

    private func test() {
        testing = true
        Task {
            if let answer = await daemon.perform({ try await $0.testSourceConnection(.with { $0.id = source.id }) }) {
                report = answer.checks.map { check in
                    let mark = switch check.outcome {
                    case .passed: "✓"
                    case .failed: "✗"
                    default: "·"
                    }
                    let step = switch check.step {
                    case .reach: fluent("mac_reach_the_server")
                    case .session: fluent("mac_session")
                    case .signedInPlayback: fluent("mac_playback_when_signed_in")
                    case .anonymousPlayback: fluent("mac_playback_when_signed_out")
                    case .playbackToken: fluent("connection_step_playback_token")
                    default: ""
                    }
                    return "\(mark) \(step)\(check.detail.isEmpty ? "" : ": \(check.detail)")"
                }
            }
            if await daemon.perform({ try await $0.validateSource(.with { $0.id = source.id }) }) != nil {
                await daemon.loadSources()
            }
            testing = false
        }
    }
}

/// A username and password for a server that asks for them.
struct PasswordSignIn: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    let source: Source
    @State private var username = ""
    @State private var password = ""
    @State private var error: String?
    @State private var busy = false

    private let offer: SourceOffer?
    @State private var initialized = false

    init(source: Source, offer: SourceOffer? = nil) {
        self.source = source
        self.offer = offer
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(fluent("mac_sign_in_to_arg1", ["v1": source.name]))
                .font(.headline)
            Form {
                TextField(fluent("username"), text: $username)
                    .textContentType(.username)
                SecureField(fluent("password"), text: $password)
                    .textContentType(.password)
            }
            if let error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .font(.callout)
            }
            HStack {
                Spacer()
                Button(fluent("cancel"), role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(Strings.label("hub_sign_in", "Sign In")) { submit() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(busy)
            }
        }
        .padding(20)
        .frame(width: 360)
        .onAppear {
            guard !initialized, let offer else { return }
            initialized = true
            username = offer.username
            password = offer.password
            if !username.isEmpty, !password.isEmpty { submit() }
        }
    }

    private func submit() {
        guard !username.trimmingCharacters(in: .whitespaces).isEmpty else { error = fluent("username_required"); return }
        guard !password.isEmpty else { error = fluent("password_required"); return }
        busy = true
        let request = Kopuz_V1_SourceLoginRequest.with {
            $0.serverID = source.id
            $0.username = username
            $0.password = password
        }
        Task {
            do {
                guard let api = daemon.api else {
                    busy = false
                    error = fluent("daemon_unreachable")
                    return
                }
                _ = try await api.loginSource(request)
                await daemon.loadSources()
                dismiss()
            } catch {
                self.error = Daemon.describe(error)
            }
            busy = false
        }
    }
}

/// Pick a service, answer the form it publishes, and add it; the daemon checks the answers as
/// they change and says what's missing.
struct AddSourceSheet: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    var offer: SourceOffer? = nil
    var initialService: Kopuz_V1_ServiceInfo?
    var restoredDraft: Kopuz_V1_SourceDraft?
    var remember: ((Kopuz_V1_SourceDraft) -> Void)?
    var added: (String) -> Void
    @State private var profiles: [Kopuz_V1_BrowserSession] = []
    @State private var probe: Kopuz_V1_DraftProbe?
    @State private var probed: Kopuz_V1_SourceDraft?
    @State private var confirm = false
    @State private var selectedProfile: String?
    @State private var service: Kopuz_V1_ServiceInfo?
    @State private var name = ""
    @State private var answers = FormAnswers()
    @State private var problems: [Kopuz_V1_Problem] = []
    @State private var signIn: Kopuz_V1_SignInKind = .none
    @State private var browserAvailable = true
    /// Problems wait until the form is edited, so an untouched form doesn't open in red.
    @State private var touched = false
    @State private var busy = false
    @State private var error: String?

    @State private var authentication: Task<Void, Never>?
    @State private var passwordSource: Source?
    @State private var linkedOffer: SourceOffer?

    var body: some View {
        if let passwordSource {
            PasswordSignIn(source: passwordSource, offer: linkedOffer)
        } else {
            setup
        }
    }

    private var setup: some View {
        VStack(spacing: 0) {
            if let service {
                form(service).disabled(busy)
            } else {
                Text(fluent("mac_add_a_source")).font(.title2.bold()).padding(.top, 18)
                SourcePicker(choose: choose)
            }
            HStack {
                if service != nil, initialService == nil, !busy {
                    Button(fluent("go_back")) {
                        service = nil
                        error = nil
                    }
                }
                if let error {
                    Label(error, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                        .font(.callout)
                        .lineLimit(2)
                }
                Spacer()
                Button(fluent("cancel"), role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                if service != nil {
                    let willSignIn = signIn == .browser || signIn == .password
                    Button(willSignIn ? fluent("mac_add_and_sign_in") : fluent("add")) { submit() }
                        .keyboardShortcut(.defaultAction)
                        .disabled(busy || (signIn == .browser && !browserAvailable) || (touched && !problems.isEmpty))
                }
            }
            .padding(16)
        }
        .frame(width: 520, height: 540)
        .disabled(busy && authentication == nil)
        .onDisappear { authentication?.cancel() }
        .interactiveDismissDisabled(busy)
        .confirmationDialog(fluent("mac_add_this_source_anyway_question"), isPresented: $confirm, titleVisibility: .visible) {
            Button(fluent("mac_add_anyway")) { submit(profile: selectedProfile, confirmed: true) }
            Button(fluent("cancel"), role: .cancel) {}
        } message: { Text(probe?.warning ?? "") }
        .task {
            if let initialService {
                choose(initialService)
                if let restoredDraft {
                    name = restoredDraft.name
                    for entry in restoredDraft.values { answers[entry.key] = entry.value }
                }
            } else if let offer, let list = await daemon.perform({ try await $0.getServices(.init()) }) {
                guard let selected = list.services.first(where: { $0.id == offer.service }) else {
                    error = fluent("mac_this_music_service_is_unavailable")
                    return
                }
                choose(selected)
                linkedOffer = offer
                name = offer.values["name"] ?? ""
                answers = offer.answers(for: selected.fields)
            }
        }
    }

    private func form(_ service: Kopuz_V1_ServiceInfo) -> some View {
        GroupedSettingsForm {
            Section {
                LabeledContent(fluent("mac_service")) {
                    Label {
                        Text(service.name.string)
                    } icon: {
                        ServiceIcon(icon: service.icon, size: 16)
                    }
                }
                TextField(fluent("source_name"), text: $name, prompt: Text(service.name.string))
            }
            SchemaFields(fields: service.fields, answers: $answers, problems: touched ? fieldProblems : [:])
            if signIn == .browser && !browserAvailable {
                Text(fluent("mac_the_music_service_can_t_open"))
            }
            if signIn == .browser, !profiles.isEmpty {
                BrowserProfilePicker(profiles: profiles) { submit(profile: $0) }
            }
            if let probe, probed == draft { DraftTest(response: probe) }
            else if problems.isEmpty { ProgressView(fluent("mac_checking") + "…").controlSize(.small) }
            let general = problems.filter { !$0.hasField }
            if touched, !general.isEmpty {
                Section {
                    ForEach(Array(general.enumerated()), id: \.offset) { _, problem in
                        Label(problem.label.string, systemImage: "exclamationmark.circle")
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
        .task {
            guard let api = daemon.api else { return }
            do { browserAvailable = try await api.canOpenBrowser(.init()).available }
            catch { if !Task.isCancelled { daemon.raise(.failure(error)) } }
        }
        .task(id: signIn) {
            profiles = []
            guard signIn == .browser else { return }
            guard let api = daemon.api else { return }
            do {
                let found = try await api.getBrowserSessions(.with { $0.service = service.id })
                if !Task.isCancelled { profiles = found.sessions }
            } catch { if !Task.isCancelled { self.error = Daemon.describe(error) } }
        }
        .task(id: draft) {
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
            if answers != FormAnswers(service.fields) { touched = true }
            if let check = await daemon.perform({ [draft] in try await $0.checkSourceDraft(draft) }) {
                guard !Task.isCancelled else { return }
                problems = check.problems
                signIn = check.signIn
                guard problems.isEmpty else { return }
                let snapshot = draft
                do {
                    let result = try await daemon.api?.probeSourceDraft(snapshot)
                    guard !Task.isCancelled else { return }
                    probe = result
                    probed = snapshot
                    error = nil
                } catch {
                    if !Task.isCancelled { self.error = Daemon.describe(error) }
                }
            }
        }
    }

    private var fieldProblems: [String: String] {
        Dictionary(problems.filter(\.hasField).map { ($0.field, $0.label.string) }) { first, _ in first }
    }

    private var draft: Kopuz_V1_SourceDraft {
        let fields = service?.fields ?? []
        return .with {
            $0.service = service?.id ?? ""
            $0.name = name.trimmingCharacters(in: .whitespaces).isEmpty ? (service?.name.string ?? "") : name
            $0.values = answers.fieldValues(fields, secrets: false)
            $0.secrets = answers.fieldValues(fields, secrets: true)
        }
    }

    private func choose(_ service: Kopuz_V1_ServiceInfo) {
        self.service = service
        signIn = .none
        probe = nil
        probed = nil
        selectedProfile = nil
        linkedOffer = nil
        answers = FormAnswers(service.fields)
        name = ""
        problems = []
        touched = false
        error = nil
    }

    private func submit(profile: String? = nil, confirmed: Bool = false) {
        guard !busy else { return }
        touched = true
        busy = true
        error = nil
        let draft = draft
        Task {
            defer { busy = false }
            guard let api = daemon.api else { return }
            do {
                let check = try await api.checkSourceDraft(draft)
                if let problem = check.problems.first {
                    error = problem.label.string
                    return
                }
                if check.signIn == .browser, profile == nil, !(try await api.canOpenBrowser(.init()).available) {
                    error = fluent("mac_kopuz_can_t_open_a_browser_on_this_device")
                    return
                }
                if probed != draft {
                    probe = try await api.probeSourceDraft(draft)
                    probed = draft
                }
                if !confirmed, probe?.warning != nil {
                    selectedProfile = profile
                    confirm = true
                    return
                }
                let source = try await api.upsertSource(draft)
                remember?(draft)
                if check.signIn == .browser {
                    let task = Task {
                        if let profile {
                            _ = await daemon.perform { try await $0.importBrowserSession(.with { $0.id = source.id; $0.session = profile }) }
                        } else {
                            _ = await daemon.perform { try await $0.authenticateSource(.with { $0.id = source.id }) }
                        }
                    }
                    authentication = task
                    await task.value
                    authentication = nil
                }
                await daemon.loadSources()
                if offer == nil, initialService == nil, daemon.activeSource == nil { daemon.selectSource(source.id) }
                added(source.id)
                if check.signIn == .password, initialService == nil {
                    passwordSource = source
                } else {
                    dismiss()
                }
            } catch {
                self.error = Daemon.describe(error)
            }
        }
    }
}

/// Scrobblers and other services Kopuz reports to, each with its own form, and Discord.
struct IntegrationsSettings: View {
    var collapsed = false
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }
    @State private var integrations: [Kopuz_V1_IntegrationInfo] = []
    @State private var failure: String?
    @State private var request = 0

    var body: some View {
        Group {
            if collapsed {
                GroupedSettingsForm {
                    integrationFailure
                    ForEach(integrations, id: \.id) { integration in
                        DisclosureGroup(integration.name.string) {
                            IntegrationSection(integration: integration) { await load() }
                        }
                    }
                }
            } else {
                SettingsForm {
                    Section("Discord") { discord }
                    IntegrationControls().id(daemon.configRevision)
                    integrationFailure
                    ForEach(integrations, id: \.id) { integration in
                        IntegrationSection(integration: integration) { await load() }
                    }
                }
            }
        }
        .onChange(of: daemon.configRevision) { request += 1 }
        .task(id: request) {
            while !Task.isCancelled {
                await load()
                do { try await Task.sleep(for: .seconds(5)) } catch { return }
            }
        }
    }

    @ViewBuilder private var integrationFailure: some View {
        if let failure {
            LabeledContent {
                Button(fluent("retry")) { request += 1 }
            } label: {
                Text(fluent("mac_couldn_t_load_integrations"))
                Text(failure).textSelection(.enabled)
            }
        }
    }

    @ViewBuilder private var discord: some View {
        let config = preferences.config
        optionalToggle(fluent("mac_show_what_s_playing_on_discord"), config.hasDiscordPresence ? config.discordPresence : nil, key: .discordPresence) { .discordPresence($0) }
        optionalToggle(fluent("mac_show_the_source"), config.hasDiscordPresenceSource ? config.discordPresenceSource : nil, key: .discordPresenceSource) { .discordPresenceSource($0) }
        optionalToggle(fluent("mac_upload_local_artwork"), config.hasDiscordPresenceUploadCover ? config.discordPresenceUploadCover : nil, key: .discordPresenceUploadCover) { .discordPresenceUploadCover($0) }
        optionalToggle(fluent("mac_add_a_listen_button"), config.hasDiscordPresenceListenButton ? config.discordPresenceListenButton : nil, key: .discordPresenceListenButton) { .discordPresenceListenButton($0) }
    }

    private func load() async {
        guard let api = daemon.api else { failure = fluent("daemon_unreachable"); return }
        do {
            let list = try await api.getIntegrations(.init()).integrations
            guard !Task.isCancelled else { return }
            if list != integrations { integrations = list }
            failure = nil
        } catch {
            if !Task.isCancelled { failure = Daemon.describe(error) }
        }
    }

    /// An optional setting the daemon leaves unset until it is chosen; unset reads as on.
    private func optionalToggle(
        _ title: String,
        _ value: Bool?,
        key: Kopuz_V1_SettingKey,
        edit: @escaping (Kopuz_V1_OptionalBool) -> Kopuz_V1_ConfigEdit.OneOf_Edit
    ) -> some View {
        Toggle(title, isOn: Binding(
            get: { value ?? true },
            set: { on in Preferences.shared.edit(edit(.with { $0.value = on })) }
        ))
        .setting(key)
    }
}

private struct IntegrationSection: View {
    private var daemon: Daemon { .shared }
    let integration: Kopuz_V1_IntegrationInfo
    var reload: () async -> Void
    @State private var profiles: [Kopuz_V1_BrowserProfile] = []

    init(integration: Kopuz_V1_IntegrationInfo, reload: @escaping () async -> Void) {
        self.integration = integration
        self.reload = reload
    }

    var body: some View {
        Section {
            LabeledContent {
                HStack {
                    if integration.configured {
                        Button(fluent("integration_disconnect")) {
                            run { try await $0.clearIntegration(.with { $0.id = integration.id }) }
                        }
                    }
                    switch integration.connect {
                    case .webSignIn:
                        Button(integration.configured ? fluent("reconnect") : fluent("first_run_step_connect") + "…") {
                            run { try await $0.authenticateIntegration(.with { $0.id = integration.id }) }
                        }
                    case .browserProfile:
                        Menu(integration.configured ? fluent("reconnect") : fluent("first_run_step_connect")) {
                            ForEach(profiles, id: \.id) { profile in
                                Button("\(profile.browser): \(profile.name)") {
                                    run { try await $0.connectIntegrationFromBrowser(.with {
                                        $0.id = integration.id
                                        $0.profile = profile.id
                                    }) }
                                }
                            }
                        }
                        .fixedSize()
                        .task {
                            if let list = await daemon.perform({ try await $0.getBrowserProfiles(.init()) }) {
                                profiles = list.profiles
                            }
                        }
                    default:
                        EmptyView()
                    }
                }
            } label: {
                Label {
                    Text(integration.name.string)
                    Text(integration.configured ? fluent("mac_connected") : fluent("mac_not_connected"))
                } icon: {
                    ServiceIcon(icon: integration.icon, size: 18)
                }
            }
        }
        if !integration.fields.isEmpty {
            SavedSchemaFields(fields: integration.fields, secretsHeld: integration.configured) { change in
                guard let api = daemon.api else { throw URLError(.notConnectedToInternet) }
                let updated = try await api.setIntegrationSettings(.with {
                    $0.id = integration.id
                    $0.values = [change]
                })
                await reload()
                return updated.fields
            }
        }
    }

    private func run<Value: Sendable>(_ call: @escaping @Sendable (KopuzClient) async throws -> Value) {
        Task {
            _ = await daemon.perform(call)
            await reload()
        }
    }
}

extension Color {
    /// A `#rrggbb` accent from the daemon.
    init?(hex: String) {
        var text = hex.trimmingCharacters(in: .whitespaces)
        if text.hasPrefix("#") { text.removeFirst() }
        guard text.count == 6, let value = UInt32(text, radix: 16) else { return nil }
        self.init(
            red: Double((value >> 16) & 0xFF) / 255,
            green: Double((value >> 8) & 0xFF) / 255,
            blue: Double(value & 0xFF) / 255
        )
    }
}
