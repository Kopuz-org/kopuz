import KopuzProto
import SwiftUI

/// Every source the daemon knows, the active one marked: select one to see its state, sign in,
/// change its settings or remove it; add more with the plus button.
struct SourcesSettings: View {
    private var daemon: Daemon { .shared }
    @State private var selection: String?
    @State private var adding = false
    @State private var connecting: String?
    @State private var login: Source?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            List(daemon.sources, id: \.id, selection: $selection) { source in
                SourceRow(source: source)
                    .tag(source.id)
                    .contextMenu {
                        if !source.active {
                            Button("Use This Source") { activate(source) }
                        }
                    }
            }
            .overlay {
                if daemon.sources.isEmpty { Text("No saved sources").foregroundStyle(.secondary) }
            }
            .listStyle(.bordered)
            .alternatingRowBackgrounds()
            .frame(height: 200)
            HStack(spacing: 0) {
                Button {
                    adding = true
                } label: {
                    Image(systemName: "plus").frame(width: 24, height: 20)
                }
                .help("Add a source")
                Button {
                    if let source = selected { remove(source) }
                } label: {
                    Image(systemName: "minus").frame(width: 24, height: 20)
                }
                .help("Remove the selected source")
                .disabled(selected?.permanent ?? true)
            }
            .buttonStyle(.borderless)
            .padding(4)
            .glassCapsule()
            .padding(.top, 4)
            Divider().padding(.vertical, 10)
            if let source = selected {
                SourceDetail(source: source, connecting: connecting == source.id) { activate(source) }
                    .id(source.id)
            } else {
                ContentUnavailableView("No Source Selected", systemImage: "music.note.house", description: Text("Select a source to see its settings."))
                    .frame(maxHeight: .infinity)
            }
        }
        .padding(20)
        .frame(minHeight: 560)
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
        let alert = NSAlert()
        alert.messageText = String(localized: "Remove \u{201C}\(source.name)\u{201D}?")
        alert.informativeText = String(localized: "Its library goes with it. Music files on disk and accounts on the service stay as they are.")
        alert.addButton(withTitle: String(localized: "Remove"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        alert.buttons.first?.hasDestructiveAction = true
        guard alert.runModal() == .alertFirstButtonReturn else { return }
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
                    .help("The source Kopuz plays from")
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
            .foregroundStyle(color)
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
        case .online: String(localized: "Online")
        case .authExpired: String(localized: "Signed out")
        case .offline: String(localized: "Offline")
        case .checking: String(localized: "Checking")
        default: ""
        }
    }

    var color: Color {
        switch state {
        case .online: .green
        case .checking: .yellow
        case .authExpired: .orange
        case .offline: .red
        default: .secondary
        }
    }
}

