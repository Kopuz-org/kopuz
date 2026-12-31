import AppKit
import KopuzProto
import SwiftUI

extension Kopuz_V1_Config {
    /// Keep in step with config::is_public_hub, including its empty URL default.
    var usesPublicHub: Bool {
        let value = hubURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !value.isEmpty else { return true }
        guard var host = URL(string: value)?.host?.lowercased() else { return false }
        while host.last == "." { host.removeLast() }
        return host == "public-sync.kopuz.moe"
    }

    var allowsRemoteControl: Bool {
        usesPublicHub ? hubPublicRemoteControlEnabled : (!hasHubRemoteControlEnabled || hubRemoteControlEnabled)
    }
}

struct HubControls: View {
    private var preferences: Preferences { .shared }

    var body: some View {
        let config = preferences.config
        let syncLock = preferences.lock(.hubSyncEnabled)
        Toggle(isOn: preferences.binding(\.hubSyncEnabled) { .hubSyncEnabled($0) }) {
            Text(fluent("hub_sync_enabled"))
            if let syncLock { LockNote(text: syncLock) }
        }
        .disabled(syncLock != nil)

        if config.usesPublicHub {
            let remoteLock = preferences.lock(.hubPublicRemoteControlEnabled)
            Toggle(isOn: preferences.binding(\.hubPublicRemoteControlEnabled) { .hubPublicRemoteControlEnabled($0) }) {
                Text(fluent("hub_remote_control_enabled"))
                if let remoteLock { LockNote(text: remoteLock) }
            }
            .disabled(remoteLock != nil)
        } else {
            let remoteLock = preferences.lock(.hubRemoteControlEnabled)
            Toggle(isOn: Binding(
                get: { !config.hasHubRemoteControlEnabled || config.hubRemoteControlEnabled },
                set: { value in preferences.edit(.hubRemoteControlEnabled(value)) { $0.hubRemoteControlEnabled = value } }
            )) {
                Text(fluent("hub_remote_control_enabled"))
                if let remoteLock { LockNote(text: remoteLock) }
            }
            .disabled(remoteLock != nil)
        }
    }
}

/// The Kopuz Hub account and the Jam room this device is in, kept where menus can see them.
@MainActor
@Observable
final class Hub {
    static let shared = Hub()

    private(set) var status: Kopuz_V1_HubStatus?
    private(set) var error: String?
    private(set) var jam = Kopuz_V1_JamStatus()
    @ObservationIgnored private var refreshing = false
    @ObservationIgnored private var stale = false

    var signedIn: Bool { status?.signedIn == true }
    var canUseJam: Bool { signedIn && !Preferences.shared.config.usesPublicHub }
    var room: Kopuz_V1_JamRoomState? { jam.hasActive ? jam.active : nil }

    /// Load without holding up the caller. Calls that arrive during a load share one more after it.
    func refresh() {
        stale = true
        guard !refreshing else { return }
        refreshing = true
        Task {
            while stale {
                stale = false
                await load()
            }
            refreshing = false
        }
    }

    func load() async {
        guard let api = Daemon.shared.api else { return }
        do {
            status = try await api.getHubStatus(.init())
            error = nil
            await loadJam()
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                self.error = Daemon.describe(error)
            }
        }
    }

    func loadJam() async {
        let available = canUseJam
        Shell.shared.validateJam(available: available)
        guard available, let api = Daemon.shared.api else {
            jam = .init()
            return
        }
        if let answer = try? await api.getJamStatus(.init()) {
            jam = answer
        }
    }

    func enqueue(_ keys: [String], next: Bool = false) {
        guard !keys.isEmpty else { return }
        Task {
            let done = await Daemon.shared.perform { try await $0.jamEnqueue(.with {
                $0.trackKeys = keys
                $0.playNext = next
            }) }
            if done != nil {
                Daemon.shared.raise(Notice(level: .info, text: String(localized: "Added to the Jam")))
                await loadJam()
            }
        }
    }
}

extension Kopuz_V1_JamControlPolicy {
    var title: LocalizedStringKey {
        switch self {
        case .everyone: "Everyone controls playback"
        case .hostOnly: "Only the host controls anything"
        default: "Host controls playback, everyone adds songs"
        }
    }

    var shortTitle: LocalizedStringKey {
        switch self {
        case .everyone: "Everyone"
        case .hostOnly: "Host Only"
        default: "Shared Queue"
        }
    }
}

struct AccountSettings: View {
    private var daemon: Daemon { .shared }
    private var hub: Hub { .shared }
    private var preferences: Preferences { .shared }
    @Environment(\.openWindow) private var openWindow
    @State private var hubURL = ""
    @State private var savingHubURL = false
    @State private var hubURLRefused: (text: String, reason: String)?
    @FocusState private var hubURLFocused: Bool

