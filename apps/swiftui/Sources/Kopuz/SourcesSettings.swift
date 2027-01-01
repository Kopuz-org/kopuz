import KopuzProto
import SwiftUI

/// Every source the daemon knows, the active one marked: select one in the sidebar to see its
/// state, sign in, change its settings, or remove it; add more with the plus button.
struct SourcesSettings: View {
    private var daemon: Daemon { .shared }
    @State private var selection: String?
    @State private var adding = false
    @State private var deleting: Set<String> = []

    var body: some View {
        HStack(spacing: 0) {
            VStack(spacing: 0) {
                if let error = daemon.sourcesError, daemon.sources.isEmpty {
                    ContentUnavailableView {
                        Label("Couldn't Load Sources", systemImage: "exclamationmark.triangle")
                    } description: {
                        Text(error)
                    } actions: {
                        Button("Try Again") { daemon.retryLoadSources() }
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    List(daemon.sources, id: \.id, selection: $selection) { source in
                        SourceRow(source: source, selected: selection == source.id)
                            .tag(source.id)
                            .contextMenu {
                                if !source.active {
                                    Button("Use This Source") { daemon.selectSource(source.id) }
                                }
                                if !source.permanent {
                                    Divider()
                                    Button("Remove…", role: .destructive) { remove(source) }
                                        .disabled(deleting.contains(source.id))
                                }
                            }
                    }
                    .listStyle(.inset)
                    .scrollContentBackground(.hidden)
                }
                Divider()
                HStack(spacing: 4) {
                    Button {
                        adding = true
                    } label: {
                        Image(systemName: "plus")
                            .frame(width: 24, height: 22)
                            .contentShape(.rect)
                    }
                    .help("Add a source")
                    .accessibilityLabel("Add Source")

                    Divider().frame(height: 14)

                    Button {
                        if let source = selected { remove(source) }
                    } label: {
                        Image(systemName: "minus")
                            .frame(width: 24, height: 22)
                            .contentShape(.rect)
                    }
                    .help("Remove the selected source")
                    .accessibilityLabel("Remove Source")
                    .disabled((selected?.permanent ?? true) || selected.map { deleting.contains($0.id) } == true)

                    Spacer()
                }
                .buttonStyle(.borderless)
                .padding(.horizontal, 8)
                .frame(height: 40)
            }
            .frame(width: 230)
            .background(Color(nsColor: .controlBackgroundColor).opacity(0.45))

            Divider()

            Group {
                if let source = selected {
                    SourceDetail(source: source)
                        .id(source.id)
                } else {
                    VStack(spacing: 0) {
                        ContentUnavailableView(
                            "No Source Selected",
                            systemImage: "music.note.house",
                            description: Text("Select a source to see its settings.")
                        )
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        Divider()
                        Color.clear
                            .frame(height: 40)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .sheet(isPresented: $adding) {
            AddSourceSheet { id in selection = id }
        }
        .onAppear { syncSelection() }
        .onChange(of: daemon.sources) { syncSelection() }
    }

    private var selected: Source? {
        daemon.sources.first { $0.id == selection }
    }

    private func syncSelection() {
        if let selection, daemon.sources.contains(where: { $0.id == selection }) {
            return
        }
        selection = daemon.activeSource?.id ?? daemon.sources.first?.id
    }

    private func remove(_ source: Source) {
        let id = source.id
        guard !deleting.contains(id) else { return }
        ConfirmCenter.shared.ask(
            String(localized: "Remove \u{201C}\(source.name)\u{201D}?"),
            message: String(localized: "Its library and any offline downloads from it go with it. Local music files and accounts on the service stay as they are."),
            confirmTitle: String(localized: "Remove"),
            destructive: true,
            in: .settings
        ) {
            deleting.insert(id)
            Task {
                defer { deleting.remove(id) }
                let removed = await daemon.perform { try await $0.deleteSource(.with { $0.id = id }) }
                await daemon.loadSources()
                if removed != nil, selection == id {
                    selection = daemon.activeSource?.id ?? daemon.sources.first?.id
                }
            }
        }
    }
}

private struct SourceRow: View {
    let source: Source
    let selected: Bool
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        HStack(spacing: 10) {
            ServiceIcon(icon: source.service.icon, id: source.service.id, size: 15)
                .foregroundStyle(Color.legibleServiceAccent(source.service.accent, scheme: scheme))
                .frame(width: 26, height: 26)
                .background(Color(nsColor: .controlBackgroundColor), in: .rect(cornerRadius: 6, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .strokeBorder(.primary.opacity(0.10), lineWidth: 0.5)
                }
            VStack(alignment: .leading, spacing: 1) {
                Text(source.name)
                    .lineLimit(1)
                Text(source.hasDetail ? source.detail : source.service.name.string)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 4)
            if source.hasState {
                SourceStateBadge(state: source.state, onSelection: selected)
            }
            if source.active {
                Image(systemName: "checkmark")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .help("The source Kopuz plays from")
                    .accessibilityLabel("Active source")
            }
        }
        .padding(.vertical, 2)
    }
}

struct SourceStateBadge: View {
    let state: Kopuz_V1_SourceState
    var decorative = false
    var onSelection = false

    var body: some View {
        Circle()
            .fill(color)
            .frame(width: 7, height: 7)
            .overlay {
                if onSelection {
                    Circle().strokeBorder(.white.opacity(0.65), lineWidth: 0.75)
                }
            }
            .help(title)
            .accessibilityLabel(title)
            .accessibilityHidden(decorative)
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
    private struct CheckLine: Identifiable {
        let id: Int
        let outcome: Kopuz_V1_CheckOutcome
        let text: String
    }

    private var daemon: Daemon { .shared }
    @Environment(\.colorScheme) private var scheme
    let source: Source
    @State private var answers: FormAnswers
    @State private var saving = false
    @State private var signingIn = false
    @State private var authenticating = false
    @State private var signingOut = false
    @State private var testing = false
    @State private var report: [CheckLine]?
    @State private var browserAvailable = true

    private var signInKind: Kopuz_V1_SignInKind {
        source.signIn == .none || source.state == .authExpired ? source.reauth : source.signIn
    }

    init(source: Source) {
        self.source = source
        _answers = State(initialValue: FormAnswers(source.settings))
    }

    var body: some View {
        VStack(spacing: 0) {
            GroupedSettingsForm {
                Section {
                    LabeledContent("Service") {
                        HStack(spacing: 6) {
                            ServiceIcon(icon: source.service.icon, id: source.service.id, size: 16)
                                .foregroundStyle(Color.legibleServiceAccent(source.service.accent, scheme: scheme))
                            Text(source.service.name.string)
                        }
                    }
                    LabeledContent("Status") {
                        HStack(spacing: 10) {
                            if source.hasState {
                                let badge = SourceStateBadge(state: source.state, decorative: true)
                                HStack(spacing: 5) {
                                    badge
                                    if !badge.title.isEmpty {
                                        Text(badge.title)
                                    }
                                }
                            }
                            if testing {
                                ProgressView().controlSize(.small)
                            }
                            Button(testing ? "Testing…" : "Test Connection") { test() }
                                .disabled(testing)
                        }
                    }
                    if let report, !report.isEmpty {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(report) { line in
                                Label {
                                    Text(line.text)
                                        .font(.caption)
                                        .foregroundStyle(line.outcome == .failed ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
                                        .fixedSize(horizontal: false, vertical: true)
                                } icon: {
                                    Image(systemName: checkSymbol(line.outcome))
                                        .font(.caption)
                                        .foregroundStyle(checkColor(line.outcome))
                                        .accessibilityHidden(true)
                                }
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    if signInKind != .none, signInKind != .unspecified {
                        let signedIn = source.authenticated && source.state != .authExpired
                        LabeledContent {
                            if signedIn {
                                HStack(spacing: 8) {
                                    if signingOut { ProgressView().controlSize(.small) }
                                    Button("Sign Out") { confirmSignOut() }
                                        .disabled(signingOut)
                                }
                            } else {
                                HStack(spacing: 8) {
                                    if authenticating { ProgressView().controlSize(.small) }
                                    Button(authenticating ? "Signing In…" : "Sign In…") { signIn() }
                                        .disabled(authenticating || (signInKind == .browser && !browserAvailable))
                                        .task(id: "\(signInKind)-\(daemon.connected)") {
                                            guard signInKind == .browser else { return }
                                            browserAvailable = (try? await daemon.api?.canOpenBrowser(.init()).available) ?? true
                                        }
                                }
                            }
                        } label: {
                            Text("Account")
                            if !signedIn && signInKind == .browser && !browserAvailable {
                                Text("Browser unavailable")
                            }
                        }
                        if !signedIn && signInKind == .browser {
                            BrowserSessionRows(service: source.service.id, busy: authenticating) { session in
                                guard !authenticating else { return }
                                authenticating = true
                                defer { authenticating = false }
                                _ = await daemon.perform { [id = source.id] in
                                    try await $0.importBrowserSession(.with {
                                        $0.id = id
                                        $0.session = session.id
                                    })
                                }
                                await daemon.loadSources()
                            }
                        }
                    }
                }
                if source.capabilities.storageQuota || source.capabilities.uploads {
                    SourceStorage(source: source)
                }
                if !source.settings.isEmpty {
                    SchemaFields(
                        fields: source.settings,
                        answers: $answers,
                        remote: source.capabilities.browseFolders ? source : nil
                    )
                }
            }
            .contentMargins(.top, 14, for: .scrollContent)
            Divider()
            HStack(spacing: 8) {
                if source.active {
                    Label("Active Source", systemImage: "checkmark.circle.fill")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                } else {
                    Button("Use This Source") { daemon.selectSource(source.id) }
                }
                Spacer()
                if !source.settings.isEmpty {
                    if saving { ProgressView().controlSize(.small) }
                    Button("Revert") { answers = FormAnswers(source.settings) }
                        .disabled(saving || answers == FormAnswers(source.settings))
                    Button("Save") { save() }
                        .buttonStyle(.borderedProminent)
                        .keyboardShortcut(.defaultAction)
                        .disabled(saving || answers.changes(from: source.settings).isEmpty)
                }
            }
            .padding(.horizontal, 16)
            .frame(height: 40)
        }
        .onChange(of: source.settings) { old, updated in
            answers = answers.rebased(from: old, to: updated)
        }
        .sheet(isPresented: $signingIn) {
            PasswordSignIn(source: source)
        }
    }

    private func checkSymbol(_ outcome: Kopuz_V1_CheckOutcome) -> String {
        switch outcome {
        case .passed: "checkmark.circle.fill"
        case .failed: "xmark.circle.fill"
        default: "circle"
        }
    }

    private func checkColor(_ outcome: Kopuz_V1_CheckOutcome) -> Color {
        switch outcome {
        case .passed: .green
        case .failed: .red
        default: .secondary
        }
    }

    private func save() {
        saving = true
        let values = answers.changes(from: source.settings)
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
            guard !authenticating else { return }
            authenticating = true
            Task {
                defer { authenticating = false }
                _ = await daemon.perform { try await $0.authenticateSource(.with { $0.id = source.id }) }
                await daemon.loadSources()
            }
        }
    }

    private func confirmSignOut() {
        guard !signingOut else { return }
        ConfirmCenter.shared.ask(
            String(localized: "Sign out of \u{201C}\(source.name)\u{201D}?"),
            message: String(localized: "Saved credentials on this Mac will be removed."),
            confirmTitle: String(localized: "Sign Out"),
            destructive: true,
            in: .settings
        ) {
            signingOut = true
            Task {
                defer { signingOut = false }
                _ = await daemon.perform { try await $0.clearCredentials(.with { $0.id = source.id }) }
                await daemon.loadSources()
            }
        }
    }

    private func test() {
        guard !testing else { return }
        testing = true
        report = nil
        Task {
            defer { testing = false }
            if let answer = await daemon.perform({ try await $0.testSourceConnection(.with { $0.id = source.id }) }) {
                report = answer.checks.enumerated().map { index, check in
                    let step = switch check.step {
                    case .reach: String(localized: "Reach the server")
                    case .session: String(localized: "Session")
                    case .signedInPlayback: String(localized: "Playback when signed in")
                    case .anonymousPlayback: String(localized: "Playback when signed out")
                    case .playbackToken: String(localized: "Playback token")
                    default: ""
                    }
                    let text = "\(step)\(check.detail.isEmpty ? "" : ": \(check.detail)")"
                    return CheckLine(id: index, outcome: check.outcome, text: text)
                }
            }
            if await daemon.perform({ try await $0.validateSource(.with { $0.id = source.id }) }) != nil {
                await daemon.loadSources()
            }
        }
    }
}

/// A username and password for a server that asks for them.
private struct PasswordSignIn: View {
    private enum Field { case username, password }

    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    let source: Source
    var offer: SourceOffer? = nil
    var width: CGFloat = 400
    var height: CGFloat = 240
    @State private var username = ""
    @State private var password = ""
    @State private var error: String?
    @State private var busy = false
    @State private var initialized = false
    @FocusState private var focusedField: Field?

    var body: some View {
        SheetScaffold(
            verbatim: String(localized: "Sign in to \(source.name)"),
            error: error,
            busy: busy,
            width: width,
            height: height,
            minHeight: 220
        ) {
            GroupedSettingsForm {
                Section {
                    TextField("Username", text: $username, prompt: Text("Required"))
                        .textContentType(.username)
                        .autocorrectionDisabled()
                        .focused($focusedField, equals: .username)
                        .onSubmit { focusedField = .password }
                    SecureField("Password", text: $password, prompt: Text("Required"))
                        .textContentType(.password)
                        .focused($focusedField, equals: .password)
                        .onSubmit { if canSubmit { submit() } }
                }
            }
        } actions: {
            if busy { ProgressView().controlSize(.small) }
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
                .disabled(busy)
            Button("Sign In") { submit() }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .disabled(!canSubmit)
        }
        .onAppear {
            guard !initialized else { return }
            initialized = true
            if let offer {
                username = offer.username
                password = offer.password
                if canSubmit { submit() }
            } else {
                focusedField = .username
            }
        }
    }

    private var canSubmit: Bool {
        !busy && !username.trimmingCharacters(in: .whitespaces).isEmpty && !password.isEmpty
    }

    private func submit() {
        let trimmedUser = username.trimmingCharacters(in: .whitespaces)
        guard !trimmedUser.isEmpty, !password.isEmpty else { return }
        busy = true
        error = nil
        let request = Kopuz_V1_SourceLoginRequest.with {
            $0.serverID = source.id
            $0.username = trimmedUser
            $0.password = password
        }
        Task {
            defer { busy = false }
            do {
                guard let api = daemon.api else {
                    error = fluent("daemon_unreachable")
                    return
                }
                _ = try await api.loginSource(request)
                await daemon.loadSources()
                dismiss()
            } catch {
                self.error = Daemon.describe(error)
            }
        }
    }
}

/// Pick a service, answer the form it publishes, and add it; the daemon checks the answers as
/// they change and says what's missing.
struct AddSourceSheet: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme
    var offer: SourceOffer? = nil
    var added: (String) -> Void
    @State private var services: [Kopuz_V1_ServiceInfo] = []
    @State private var loadedServices = false
    @State private var loadError: String?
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
            PasswordSignIn(source: passwordSource, offer: linkedOffer, width: 520, height: 280)
        } else {
            setup
        }
    }

    private var setup: some View {
        SheetScaffold(
            verbatim: service.map { String(localized: "Add \($0.name.string)") } ?? String(localized: "Add a Source"),
            subtitle: service == nil
                ? String(localized: "Choose where your music comes from.")
                : nil,
            error: error,
            busy: busy,
            width: 520,
            height: 540
        ) {
            if let service {
                form(service)
            } else {
                picker
            }
        } actions: {
            if busy { ProgressView().controlSize(.small) }
            if service != nil {
                Button("Back") {
                    service = nil
                    problems = []
                    signIn = .none
                    touched = false
                    error = nil
                }
                .disabled(busy)
            }
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
                .disabled(busy)
            if service != nil {
                let willSignIn = (signIn == .browser && browserAvailable) || signIn == .password
                Button(willSignIn ? "Add and Sign In" : "Add") { Task { await submit() } }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(busy || (touched && !problems.isEmpty))
            }
        }
        .task(id: daemon.connected) { await loadServices() }
    }

    private func loadServices() async {
        loadedServices = false
        loadError = nil
        guard let api = daemon.api else {
            loadError = fluent("daemon_unreachable")
            loadedServices = true
            return
        }
        do {
            let list = try await api.getServices(.init())
            services = list.services
            if let offer, service == nil {
                guard let selected = services.first(where: { $0.id == offer.service }) else {
                    error = String(localized: "This music service is unavailable.")
                    loadedServices = true
                    return
                }
                choose(selected)
                linkedOffer = offer
                name = offer.values["name"] ?? ""
                answers = offer.answers(for: selected.fields)
            }
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                loadError = Daemon.describe(error)
            }
        }
        loadedServices = true
    }

    @ViewBuilder
    private var picker: some View {
        if !loadedServices && services.isEmpty {
            ProgressView()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if let loadError, services.isEmpty {
            ContentUnavailableView {
                Label("Couldn't Load Services", systemImage: "exclamationmark.triangle")
            } description: {
                Text(loadError)
            } actions: {
                Button("Try Again") { Task { await loadServices() } }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 10)], spacing: 10) {
                    ForEach(services, id: \.id) { service in
                        ServiceCardButton(service: service) { choose(service) }
                    }
                }
                .padding(18)
            }
        }
    }

    private func form(_ service: Kopuz_V1_ServiceInfo) -> some View {
        let probeable = service.fields.contains { $0.kind.tag == .url || $0.kind.tag == .directories }
        return GroupedSettingsForm {
            Section {
                LabeledContent("Service") {
                    HStack(spacing: 6) {
                        ServiceIcon(icon: service.icon, id: service.id, size: 16)
                            .foregroundStyle(Color.legibleServiceAccent(service.accent, scheme: scheme))
                        Text(service.name.string)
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
            if signIn == .browser {
                Section(fluent("browser_sessions_heading")) {
                    BrowserSessionRows(service: service.id, busy: busy) { await submit(session: $0.id) }
                }
            }
            if probeable {
                DraftTest(draft: draft).disabled(!problems.isEmpty)
            }
            let general = problems.filter { !$0.hasField }
            if touched, !general.isEmpty {
                Section {
                    ForEach(Array(general.enumerated()), id: \.offset) { _, problem in
                        Label(problem.label.string, systemImage: "exclamationmark.circle")
                            .foregroundStyle(.red)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        }
        .task(id: daemon.connected) {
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
        signIn = .none
        touched = false
        error = nil
    }

    /// Adds the source and signs in to it, with the browser session `session` when one was picked.
    /// The sheet closes once the source is added, as signing in with a browser can take minutes.
    private func submit(session: String? = nil) async {
        touched = true
        busy = true
        error = nil
        let draft = draft
        defer { busy = false }
        guard let api = daemon.api else {
            error = fluent("daemon_unreachable")
            return
        }
        do {
            let check = try await api.checkSourceDraft(draft)
            problems = check.problems
            signIn = check.signIn
            if let problem = check.problems.first {
                error = problem.label.string
                return
            }
            let source = try await api.upsertSource(draft)
            await daemon.loadSources()
            if offer == nil, daemon.activeSource == nil { daemon.selectSource(source.id) }
            added(source.id)
            if let session {
                dismiss()
                _ = await daemon.perform {
                    try await $0.importBrowserSession(.with {
                        $0.id = source.id
                        $0.session = session
                    })
                }
                await daemon.loadSources()
            } else if check.signIn == .browser, browserAvailable {
                dismiss()
                _ = await daemon.perform { try await $0.authenticateSource(.with { $0.id = source.id }) }
                await daemon.loadSources()
            } else if check.signIn == .password {
                passwordSource = source
            } else {
                dismiss()
            }
        } catch {
            self.error = Daemon.describe(error)
        }
    }
}

private struct ServiceCardButton: View {
    let service: Kopuz_V1_ServiceInfo
    let action: () -> Void
    @State private var hovering = false
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    ServiceIcon(icon: service.icon, id: service.id, size: 22)
                        .foregroundStyle(Color.legibleServiceAccent(service.accent, scheme: scheme))
                    Spacer()
                    if service.sponsored { tag(fluent("sponsored")) }
                    if service.experimental { tag(String(localized: "Beta")) }
                }
                Text(service.name.string)
                    .font(.headline)
                    .foregroundStyle(.primary)
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)
                Text(service.summary.string)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(3)
                    .multilineTextAlignment(.leading)
                Spacer(minLength: 0)
            }
            .padding(12)
            .frame(maxWidth: .infinity, minHeight: 110, maxHeight: .infinity, alignment: .topLeading)
            .contentCard(radius: 10, hovered: hovering)
            .contentShape(.rect(cornerRadius: 10, style: .continuous))
        }
        .buttonStyle(TilePressStyle())
        .onHover { hovering = $0 }
        .accessibilityElement(children: .combine)
    }

    private func tag(_ title: String) -> some View {
        Text(verbatim: title)
            .font(.caption2.bold())
            .foregroundStyle(.secondary)
            .lineLimit(1)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(.quaternary, in: .capsule)
    }
}

/// Discord, scrobblers and other services Kopuz reports to, each with the form the daemon gives it.
struct IntegrationsSettings: View {
    private var daemon: Daemon { .shared }
    @State private var integrations: [Kopuz_V1_IntegrationInfo] = []
    @State private var loaded = false

    var body: some View {
        SettingsForm {
            IntegrationControls()
            if !loaded && integrations.isEmpty {
                Section {
                    ProgressView().frame(maxWidth: .infinity)
                }
            } else {
                ForEach(integrations, id: \.id) { integration in
                    IntegrationSection(integration: integration) { await load() }
                }
            }
        }
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") { await load() }
    }

    private func load() async {
        if let list = await daemon.perform({ try await $0.getIntegrations(.init()) }) {
            integrations = list.integrations
        }
        loaded = true
    }
}

private struct IntegrationSection: View {
    private var daemon: Daemon { .shared }
    let integration: Kopuz_V1_IntegrationInfo
    var reload: () async -> Void
    @State private var answers: FormAnswers
    @State private var profiles: [Kopuz_V1_BrowserProfile] = []
    @State private var loadedProfiles = false
    @State private var disconnecting = false
    @State private var connecting = false
    @State private var saving = false

    init(integration: Kopuz_V1_IntegrationInfo, reload: @escaping () async -> Void) {
        self.integration = integration
        self.reload = reload
        _answers = State(initialValue: FormAnswers(integration.fields))
    }

    private var hasAccountConnection: Bool {
        integration.connect != .none && integration.connect != .unspecified
    }

    var body: some View {
        Section {
            LabeledContent {
                HStack(spacing: 8) {
                    if connecting { ProgressView().controlSize(.small) }
                    if hasAccountConnection && integration.configured {
                        Button("Disconnect") { disconnecting = true }
                            .disabled(connecting)
                            .confirmationDialog("Disconnect \(integration.name.string)?", isPresented: $disconnecting) {
                                Button("Disconnect", role: .destructive) {
                                    run { try await $0.clearIntegration(.with { $0.id = integration.id }) }
                                }
                            }
                    }
                    switch integration.connect {
                    case .webSignIn:
                        Button(integration.configured ? "Reconnect" : "Connect…") {
                            connect { try await $0.authenticateIntegration(.with { $0.id = integration.id }) }
                        }
                        .disabled(connecting)
                    case .browserProfile:
                        Menu(integration.configured ? "Reconnect" : "Connect") {
                            if !loadedProfiles {
                                Text("Loading browser profiles…")
                            } else if profiles.isEmpty {
                                Text("No browser profiles found")
                            } else {
                                ForEach(profiles, id: \.id) { profile in
                                    Button("\(profile.browser): \(profile.name)") {
                                        connect { try await $0.connectIntegrationFromBrowser(.with {
                                            $0.id = integration.id
                                            $0.profile = profile.id
                                        }) }
                                    }
                                }
                            }
                        }
                        .fixedSize()
                        .disabled(connecting)
                        .task(id: daemon.connected) {
                            loadedProfiles = false
                            if let list = await daemon.perform({ try await $0.getBrowserProfiles(.init()) }) {
                                profiles = list.profiles
                            }
                            loadedProfiles = true
                        }
                    default:
                        EmptyView()
                    }
                }
            } label: {
                HStack(spacing: 10) {
                    ServiceIcon(icon: integration.icon, id: integration.id, size: 15)
                        .foregroundStyle(.tint)
                        .frame(width: 26, height: 26)
                        .background(.tint.opacity(0.12), in: .rect(cornerRadius: 6, style: .continuous))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(integration.name.string)
                        if hasAccountConnection {
                            HStack(spacing: 5) {
                                Circle()
                                    .fill(integration.configured ? Color.green : Color.secondary.opacity(0.45))
                                    .frame(width: 6, height: 6)
                                    .accessibilityHidden(true)
                                Text(integration.configured ? "Connected" : "Not connected")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
            if !integration.fields.isEmpty {
                ForEach(integration.fields.filter(answers.visible), id: \.key) { field in
                    SchemaField(field: field, value: $answers[field.key], problem: nil, remote: nil)
                }
                let values = answers.changes(from: integration.fields)
                if !values.isEmpty {
                    HStack {
                        Spacer()
                        if saving { ProgressView().controlSize(.small) }
                        Button("Revert") { answers = FormAnswers(integration.fields) }
                            .disabled(saving)
                        Button("Save") { save(values) }
                            .buttonStyle(.borderedProminent)
                            .disabled(saving)
                    }
                }
            }
        }
        .onChange(of: integration.fields) { old, updated in
            answers = answers.rebased(from: old, to: updated)
        }
    }

    private func save(_ values: [Kopuz_V1_FieldValue]) {
        guard !saving else { return }
        saving = true
        Task {
            defer { saving = false }
            let stored = await daemon.perform { try await $0.setIntegrationSettings(.with {
                $0.id = integration.id
                $0.values = values
            }) }
            // A saved secret leaves the fields as they were, so nothing else would clear it.
            if let stored { answers = FormAnswers(stored.fields) }
            await reload()
        }
    }

    private func connect(_ call: @escaping @Sendable (KopuzClient) async throws -> Kopuz_V1_IntegrationInfo) {
        guard !connecting else { return }
        connecting = true
        Task {
            _ = await daemon.perform(call)
            connecting = false
            await reload()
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