/// One source: use it, sign in or out, and its own settings as the daemon lists them.
private struct SourceDetail: View {
    private var daemon: Daemon { .shared }
    let source: Source
    @State private var answers: FormAnswers
    @State private var saving = false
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
        _answers = State(initialValue: FormAnswers(source.settings))
    }

    var body: some View {
        GroupedSettingsForm {
            Section {
                LabeledContent("Service") {
                    Text(source.service.name.string)
                }
                LabeledContent("Status") {
                    HStack(spacing: 8) {
                        if source.hasState {
                            SourceStateBadge(state: source.state)
                            Text(SourceStateBadge(state: source.state).title)
                        }
                        Button(testing ? "Testing…" : "Test Connection") { test() }
                            .disabled(testing)
                    }
                }
                if let report {
                    ForEach(report, id: \.self) { line in
                        Text(line).font(.caption).foregroundStyle(.secondary)
                    }
                    Button("Copy Report", systemImage: "doc.on.doc") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(report.joined(separator: "\n"), forType: .string)
                    }
                }
                if source.capabilities.browserPlayback && !browserAvailable {
                    Label("This source needs a browser for playback.", systemImage: "exclamationmark.triangle")
                }
                if source.loginKind != .none, source.loginKind != .unspecified {
                    LabeledContent("Account") {
                        if source.authenticated && source.state != .authExpired {
                            Button("Sign Out") { signOut() }
                        } else {
                            Button("Sign In…") { signingIn = true }
                        }
                    }
                }
                if connecting {
                    ProgressView("Connecting…").controlSize(.small)
                } else if !source.active {
                    Button("Use This Source", action: activate)
                }
            }
            if source.capabilities.storageQuota || source.capabilities.uploads {
                SourceStorage(source: source)
            }
            if !source.settings.isEmpty {
                SchemaFields(fields: source.settings, answers: $answers,
                             remote: source.capabilities.browseFolders ? source : nil)
                Section {
                    HStack {
                        Spacer()
                        Button("Revert") { answers = FormAnswers(source.settings) }
                            .disabled(answers == FormAnswers(source.settings))
                        Button("Save") { save() }
                            .keyboardShortcut(.defaultAction)
                            .disabled(saving || answers == FormAnswers(source.settings))
                    }
                }
            }
        }
        .scrollContentBackground(.hidden)
        .task {
            browserAvailable = (try? await daemon.api?.canOpenBrowser(.init()).available) ?? true
        }
        .sheet(isPresented: $signingIn) { SourceSignIn(source: source) }
    }

    private func save() {
        saving = true
        let values = answers.fieldValues(source.settings, secrets: false)
        Task {
            _ = await daemon.perform { try await $0.setSourceSettings(.with {
                $0.id = source.id
                $0.values = values
            }) }
            await daemon.loadSources()
            saving = false
        }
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
                    case .reach: String(localized: "Reach the server")
                    case .session: String(localized: "Session")
                    case .signedInPlayback: String(localized: "Playback when signed in")
                    case .anonymousPlayback: String(localized: "Playback when signed out")
                    case .playbackToken: String(localized: "Playback token")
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
            Text("Sign in to \(source.name)")
                .font(.headline)
            Form {
                TextField("Username", text: $username)
                    .textContentType(.username)
                SecureField("Password", text: $password)
                    .textContentType(.password)
            }
            if let error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .font(.callout)
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Sign In") { submit() }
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
        guard !username.trimmingCharacters(in: .whitespaces).isEmpty else { error = "Enter your username."; return }
        guard !password.isEmpty else { error = "Enter your password."; return }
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
                form(service)
            } else {
                Text("Add a Source").font(.title2.bold()).padding(.top, 18)
                SourcePicker(choose: choose)
            }
            HStack {
                if service != nil, initialService == nil {
                    Button("Back") {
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
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                if service != nil {
                    let willSignIn = signIn == .browser || signIn == .password
                    Button(willSignIn ? "Add and Sign In" : "Add") { submit() }
                        .keyboardShortcut(.defaultAction)
                        .disabled(busy || (signIn == .browser && !browserAvailable) || (touched && !problems.isEmpty))
                }
            }
            .padding(16)
        }
        .frame(width: 520, height: 540)
        .disabled(busy)
        .interactiveDismissDisabled(busy)
        .confirmationDialog("Add this source anyway?", isPresented: $confirm, titleVisibility: .visible) {
            Button("Add Anyway") { submit(profile: selectedProfile, confirmed: true) }
            Button("Cancel", role: .cancel) {}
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
                    error = String(localized: "This music service is unavailable.")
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
                LabeledContent("Service") {
                    Label {
                        Text(service.name.string)
                    } icon: {
                        ServiceIcon(icon: service.icon, size: 16)
                    }
                }
                TextField("Name", text: $name, prompt: Text(service.name.string))
            }
            SchemaFields(fields: service.fields, answers: $answers, problems: touched ? fieldProblems : [:])
            if signIn == .browser && !browserAvailable {
                Text("The music service can’t open a browser to sign in.")
            }
            if signIn == .browser, !profiles.isEmpty {
                BrowserProfilePicker(profiles: profiles) { submit(profile: $0) }
            }
            if let probe, probed == draft { DraftTest(response: probe) }
            else if problems.isEmpty { ProgressView("Checking…").controlSize(.small) }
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
            browserAvailable = (try? await daemon.api?.canOpenBrowser(.init()).available) ?? true
        }
        .task(id: signIn) {
            profiles = []
            guard signIn == .browser else { return }
            let found = try? await daemon.api?.getBrowserSessions(.with { $0.service = service.id })
            if !Task.isCancelled { profiles = found?.sessions ?? [] }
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
                    error = "Kopuz can’t open a browser on this device."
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
                    if let profile {
                        _ = await daemon.perform { try await $0.importBrowserSession(.with { $0.id = source.id; $0.session = profile }) }
                    } else {
                        _ = await daemon.perform { try await $0.authenticateSource(.with { $0.id = source.id }) }
                    }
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
                Button("Retry") { request += 1 }
            } label: {
                Text("Couldn’t Load Integrations")
                Text(failure).textSelection(.enabled)
            }
        }
    }

    @ViewBuilder private var discord: some View {
        let config = preferences.config
        optionalToggle("Show what's playing on Discord", config.hasDiscordPresence ? config.discordPresence : nil, key: .discordPresence) { .discordPresence($0) }
        optionalToggle("Show the source", config.hasDiscordPresenceSource ? config.discordPresenceSource : nil, key: .discordPresenceSource) { .discordPresenceSource($0) }
        optionalToggle("Upload local artwork", config.hasDiscordPresenceUploadCover ? config.discordPresenceUploadCover : nil, key: .discordPresenceUploadCover) { .discordPresenceUploadCover($0) }
        optionalToggle("Add a Listen button", config.hasDiscordPresenceListenButton ? config.discordPresenceListenButton : nil, key: .discordPresenceListenButton) { .discordPresenceListenButton($0) }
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
        _ title: LocalizedStringKey,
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
    @State private var answers: FormAnswers
    @State private var profiles: [Kopuz_V1_BrowserProfile] = []

    init(integration: Kopuz_V1_IntegrationInfo, reload: @escaping () async -> Void) {
        self.integration = integration
        self.reload = reload
        _answers = State(initialValue: FormAnswers(integration.fields))
    }

    var body: some View {
        Section {
            LabeledContent {
                HStack {
                    if integration.configured {
                        Button("Disconnect") {
                            run { try await $0.clearIntegration(.with { $0.id = integration.id }) }
                        }
                    }
                    switch integration.connect {
                    case .webSignIn:
                        Button(integration.configured ? "Reconnect" : "Connect…") {
                            run { try await $0.authenticateIntegration(.with { $0.id = integration.id }) }
                        }
                    case .browserProfile:
                        Menu(integration.configured ? "Reconnect" : "Connect") {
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
                    Text(integration.configured ? "Connected" : "Not connected")
                } icon: {
                    ServiceIcon(icon: integration.icon, size: 18)
                }
            }
            if !integration.fields.isEmpty {
                ForEach(integration.fields.filter(answers.visible), id: \.key) { field in
                    SchemaFields(fields: [field], answers: $answers)
                }
                if answers != FormAnswers(integration.fields) {
                    HStack {
                        Spacer()
                        Button("Save") {
                            let values = answers.fieldValues(integration.fields, secrets: false) + answers.fieldValues(integration.fields, secrets: true)
                            run { try await $0.setIntegrationSettings(.with {
                                $0.id = integration.id
                                $0.values = values
                            }) }
                        }
                    }
                }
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