    var body: some View {
        let config = preferences.config
        let central = config.usesPublicHub
        let hubLock = preferences.lock(.hubURL)
        let savedHubURL = config.hasHubURL ? config.hubURL : ""
        let dirtyHubURL = hubURL != savedHubURL

        SettingsForm {
            Section {
                LabeledContent {
                    HStack(spacing: 8) {
                        TextField("Server", text: $hubURL, prompt: Text(verbatim: "https://public-sync.kopuz.moe"))
                            .textFieldStyle(.roundedBorder)
                            .labelsHidden()
                            .textContentType(.URL)
                            .autocorrectionDisabled()
                            .frame(width: 240)
                            .focused($hubURLFocused)
                            .disabled(hubLock != nil || savingHubURL)
                            .onSubmit { commitHubURL(retry: true) }
                        if savingHubURL {
                            ProgressView().controlSize(.small)
                        }
                        Button("Apply") { commitHubURL(retry: true) }
                            .buttonStyle(.borderedProminent)
                            .disabled(!dirtyHubURL || savingHubURL || hubLock != nil)
                    }
                } label: {
                    Text("Server")
                    if let hubLock {
                        LockNote(text: hubLock)
                    }
                    if let hubURLRefused, hubURLRefused.text == hubURL {
                        Label(hubURLRefused.reason, systemImage: "exclamationmark.circle.fill")
                            .font(.caption)
                            .foregroundStyle(.red)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            } header: {
                Text(central ? fluent("hub_public_title") : "Kopuz Hub")
            } footer: {
                if central {
                    Text(fluent("hub_public_description"))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }

            if let error = hub.error {
                Section {
                    HStack(spacing: 12) {
                        Label(error, systemImage: "exclamationmark.triangle.fill")
                            .foregroundStyle(.red)
                            .fixedSize(horizontal: false, vertical: true)
                        Spacer(minLength: 8)
                        Button("Retry") { Task { await hub.load() } }
                    }
                }
            }

            if let status = hub.status {
                if status.signedIn {
                    SignedInSections(status: status)
                    if !central {
                        HubPasskeys()
                        Section {
                            LabeledContent {
                                Button("Open Jam") {
                                    openWindow(id: "main")
                                    Shell.shared.openJam()
                                }
                            } label: {
                                Text("Jam")
                                if let room = hub.room {
                                    Text(room.name.isEmpty ? String(localized: "In room \(room.inviteCode)") : "\(room.name) (\(room.inviteCode))")
                                } else {
                                    Text("Listen together in the Jam inspector panel.")
                                }
                            }
                        } header: {
                            Text("Listen Together")
                        }
                    }
                } else {
                    HubSignIn()
                }
            } else if hub.error == nil {
                Section {
                    ProgressView().frame(maxWidth: .infinity)
                }
            }
        }
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") {
            if !hubURLFocused {
                hubURL = preferences.config.hasHubURL ? preferences.config.hubURL : ""
            }
            await hub.load()
        }
        .onChange(of: preferences.view?.revision) {
            if !hubURLFocused {
                hubURL = preferences.config.hasHubURL ? preferences.config.hubURL : ""
            }
        }
    }

    private func commitHubURL(retry: Bool = false) {
        let current = preferences.config.hasHubURL ? preferences.config.hubURL : ""
        let value = hubURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard value != current,
              retry || value != hubURLRefused?.text,
              preferences.lock(.hubURL) == nil else { return }
        savingHubURL = true
        let saved = preferences.edit(.hubURL(value)) { $0.hubURL = value }
        Task {
            hubURLRefused = await saved.value.map { (value, $0) }
            savingHubURL = false
            await hub.load()
        }
    }
}

private struct HubSignIn: View {
    private var daemon: Daemon { .shared }
    @State private var creating = false
    @State private var email = ""
    @State private var password = ""
    @State private var name = ""
    @State private var working = false
    @State private var error: String?
    @State private var provider = ""
    @State private var sso: Task<Void, Never>?
    @State private var lookupFailure: String?
    @State private var lookups = 0

    private var trimmedEmail: String { email.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var trimmedName: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        Section {
            HStack {
                Spacer()
                Picker("Account", selection: $creating) {
                    Text("Sign In").tag(false)
                    Text("Create Account").tag(true)
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .frame(maxWidth: 280)
                Spacer()
            }
            if creating {
                TextField("Name", text: $name, prompt: Text("Display name"))
                    .textContentType(.name)
                    .disabled(working)
            }
            TextField("Email", text: $email, prompt: Text(verbatim: "you@example.com"))
                .textContentType(.username)
                .autocorrectionDisabled()
                .disabled(working)
            SecureField("Password", text: $password, prompt: Text("Required"))
                .textContentType(creating ? .newPassword : .password)
                .disabled(working)
                .onSubmit(submit)
            if let error {
                Label(error, systemImage: "exclamationmark.circle.fill")
                    .foregroundStyle(.red)
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Spacer()
                if working { ProgressView().controlSize(.small) }
                Button(creating ? "Create Account" : "Sign In", action: submit)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(working || trimmedEmail.isEmpty || password.isEmpty || (creating && trimmedName.isEmpty))
            }
            if !provider.isEmpty {
                Button(action: signInWithSSO) {
                    Text(fluent("hub_continue_with", ["provider": provider]))
                        .frame(maxWidth: .infinity)
                }
                .disabled(working)
            }
            if let lookupFailure {
                Label(lookupFailure, systemImage: "exclamationmark.circle.fill")
                    .foregroundStyle(.red)
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
                Button(fluent("retry")) { lookups += 1 }
            }
        } header: {
            Text("Account")
        } footer: {
            if !Preferences.shared.config.usesPublicHub {
                Text("An account syncs your favorites, playlists and history between devices, and lets you listen together in a Jam.")
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .onChange(of: creating) { error = nil }
        .task(id: "\(daemon.connected)-\(Hub.shared.status?.hubURL ?? "")-\(lookups)") {
            sso?.cancel()
            provider = ""
            lookupFailure = nil
            guard let api = daemon.api else { return }
            do {
                provider = try await api.getHubSsoProvider(.init()).displayName
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error) {
                    lookupFailure = Daemon.describe(error)
                }
            }
        }
    }

    /// Leaves the form usable, so a closed browser tab is retried by clicking again.
    private func signInWithSSO() {
        guard let api = daemon.api else {
            error = fluent("daemon_unreachable")
            return
        }
        sso?.cancel()
        error = nil
        sso = Task {
            do {
                _ = try await api.hubSsoLogin(.init())
                await Hub.shared.load()
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error) {
                    self.error = Daemon.describe(error)
                }
            }
        }
    }

    private func submit() {
        let email = trimmedEmail
        let name = trimmedName
        guard !working, !email.isEmpty, !password.isEmpty, (!creating || !name.isEmpty) else { return }
        let (password, creating) = (password, creating)
        sso?.cancel()
        run {
            if creating {
                try await $0.hubRegister(.with {
                    $0.email = email
                    $0.password = password
                    $0.displayName = name
                })
            } else {
                try await $0.hubLogin(.with {
                    $0.email = email
                    $0.password = password
                })
            }
        }
    }

    private func run(_ call: @escaping @Sendable (KopuzClient) async throws -> Kopuz_V1_HubAuthResult) {
        guard let api = daemon.api else {
            error = fluent("daemon_unreachable")
            return
        }
        working = true
        error = nil
        Task {
            do {
                _ = try await call(api)
                password = ""
                await Hub.shared.load()
            } catch {
                self.error = Daemon.describe(error)
            }
            working = false
        }
    }
}

private struct SignedInSections: View {
    private var daemon: Daemon { .shared }
    let status: Kopuz_V1_HubStatus
    @State private var devices: [Kopuz_V1_HubDeviceInfo] = []
    @State private var devicesLoaded = false
    @State private var devicesError: String?
    @State private var sync: Kopuz_V1_HubSyncStatus?
    @State private var syncError: String?
    @State private var key: Kopuz_V1_HubAccountKeyStatus?
    @State private var keyLoaded = false
    @State private var keyError: String?
    @State private var importing = false
    @State private var signingOut = false
    @State private var syncingNow = false
    @State private var creatingKey = false
    @State private var exportingKey = false
    @State private var revokingIDs: Set<String> = []

    var body: some View {
        Section("Account") {
            HStack(spacing: 12) {
                Artwork(
                    url: status.user.avatarURL.isEmpty ? nil : URL(string: status.user.avatarURL),
                    symbol: "person.crop.circle.fill",
                    size: 40
                )
                .cover(40, circle: true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(status.user.displayName.isEmpty ? status.user.email : status.user.displayName)
                        .font(.headline)
                        .lineLimit(1)
                    if !status.user.displayName.isEmpty && status.user.displayName != status.user.email {
                        Text(status.user.email)
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 8)
                if signingOut { ProgressView().controlSize(.small) }
                Button("Sign Out", action: confirmSignOut)
                    .disabled(signingOut)
            }
            LabeledContent("Connected Server") {
                Text(status.hubURL)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .textSelection(.enabled)
            }
        }

        Section("Sync") {
            HubControls()
            if let syncError {
                HStack(spacing: 12) {
                    Label(syncError, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 8)
                    Button("Retry") { Task { await loadSync() } }
                }
            } else if let sync {
                LabeledContent("Status") {
                    HStack(spacing: 10) {
                        if sync.syncing || syncingNow {
                            ProgressView().controlSize(.small)
                        } else {
                            HStack(spacing: 5) {
                                Circle()
                                    .fill(!sync.enabled ? Color.secondary.opacity(0.45) : (sync.connected ? Color.green : Color.orange))
                                    .frame(width: 7, height: 7)
                                    .accessibilityHidden(true)
                                Text(syncState(sync))
                            }
                        }
                        Button("Sync Now") { syncNow() }
                            .disabled(syncingNow || !sync.enabled || sync.syncing)
                    }
                }
                if sync.lastSyncedAtUnix > 0 {
                    LabeledContent("Last Synced") {
                        Text(Date(timeIntervalSince1970: TimeInterval(sync.lastSyncedAtUnix)).formatted(.relative(presentation: .named)))
                            .foregroundStyle(.secondary)
                    }
                }
                if sync.pendingOps > 0 {
                    LabeledContent("Waiting to Send", value: "\(sync.pendingOps)")
                }
                if sync.hasLastError {
                    Label(sync.lastError, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                        .fixedSize(horizontal: false, vertical: true)
                }
            } else {
                LabeledContent("Status") {
                    ProgressView().controlSize(.small)
                }
            }
        }

        Section("Account Key") {
            if let keyError {
                HStack(spacing: 12) {
                    Label(keyError, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 8)
                    Button("Retry") { Task { await loadKey() } }
                }
            } else if !keyLoaded {
                ProgressView().frame(maxWidth: .infinity)
            } else if let key, key.present {
                LabeledContent("Fingerprint") {
                    Text(key.fingerprint)
                        .font(.body.monospaced())
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .textSelection(.enabled)
                }
                LabeledContent("Recovery Code") {
                    HStack(spacing: 8) {
                        if exportingKey { ProgressView().controlSize(.small) }
                        Button("Import…") { importing = true }
                            .disabled(exportingKey)
                        Button("Copy Recovery Code") { copyRecoveryCode() }
                            .disabled(exportingKey)
                    }
                }
            } else {
                Text(Preferences.shared.config.usesPublicHub ? fluent("hub_public_key_missing")
                     : "Your account key encrypts what syncs. Create one on your first device, then import its recovery code on the others.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                LabeledContent("Key") {
                    HStack(spacing: 8) {
                        if creatingKey { ProgressView().controlSize(.small) }
                        Button("Import…") { importing = true }
                            .disabled(creatingKey)
                        Button("Create Key") { createKey() }
                            .buttonStyle(.borderedProminent)
                            .disabled(creatingKey)
                    }
                }
            }
        }

        Section("Devices") {
            if let devicesError {
                HStack(spacing: 12) {
                    Label(devicesError, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 8)
                    Button("Retry") { Task { await loadDevices() } }
                }
            } else if !devicesLoaded {
                ProgressView().frame(maxWidth: .infinity)
            } else if devices.isEmpty {
                Text(fluent("hub_no_devices")).foregroundStyle(.secondary)
            } else {
                ForEach(devices, id: \.deviceID) { device in
                    HStack(spacing: 10) {
                        Image(systemName: symbol(device.platform))
                            .foregroundStyle(.secondary)
                            .frame(width: 22)
                            .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(device.name)
                                .lineLimit(1)
                            Group {
                                if device.isCurrent {
                                    Text("This device")
                                } else if device.lastSeenAtUnix > 0 {
                                    Text("Seen \(Date(timeIntervalSince1970: TimeInterval(device.lastSeenAtUnix)).formatted(.relative(presentation: .named)))")
                                }
                            }
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        }
                        Spacer(minLength: 8)
                        if !device.isCurrent {
                            if revokingIDs.contains(device.deviceID) {
                                ProgressView().controlSize(.small)
                            } else {
                                Button("Remove", role: .destructive) { confirmRevoke(device) }
                            }
                        }
                    }
                }
            }
        }
        .sheet(isPresented: $importing) {
            ImportAccountKeySheet(replacingExisting: key?.present == true) { imported in
                key = imported
                keyLoaded = true
                keyError = nil
                if sync?.enabled == true {
                    Task { await loadSync() }
                }
            }
        }
        .task(id: "\(Preferences.shared.config.hubURL)-\(status.user.userID)") {
            await loadAll()
            while !Task.isCancelled {
                do { try await Task.sleep(for: .seconds(5)) } catch { return }
                guard !Task.isCancelled else { return }
                await loadSync()
            }
        }
    }

    private func syncState(_ sync: Kopuz_V1_HubSyncStatus) -> String {
        if !sync.enabled { return String(localized: "Off") }
        return sync.connected ? String(localized: "Connected") : String(localized: "Not Connected")
    }

    private func symbol(_ platform: String) -> String {
        switch platform.lowercased() {
        case let name where name.contains("mac"): "laptopcomputer"
        case let name where name.contains("android") || name.contains("ios"): "iphone"
        case let name where name.contains("web"): "globe"
        default: "desktopcomputer"
        }
    }

    private func loadAll() async {
        async let k: Void = loadKey()
        async let s: Void = loadSync()
        async let d: Void = loadDevices()
        _ = await (k, s, d)
    }

    private func loadKey() async {
        guard let api = daemon.api else {
            keyError = fluent("daemon_unreachable")
            keyLoaded = true
            return
        }
        do {
            key = try await api.getHubAccountKeyStatus(.init())
            keyError = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                keyError = Daemon.describe(error)
            }
        }
        keyLoaded = true
    }

    private func loadSync() async {
        guard let api = daemon.api else {
            syncError = fluent("daemon_unreachable")
            return
        }
        do {
            sync = try await api.getHubSyncStatus(.init())
            syncError = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                syncError = Daemon.describe(error)
            }
        }
    }

    private func loadDevices() async {
        guard let api = daemon.api else {
            devicesError = fluent("daemon_unreachable")
            devicesLoaded = true
            return
        }
        do {
            devices = try await api.hubListDevices(.init()).devices
            devicesError = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                devicesError = Daemon.describe(error)
            }
        }
        devicesLoaded = true
    }

    private func syncNow() {
        guard !syncingNow else { return }
        syncingNow = true
        Task {
            defer { syncingNow = false }
            if let answer = await daemon.perform({ try await $0.hubSyncNow(.init()) }) {
                sync = answer
                syncError = nil
            }
        }
    }

    private func createKey() {
        guard !creatingKey else { return }
        creatingKey = true
        Task {
            defer { creatingKey = false }
            if let answer = await daemon.perform({ try await $0.createHubAccountKey(.init()) }) {
                key = answer
                keyLoaded = true
                keyError = nil
            }
        }
    }

    private func copyRecoveryCode() {
        guard !exportingKey else { return }
        exportingKey = true
        Task {
            defer { exportingKey = false }
            guard let answer = await daemon.perform({ try await $0.exportHubAccountKey(.init()) }) else { return }
            // The code opens everything that syncs: keep it off other devices' shared clipboard
            // and out of clipboard histories.
            let board = NSPasteboard.general
            board.prepareForNewContents(with: .currentHostOnly)
            board.setString(answer.recoveryCode, forType: .string)
            board.setString("", forType: .init("org.nspasteboard.ConcealedType"))
            daemon.raise(Notice(level: .info, text: String(localized: "Recovery code copied")))
        }
    }

    private func confirmRevoke(_ device: Kopuz_V1_HubDeviceInfo) {
        let id = device.deviceID
        guard !revokingIDs.contains(id) else { return }
        ConfirmCenter.shared.ask(
            String(localized: "Remove \u{201C}\(device.name)\u{201D}?"),
            message: String(localized: "\(device.name) will be signed out of the Hub."),
            confirmTitle: String(localized: "Remove"),
            destructive: true,
            in: .settings
        ) {
            revokingIDs.insert(id)
            Task {
                defer { revokingIDs.remove(id) }
                _ = await daemon.perform { try await $0.hubRevokeDevice(.with { $0.deviceID = id }) }
                await loadDevices()
            }
        }
    }

    private func confirmSignOut() {
        guard !signingOut else { return }
        let user = status.user.userID
        ConfirmCenter.shared.ask(
            String(localized: "Sign out of Kopuz Hub?"),
            message: String(localized: "Sync and remote features pause on this Mac until you sign in again."),
            confirmTitle: String(localized: "Sign Out"),
            destructive: true,
            in: .settings
        ) {
            signingOut = true
            Task {
                defer { signingOut = false }
                _ = await daemon.perform { try await $0.hubLogout(.with { $0.userID = user }) }
                await Hub.shared.load()
            }
        }
    }
}

private struct ImportAccountKeySheet: View {
    let replacingExisting: Bool
    let onImported: (Kopuz_V1_HubAccountKeyStatus) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var code = ""
    @State private var confirmedReplace = false
    @State private var busy = false
    @State private var error: String?

