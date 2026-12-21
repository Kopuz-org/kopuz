import KopuzProto
import SwiftUI

/// Every source the daemon knows, the active one marked: select one to see its state, sign in,
/// change its settings or remove it; add more with the plus button.
struct SourcesSettings: View {
    private var daemon: Daemon { .shared }
    @State private var selection: String?
    @State private var adding = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 0) {
                List(daemon.sources, id: \.id, selection: $selection) { source in
                    SourceRow(source: source)
                        .tag(source.id)
                        .contextMenu {
                            if !source.active {
                                Button("Use This Source") { daemon.selectSource(source.id) }
                            }
                        }
                }
                .listStyle(.bordered)
                .alternatingRowBackgrounds()
                .frame(height: 180)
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
                .padding(.top, 6)
            }
            .padding([.top, .horizontal], 20)
            Divider().padding(.top, 10)
            if let source = selected {
                SourceDetail(source: source)
                    .id(source.id)
            } else {
                ContentUnavailableView("No Source Selected", systemImage: "music.note.house", description: Text("Select a source to see its settings."))
                    .frame(maxHeight: .infinity)
            }
        }
        .frame(minHeight: 560)
        .sheet(isPresented: $adding) {
            AddSourceSheet { id in selection = id }
        }
        .onAppear {
            if selection == nil { selection = daemon.activeSource?.id ?? daemon.sources.first?.id }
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
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        HStack(spacing: 10) {
            ServiceIcon(icon: source.service.icon, size: 18)
                .foregroundStyle(Color.legibleServiceAccent(source.service.accent, scheme: scheme))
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
    @State private var testing = false
    @State private var report: [String]?
    @State private var browserAvailable = true

    private var signInKind: Kopuz_V1_SignInKind {
        source.signIn == .none || source.state == .authExpired ? source.reauth : source.signIn
    }

    init(source: Source) {
        self.source = source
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
                }
                if signInKind != .none, signInKind != .unspecified {
                    LabeledContent("Account") {
                        if source.authenticated && source.state != .authExpired {
                            Button("Sign Out") { signOut() }
                        } else {
                            HStack(spacing: 8) {
                                Button("Sign In…") { signIn() }
                                    .disabled(signInKind == .browser && !browserAvailable)
                                    .task(id: signInKind) {
                                        guard signInKind == .browser else { return }
                                        browserAvailable = (try? await daemon.api?.canOpenBrowser(.init()).available) ?? true
                                    }
                                if signInKind == .browser && !browserAvailable {
                                    Text("Browser unavailable")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }
                if !source.active {
                    Button("Use This Source") { daemon.selectSource(source.id) }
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
                            .glassButton(prominent: true)
                            .keyboardShortcut(.defaultAction)
                            .disabled(saving || answers == FormAnswers(source.settings))
                    }
                }
            }
        }
        .scrollContentBackground(.hidden)
        .onChange(of: source.settings) { _, updated in
            answers = FormAnswers(updated)
        }
        .sheet(isPresented: $signingIn) {
            PasswordSignIn(source: source)
        }
    }

    private func save() {
        saving = true
        let values = answers.fieldValues(source.settings, secrets: false)
            + answers.fieldValues(source.settings, secrets: true)
        Task {
            let done = await daemon.perform { try await $0.setSourceSettings(.with {
                $0.id = source.id
                $0.values = values
            }) }
            await daemon.loadSources()
            if done != nil, let refreshed = daemon.sources.first(where: { $0.id == source.id }) {
                answers = FormAnswers(refreshed.settings)
            }
            saving = false
        }
    }

    private func signIn() {
        if signInKind == .password {
            signingIn = true
        } else {
            Task {
                _ = await daemon.perform { try await $0.authenticateSource(.with { $0.id = source.id }) }
                await daemon.loadSources()
            }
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
private struct PasswordSignIn: View {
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
                    .onSubmit { if !username.isEmpty, !password.isEmpty, !busy { submit() } }
            }
            .disabled(busy)
            if let error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                if busy { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                    .disabled(busy)
                Button("Sign In") { submit() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(username.isEmpty || password.isEmpty || busy)
            }
        }
        .padding(20)
        .frame(width: 360)
        .interactiveDismissDisabled(busy)
        .onAppear {
            guard !initialized, let offer else { return }
            initialized = true
            username = offer.username
            password = offer.password
            if !username.isEmpty, !password.isEmpty { submit() }
        }
    }

    private func submit() {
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
    var added: (String) -> Void
    @Environment(\.colorScheme) private var scheme
    @State private var services: [Kopuz_V1_ServiceInfo] = []
    @State private var loadedServices = false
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
                    .disabled(busy)
            } else {
                picker
            }
            if let error {
                Divider()
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
            }
            Divider()
            HStack {
                if service != nil {
                    Button("Back") {
                        service = nil
                        error = nil
                    }
                    .disabled(busy)
                }
                if busy { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                    .disabled(busy)
                if service != nil {
                    let willSignIn = (signIn == .browser && browserAvailable) || (signIn == .password && linkedOffer != nil)
                    Button(willSignIn ? "Add and Sign In" : "Add") { submit() }
                        .keyboardShortcut(.defaultAction)
                        .disabled(busy || (touched && !problems.isEmpty))
                }
            }
            .padding(16)
        }
        .frame(width: 520, height: 560)
        .interactiveDismissDisabled(busy)
        .task {
            defer { loadedServices = true }
            if let list = await daemon.perform({ try await $0.getServices(.init()) }) {
                services = list.services
                if let offer {
                    guard let selected = services.first(where: { $0.id == offer.service }) else {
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
    }

    private var picker: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Add a Source")
                .font(.title2.bold())
            Text("Choose where your music comes from. You can add as many as you like and switch between them.")
                .foregroundStyle(.secondary)
            if !loadedServices && services.isEmpty {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 10)], spacing: 10) {
                        ForEach(services, id: \.id) { service in
                            Button {
                                choose(service)
                            } label: {
                                VStack(alignment: .leading, spacing: 6) {
                                    HStack {
                                        ServiceIcon(icon: service.icon, size: 22)
                                            .foregroundStyle(Color.legibleServiceAccent(service.accent, scheme: scheme))
                                        Spacer()
                                        if service.experimental {
                                            Text("Beta")
                                                .font(.caption2.bold())
                                                .padding(.horizontal, 6)
                                                .padding(.vertical, 2)
                                                .background(.quaternary, in: .capsule)
                                        }
                                    }
                                    Text(service.name.string)
                                        .font(.headline)
                                    Text(service.summary.string)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(3)
                                        .multilineTextAlignment(.leading)
                                    Spacer(minLength: 0)
                                }
                                .padding(12)
                                .frame(maxWidth: .infinity, minHeight: 110, maxHeight: .infinity, alignment: .topLeading)
                                .background(.background.secondary, in: .rect(cornerRadius: 12))
                                .contentShape(.rect)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
        }
        .padding(20)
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
                Section {
                    Label("The music service can’t open a browser to sign in.", systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            DraftTest(draft: draft).disabled(!problems.isEmpty)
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
        .task(id: draft) {
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled else { return }
            if answers != FormAnswers(service.fields) { touched = true }
            if let check = await daemon.perform({ [draft] in try await $0.checkSourceDraft(draft) }) {
                guard !Task.isCancelled else { return }
                problems = check.problems
                signIn = check.signIn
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
        linkedOffer = nil
        answers = FormAnswers(service.fields)
        name = ""
        problems = []
        touched = false
        error = nil
    }

    private func submit() {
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
                let source = try await api.upsertSource(draft)
                if check.signIn == .browser, browserAvailable {
                    _ = try? await api.authenticateSource(.with { $0.id = source.id })
                }
                await daemon.loadSources()
                if offer == nil, daemon.activeSource == nil { daemon.selectSource(source.id) }
                added(source.id)
                if check.signIn == .password, linkedOffer != nil {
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
    private var daemon: Daemon { .shared }
    private var preferences: Preferences { .shared }
    @State private var integrations: [Kopuz_V1_IntegrationInfo] = []

    var body: some View {
        let config = preferences.config
        SettingsForm {
            Section {
                optionalToggle("Show what's playing on Discord", config.hasDiscordPresence ? config.discordPresence : nil, key: .discordPresence, edit: { .discordPresence($0) }, apply: { $0.discordPresence = $1 })
                optionalToggle("Show the source", config.hasDiscordPresenceSource ? config.discordPresenceSource : nil, key: .discordPresenceSource, edit: { .discordPresenceSource($0) }, apply: { $0.discordPresenceSource = $1 })
                optionalToggle("Upload local artwork", config.hasDiscordPresenceUploadCover ? config.discordPresenceUploadCover : nil, key: .discordPresenceUploadCover, edit: { .discordPresenceUploadCover($0) }, apply: { $0.discordPresenceUploadCover = $1 })
                optionalToggle("Add a Listen button", config.hasDiscordPresenceListenButton ? config.discordPresenceListenButton : nil, key: .discordPresenceListenButton, edit: { .discordPresenceListenButton($0) }, apply: { $0.discordPresenceListenButton = $1 })
            } header: {
                Text("Discord")
            }
            IntegrationControls()
            ForEach(integrations, id: \.id) { integration in
                IntegrationSection(integration: integration) { await load() }
            }
        }
        .task(id: daemon.configRevision) { await load() }
    }

    private func load() async {
        if let list = await daemon.perform({ try await $0.getIntegrations(.init()) }) {
            integrations = list.integrations
        }
    }

    /// An optional setting the daemon leaves unset until it is chosen; unset reads as on.
    private func optionalToggle(
        _ title: LocalizedStringKey,
        _ value: Bool?,
        key: Kopuz_V1_SettingKey,
        edit: @escaping (Kopuz_V1_OptionalBool) -> Kopuz_V1_ConfigEdit.OneOf_Edit,
        apply: @escaping (inout Kopuz_V1_Config, Bool) -> Void
    ) -> some View {
        Toggle(title, isOn: Binding(
            get: { value ?? true },
            set: { on in Preferences.shared.edit(edit(.with { $0.value = on })) { apply(&$0, on) } }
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
                            if profiles.isEmpty {
                                Text("No browser profiles found")
                            } else {
                                ForEach(profiles, id: \.id) { profile in
                                    Button("\(profile.browser): \(profile.name)") {
                                        run { try await $0.connectIntegrationFromBrowser(.with {
                                            $0.id = integration.id
                                            $0.profile = profile.id
                                        }) }
                                    }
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
                    SchemaField(field: field, value: $answers[field.key], problem: nil, remote: nil)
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
                        .glassButton(prominent: true)
                    }
                }
            }
        }
        .onChange(of: integration.fields) { _, updated in
            answers = FormAnswers(updated)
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

    /// Keeps pure-white accents (like Apple Music) visible in Light Mode and pure-black in Dark Mode.
    static func legibleServiceAccent(_ hex: String, scheme: ColorScheme) -> Color {
        guard let color = Color(hex: hex) else { return .accentColor }
        let level = ThemeColors.luminance(color)
        if scheme == .light && level > 0.85 { return .primary }
        if scheme == .dark && level < 0.06 { return .primary }
        return color
    }
}