    private var trimmedCode: String {
        code.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var canSubmit: Bool {
        !busy && !trimmedCode.isEmpty && (!replacingExisting || confirmedReplace)
    }

    var body: some View {
        SheetScaffold(
            title: "Import Account Key",
            subtitle: replacingExisting
                ? String(localized: "Save your current recovery code first. Importing replaces this device’s key.")
                : String(localized: "Paste the recovery code from a device that already has the key."),
            error: error,
            busy: busy,
            width: 440,
            height: replacingExisting ? 300 : 220,
            minHeight: 210
        ) {
            GroupedSettingsForm {
                Section {
                    SecureField("Recovery code", text: $code, prompt: Text("Paste recovery code"))
                        .onSubmit { if canSubmit, !replacingExisting { submit() } }
                }
                if replacingExisting {
                    Section {
                        Toggle(isOn: $confirmedReplace) {
                            Text("Replace this device’s current account key")
                            Text("Without your current recovery code, anything encrypted only with the old key cannot be recovered.")
                        }
                    }
                }
            }
        } actions: {
            if busy { ProgressView().controlSize(.small) }
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
                .disabled(busy)
            Button(replacingExisting ? "Replace Key" : "Import", role: replacingExisting ? .destructive : nil) {
                submit()
            }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(replacingExisting ? nil : KeyboardShortcut.defaultAction)
            .disabled(!canSubmit)
        }
    }

    private func submit() {
        let code = trimmedCode
        guard !code.isEmpty else { return }
        busy = true
        error = nil
        Task {
            defer { busy = false }
            guard let api = Daemon.shared.api else {
                error = fluent("daemon_unreachable")
                return
            }
            do {
                let imported = try await api.importHubAccountKey(.with {
                    $0.recoveryCode = code
                    $0.replace = replacingExisting
                })
                if Preferences.shared.config.hubSyncEnabled {
                    _ = try? await api.hubSyncNow(.init())
                }
                onImported(imported)
                dismiss()
            } catch {
                self.error = Daemon.describe(error)
            }
        }
    }
}

private struct HubPasskeys: View {
    @State private var keys: [Kopuz_V1_HubPasskeyInfo] = []
    @State private var loaded = false
    @State private var removingIDs: Set<String> = []
    @State private var error: String?

    var body: some View {
        Section(fluent("hub_passkeys")) {
            if let error {
                HStack(spacing: 12) {
                    Label(error, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 8)
                    Button("Retry") { Task { await load() } }
                }
            } else if !loaded {
                ProgressView().frame(maxWidth: .infinity)
            } else if keys.isEmpty {
                Text(fluent("hub_no_passkeys")).foregroundStyle(.secondary)
            } else {
                ForEach(keys, id: \.id) { key in
                    LabeledContent(key.name.isEmpty ? String(localized: "Passkey") : key.name) {
                        if removingIDs.contains(key.id) {
                            ProgressView().controlSize(.small)
                        } else {
                            Button("Remove…", role: .destructive) { confirmRemove(key) }
                        }
                    }
                }
            }
        }
        .task(id: Hub.shared.status?.hubURL) { await load() }
    }

    private func confirmRemove(_ key: Kopuz_V1_HubPasskeyInfo) {
        let id = key.id
        guard !removingIDs.contains(id) else { return }
        ConfirmCenter.shared.ask(
            String(localized: "Remove this passkey?"),
            message: key.name,
            confirmTitle: String(localized: "Remove"),
            destructive: true,
            in: .settings
        ) {
            removingIDs.insert(id)
            Task {
                defer { removingIDs.remove(id) }
                do {
                    _ = try await Daemon.shared.api?.hubDeletePasskey(.with { $0.passkeyID = id })
                    await load()
                } catch {
                    self.error = Daemon.describe(error)
                }
            }
        }
    }

    private func load() async {
        guard let api = Daemon.shared.api else {
            error = fluent("daemon_unreachable")
            loaded = true
            return
        }
        do {
            keys = try await api.hubListPasskeys(.init()).passkeys
            error = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                self.error = Daemon.describe(error)
            }
        }
        loaded = true
    }
}

/// Listening together, in the inspector.
struct JamPane: View {
    private enum SetupMode: Int, CaseIterable { case join, start }

    private var daemon: Daemon { .shared }
    private var hub: Hub { .shared }
    @Environment(\.openSettings) private var openSettings
    @State private var mode: SetupMode = .join
    @State private var name = ""
    @State private var policy: Kopuz_V1_JamControlPolicy = .hostTransportSharedQueue
    @State private var seed = true
    @State private var code = ""
    @State private var starting = false
    @State private var joining = false
    @State private var leaveRequest: ConfirmRequest?
    @State private var leaving = false
    @State private var mutatingEntry: String?

    var body: some View {
        let central = Preferences.shared.config.usesPublicHub
        Group {
            if !daemon.connected {
                ContentUnavailableView(
                    "Kopuz Isn't Running",
                    systemImage: "bolt.horizontal.circle",
                    description: Text("Jam is available once Kopuz connects.")
                )
            } else if central || !hub.signedIn {
                ContentUnavailableView {
                    Label("Listen Together in a Jam", systemImage: "person.2.wave.2")
                } description: {
                    Text(central
                         ? "Jam requires a self-hosted Kopuz Hub server. Configure one in Account Settings."
                         : "Sign in to your Kopuz Hub account to start or join a Jam.")
                } actions: {
                    Button("Account Settings…") {
                        UserDefaults.standard.set("account", forKey: "settings.tab")
                        openSettings()
                    }
                }
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 16) {
                        if hub.jam.hasLastError {
                            Label(hub.jam.lastError, systemImage: "exclamationmark.triangle.fill")
                                .font(.callout)
                                .foregroundStyle(.orange)
                                .fixedSize(horizontal: false, vertical: true)
                                .padding(10)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentCard(radius: 10)
                        }
                        if let room = hub.room {
                            activeRoom(room)
                        } else {
                            lobby
                        }
                    }
                    .padding(14)
                }
            }
        }
        .task(id: "\(daemon.connected)-\(hub.room?.roomID ?? "")") {
            guard daemon.connected else { return }
            await hub.loadJam()
            while !Task.isCancelled, hub.room != nil {
                do { try await Task.sleep(for: .seconds(3)) } catch { return }
                guard !Task.isCancelled else { return }
                await hub.loadJam()
            }
        }
    }

    private func activeRoom(_ room: Kopuz_V1_JamRoomState) -> some View {
        let canEditQueue = room.isHost || room.policy != .hostOnly
        let canControl = room.isHost || room.policy == .everyone

        return VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(room.name.isEmpty ? String(localized: "Jam") : room.name)
                        .font(.headline)
                        .lineLimit(1)
                    Spacer(minLength: 8)
                    HStack(spacing: 5) {
                        Circle()
                            .fill(hub.jam.connected ? Color.green : Color.orange)
                            .frame(width: 7, height: 7)
                            .accessibilityHidden(true)
                        Text(hub.jam.connected ? "Connected" : "Reconnecting…")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    .fixedSize()
                }

                HStack(spacing: 8) {
                    Text(room.inviteCode)
                        .font(.callout.monospaced())
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                        .truncationMode(.middle)
                        .textSelection(.enabled)
                    Spacer(minLength: 6)
                    Button("Copy", systemImage: "doc.on.doc") {
                        copyInvite(room)
                    }
                    .controlSize(.small)
                    .fixedSize()
                    .accessibilityLabel("Copy Invite")
                    .help("Copy invite link or code")
                }

                Divider()

                VStack(alignment: .leading, spacing: 4) {
                    Text(room.policy.title)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                    if !room.members.isEmpty {
                        Text(room.members.map { $0.isHost ? "\($0.displayName) (\(String(localized: "host")))" : $0.displayName }.joined(separator: ", "))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }

                HStack {
                    if leaving { ProgressView().controlSize(.small) }
                    Spacer()
                    Button(room.isHost ? "End Jam" : "Leave Jam", role: .destructive) { confirmLeave(room) }
                        .controlSize(.small)
                        .disabled(leaving)
                        .confirmDialog($leaveRequest)
                }
            }
            .padding(12)
            .contentCard(radius: 10)

            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    Text("Jam Queue")
                        .font(.subheadline.weight(.semibold))
                        .lineLimit(1)
                    Spacer(minLength: 6)
                    if canEditQueue {
                        Button("Add Current") {
                            if let key = daemon.track?.key { hub.enqueue([key]) }
                        }
                        .controlSize(.small)
                        .fixedSize()
                        .disabled(daemon.track == nil)
                    }
                }

                if room.playback.queue.isEmpty {
                    Text("Nothing queued")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .center)
                        .padding(.vertical, 20)
                } else {
                    LazyVStack(alignment: .leading, spacing: 4) {
                        ForEach(Array(room.playback.queue.enumerated()), id: \.element.entryID) { index, entry in
                            let current = index == Int(room.playback.currentIndex)
                            let busy = mutatingEntry == entry.entryID
                            let subtitle = [entry.artist, entry.addedByName].filter { !$0.isEmpty }.joined(separator: " · ")
                            HStack(spacing: 8) {
                                Image(systemName: current ? (room.playback.playing ? "speaker.wave.2.fill" : "pause.fill") : "music.note")
                                    .font(.caption)
                                    .foregroundStyle(current ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                                    .frame(width: 18)
                                    .accessibilityHidden(true)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(entry.title)
                                        .font(.callout)
                                        .lineLimit(1)
                                    if !subtitle.isEmpty {
                                        Text(subtitle)
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                            .lineLimit(1)
                                    }
                                }
                                Spacer(minLength: 4)
                                if busy {
                                    ProgressView()
                                        .controlSize(.mini)
                                        .frame(width: 22, height: 22)
                                } else {
                                    HStack(spacing: 2) {
                                        if canControl {
                                            Button {
                                                jump(to: index, entryID: entry.entryID)
                                            } label: {
                                                Image(systemName: "play.fill")
                                                    .foregroundStyle(.secondary)
                                                    .frame(width: 22, height: 22)
                                                    .contentShape(.rect)
                                            }
                                            .buttonStyle(.borderless)
                                            .help("Play \(entry.title)")
                                            .accessibilityLabel("Play \(entry.title)")
                                        }
                                        if canEditQueue {
                                            Button {
                                                remove(entry)
                                            } label: {
                                                Image(systemName: "xmark.circle.fill")
                                                    .foregroundStyle(.secondary)
                                                    .frame(width: 22, height: 22)
                                                    .contentShape(.rect)
                                            }
                                            .buttonStyle(.borderless)
                                            .help("Remove \(entry.title)")
                                            .accessibilityLabel("Remove \(entry.title)")
                                        }
                                    }
                                }
                            }
                            .padding(.horizontal, 8)
                            .padding(.vertical, 5)
                            .background(current ? AnyShapeStyle(.quaternary.opacity(0.6)) : AnyShapeStyle(.clear), in: .rect(cornerRadius: 6))
                        }
                    }
                }
            }
        }
    }

    private var lobby: some View {
        VStack(alignment: .leading, spacing: 14) {
            Picker("Jam", selection: $mode) {
                Text("Join").tag(SetupMode.join)
                Text("Start").tag(SetupMode.start)
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            if mode == .join {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Join with an Invite Code")
                        .font(.subheadline.weight(.semibold))
                    TextField("Invite Code", text: $code, prompt: Text("e.g. ABCD1234"))
                        .textFieldStyle(.roundedBorder)
                        .autocorrectionDisabled()
                        .disabled(joining)
                        .onSubmit(joinRoom)
                    HStack {
                        Spacer()
                        if joining { ProgressView().controlSize(.small) }
                        Button("Join Jam", action: joinRoom)
                            .chromeButton(prominent: true)
                            .disabled(joining || code.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }
                .padding(12)
                .contentCard(radius: 10)
            } else {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Start a New Jam")
                        .font(.subheadline.weight(.semibold))
                    TextField("Room Name", text: $name, prompt: Text("Room name (optional)"))
                        .textFieldStyle(.roundedBorder)
                        .disabled(starting)
                    VStack(alignment: .leading, spacing: 4) {
                        Picker("Control", selection: $policy) {
                            ForEach([Kopuz_V1_JamControlPolicy.hostTransportSharedQueue, .everyone, .hostOnly], id: \.self) {
                                Text($0.shortTitle).tag($0)
                            }
                        }
                        .disabled(starting)
                        Text(policy.title)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    Toggle("Start with my queue", isOn: $seed)
                        .disabled(starting)
                    HStack {
                        Spacer()
                        if starting { ProgressView().controlSize(.small) }
                        Button("Start Jam", action: startRoom)
                            .chromeButton(prominent: true)
                            .disabled(starting)
                    }
                }
                .padding(12)
                .contentCard(radius: 10)
            }

            Text("Everyone hears the same queue in sync, streamed from their own music source.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func copyInvite(_ room: Kopuz_V1_JamRoomState) {
        let value = room.inviteURL.isEmpty ? room.inviteCode : room.inviteURL
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(value, forType: .string)
        daemon.raise(Notice(level: .info, text: String(localized: "Invite Copied")))
    }

    private func startRoom() {
        guard !starting else { return }
        starting = true
        let (roomName, roomPolicy, seedQueue) = (name.trimmingCharacters(in: .whitespacesAndNewlines), policy, seed)
        Task {
            defer { starting = false }
            if await daemon.perform({ try await $0.jamCreate(.with {
                $0.name = roomName
                $0.policy = roomPolicy
                $0.seedCurrentQueue = seedQueue
            }) }) != nil {
                name = ""
            }
            await hub.loadJam()
        }
    }

    private func joinRoom() {
        let invite = code.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !joining, !invite.isEmpty else { return }
        joining = true
        Task {
            defer { joining = false }
            if await daemon.perform({ try await $0.jamJoin(.with { $0.inviteCode = invite }) }) != nil {
                code = ""
            }
            await hub.loadJam()
        }
    }

    private func confirmLeave(_ room: Kopuz_V1_JamRoomState) {
        guard !leaving else { return }
        leaveRequest = ConfirmRequest(
            room.isHost ? String(localized: "End this Jam?") : String(localized: "Leave this Jam?"),
            message: room.isHost
                ? String(localized: "Leaving as host ends the Jam room for everyone.")
                : String(localized: "Playback returns to your local queue."),
            confirmTitle: room.isHost ? String(localized: "End Jam") : String(localized: "Leave"),
            destructive: true
        ) {
            leaving = true
            Task {
                defer { leaving = false }
                _ = await daemon.perform { try await $0.jamLeave(.init()) }
                await hub.loadJam()
            }
        }
    }

    private func jump(to index: Int, entryID: String) {
        guard mutatingEntry == nil else { return }
        mutatingEntry = entryID
        Task {
            defer { mutatingEntry = nil }
            _ = await daemon.perform { try await $0.jamSetPlayback(.with {
                $0.currentIndex = UInt32(index)
                $0.playing = true
                $0.positionMs = 0
            }) }
            await hub.loadJam()
        }
    }

    private func remove(_ entry: Kopuz_V1_JamTrackInfo) {
        let id = entry.entryID
        guard mutatingEntry == nil else { return }
        mutatingEntry = id
        Task {
            defer { mutatingEntry = nil }
            _ = await daemon.perform { try await $0.jamRemoveTrack(.with { $0.entryID = id }) }
            await hub.loadJam()
        }
    }
}
