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
        Toggle(fluent("hub_sync_enabled"), isOn: preferences.binding(\.hubSyncEnabled) { .hubSyncEnabled($0) })
            .setting(.hubSyncEnabled)
        if config.usesPublicHub {
            Toggle(fluent("hub_remote_control_enabled"),
                   isOn: preferences.binding(\.hubPublicRemoteControlEnabled) { .hubPublicRemoteControlEnabled($0) })
                .setting(.hubPublicRemoteControlEnabled)
        } else {
            Toggle(fluent("hub_remote_control_enabled"), isOn: Binding(
                get: { !config.hasHubRemoteControlEnabled || config.hubRemoteControlEnabled },
                set: { value in preferences.edit(.hubRemoteControlEnabled(value)) { $0.hubRemoteControlEnabled = value } }
            ))
            .setting(.hubRemoteControlEnabled)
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
        guard signedIn, !Preferences.shared.config.usesPublicHub, let api = Daemon.shared.api else {
            jam = .init()
            return
        }
        if let answer = try? await api.getJamStatus(.init()) { jam = answer }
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

extension Kopuz_V1_HubOauthProvider {
    var title: String {
        switch self {
        case .google: "Google"
        case .apple: "Apple"
        case .facebook: "Facebook"
        default: ""
        }
    }

    var symbol: String {
        switch self {
        case .apple: "apple.logo"
        default: "person.crop.circle.badge.checkmark"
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
}

/// Signing in to the Hub, its devices, sync and recovery key, then Jam once signed in.
struct AccountSettings: View {
    private var daemon: Daemon { .shared }
    private var hub: Hub { .shared }

    var body: some View {
        SettingsForm {
            let central = Preferences.shared.config.usesPublicHub
            Section {
                HubControls()
            } header: {
                Text(central ? fluent("hub_public_title") : "Kopuz Hub")
            } footer: {
                if central { Text(fluent("hub_public_description")) }
            }
            if let status = hub.status {
                if status.signedIn {
                    SignedInSections(status: status)
                    if !central {
                        HubPasskeys()
                        JamSection()
                    }
                } else {
                    HubSignIn()
                }
            } else if let error = hub.error {
                Section {
                    Label(error, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                    Button("Retry") { Task { await hub.load() } }
                }
            } else {
                ProgressView().frame(maxWidth: .infinity)
            }
        }
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") { await hub.load() }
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

    var body: some View {
        Section {
            Picker("Account", selection: $creating) {
                Text("Sign In").tag(false)
                Text("Create Account").tag(true)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            if creating {
                TextField("Name", text: $name)
                    .textContentType(.name)
                    .disabled(working)
            }
            TextField("Email", text: $email)
                .textContentType(.username)
                .autocorrectionDisabled()
                .disabled(working)
            SecureField("Password", text: $password)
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
                    .glassButton(prominent: true)
                    .keyboardShortcut(.defaultAction)
                    .disabled(working || email.isEmpty || password.isEmpty || (creating && name.isEmpty))
            }
        } header: {
            Text("Kopuz Hub")
        } footer: {
            if !Preferences.shared.config.usesPublicHub {
                Text("An account syncs your favorites, playlists and history between devices, and lets you listen together in a Jam.")
                    .foregroundStyle(.secondary)
            }
        }
        if !Preferences.shared.config.usesPublicHub {
            Section("Or Continue With") {
                HStack {
                    ForEach([Kopuz_V1_HubOauthProvider.apple, .google, .facebook], id: \.self) { provider in
                        Button {
                            oauth(provider)
                        } label: {
                            Label(provider.title, systemImage: provider.symbol)
                                .frame(maxWidth: .infinity)
                        }
                        .disabled(working)
                    }
                }
            }
        }
    }

    private func submit() {
        guard !working, !email.isEmpty, !password.isEmpty, (!creating || !name.isEmpty) else { return }
        let (email, password, name, creating) = (email, password, name, creating)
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

    private func oauth(_ provider: Kopuz_V1_HubOauthProvider) {
        run { try await $0.hubOauthLogin(.with { $0.provider = provider }) }
    }

    private func run(_ call: @escaping @Sendable (KopuzClient) async throws -> Kopuz_V1_HubAuthResult) {
        guard let api = daemon.api else { return }
        working = true
        error = nil
        Task {
            do {
                let result = try await call(api)
                password = ""
                if result.linkedExistingAccount {
                    daemon.raise(Notice(level: .info, text: String(localized: "Linked to your existing account")))
                }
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
    @State private var sync: Kopuz_V1_HubSyncStatus?
    @State private var key: Kopuz_V1_HubAccountKeyStatus?
    @State private var importing = false
    @State private var importingBusy = false
    @State private var importError: String?
    @State private var replacing = false
    @State private var revoking: Kopuz_V1_HubDeviceInfo?
    @State private var code = ""

    var body: some View {
        Section("Kopuz Hub") {
            HStack(spacing: 12) {
                AsyncImage(url: URL(string: status.user.avatarURL)) { image in
                    image.resizable().scaledToFill()
                } placeholder: {
                    Image(systemName: "person.crop.circle.fill")
                        .resizable()
                        .foregroundStyle(.secondary)
                }
                .frame(width: 40, height: 40)
                .clipShape(.circle)
                VStack(alignment: .leading) {
                    Text(status.user.displayName.isEmpty ? status.user.email : status.user.displayName)
                        .font(.headline)
                    Text(status.user.email)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button("Sign Out", action: signOut)
            }
            if !Preferences.shared.config.usesPublicHub, !status.user.linkedIdentities.isEmpty {
                LabeledContent("Linked", value: status.user.linkedIdentities.map(\.provider.title).joined(separator: ", "))
            }
            LabeledContent("Server", value: status.hubURL)
        }
        Section {
            if let sync {
                LabeledContent("Status") {
                    if sync.syncing {
                        ProgressView().controlSize(.small)
                    } else {
                        Text(syncState(sync))
                    }
                }
                if sync.lastSyncedAtUnix > 0 {
                    LabeledContent("Last Synced") {
                        Text(Date(timeIntervalSince1970: TimeInterval(sync.lastSyncedAtUnix)), style: .relative)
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
            }
            HStack {
                Spacer()
                Button("Sync Now") {
                    Task {
                        if let answer = await daemon.perform({ try await $0.hubSyncNow(.init()) }) { sync = answer }
                    }
                }
                .disabled(sync?.enabled == false || sync?.syncing == true)
            }
        } header: {
            Text("Sync")
        }
        Section {
            if let key, key.present {
                LabeledContent("Fingerprint") {
                    Text(key.fingerprint)
                        .font(.body.monospaced())
                        .textSelection(.enabled)
                }
                HStack {
                    Spacer()
                    Button("Import…") { importing = true }
                    Button("Copy Recovery Code") {
                        Task {
                            guard let answer = await daemon.perform({ try await $0.exportHubAccountKey(.init()) }) else { return }
                            // The code opens everything that syncs: keep it off the other devices' shared
                            // clipboard and out of clipboard histories.
                            let board = NSPasteboard.general
                            board.prepareForNewContents(with: .currentHostOnly)
                            board.setString(answer.recoveryCode, forType: .string)
                            board.setString("", forType: .init("org.nspasteboard.ConcealedType"))
                            daemon.raise(Notice(level: .info, text: String(localized: "Recovery code copied")))
                        }
                    }
                }
            } else if key == nil {
                ProgressView().frame(maxWidth: .infinity)
            } else {
                Text(Preferences.shared.config.usesPublicHub ? fluent("hub_public_key_missing")
                     : "Your account key encrypts what syncs. Create one on your first device, then import its recovery code on the others.")
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                HStack {
                    Spacer()
                    Button("Import…") { importing = true }
                    Button("Create Key") {
                        Task {
                            if let answer = await daemon.perform({ try await $0.createHubAccountKey(.init()) }) { key = answer }
                        }
                    }
                }
            }
        } header: {
            Text("Account Key")
        }
        Section("Devices") {
            if devices.isEmpty {
                Text(fluent("hub_no_devices")).foregroundStyle(.secondary)
            }
            ForEach(devices, id: \.deviceID) { device in
                HStack {
                    Image(systemName: symbol(device.platform))
                        .frame(width: 22)
                    VStack(alignment: .leading) {
                        Text(device.name)
                        Group {
                            if device.isCurrent {
                                Text("This device")
                            } else if device.lastSeenAtUnix > 0 {
                                Text("Seen \(Date(timeIntervalSince1970: TimeInterval(device.lastSeenAtUnix)), style: .relative) ago")
                            }
                        }
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    }
                    Spacer()
                    if !device.isCurrent {
                        Button("Remove", role: .destructive) { revoking = device }
                    }
                }
            }
        }
        .confirmationDialog("Remove this device?", isPresented: Binding(
            get: { revoking != nil }, set: { if !$0 { revoking = nil } }
        ), presenting: revoking) { device in
            Button("Remove", role: .destructive) { revoke(device) }
        } message: { device in Text("\(device.name) is signed out of the Hub.") }
        .sheet(isPresented: $importing, onDismiss: {
            code = ""
            importError = nil
        }) {
            VStack(alignment: .leading, spacing: 14) {
                Text("Import Account Key").font(.headline)
                Text(key?.present == true
                     ? "Save your current recovery code first. Import the code from a device that syncs successfully to replace this device’s key."
                     : "Paste the recovery code from a device that already has the key.")
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                SecureField("Recovery code", text: $code)
                    .textFieldStyle(.roundedBorder)
                    .disabled(importingBusy)
                if let importError {
                    Label(importError, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                        .font(.callout)
                        .fixedSize(horizontal: false, vertical: true)
                }
                HStack {
                    if importingBusy { ProgressView().controlSize(.small) }
                    Spacer()
                    Button("Cancel", role: .cancel) { importing = false }
                        .keyboardShortcut(.cancelAction)
                        .disabled(importingBusy)
                    Button(key?.present == true ? "Replace…" : "Import") {
                        if key?.present == true { replacing = true } else { importKey(replace: false) }
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(importingBusy || code.isEmpty)
                    .confirmationDialog("Replace this device's account key?", isPresented: $replacing) {
                        Button("Replace Key", role: .destructive) { importKey(replace: true) }
                    } message: {
                        Text("If you don't have the current recovery code, what only that key can open is lost.")
                    }
                }
            }
            .padding(20)
            .frame(width: 380)
            .interactiveDismissDisabled(importingBusy)
        }
        .task(id: Preferences.shared.config.hubURL) {
            await load()
            while !Task.isCancelled {
                do { try await Task.sleep(for: .seconds(5)) } catch { return }
                if let updated = try? await daemon.api?.getHubSyncStatus(.init()) { sync = updated }
                if key == nil { key = try? await daemon.api?.getHubAccountKeyStatus(.init()) }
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

    private func load() async {
        guard let api = daemon.api else { return }
        async let devices = api.hubListDevices(.init())
        async let sync = api.getHubSyncStatus(.init())
        async let key = api.getHubAccountKeyStatus(.init())
        // The devices come from the Hub and can be slow; the other two are this Mac's own.
        self.key = try? await key
        self.sync = try? await sync
        self.devices = (try? await devices.devices) ?? []
    }

    private func importKey(replace: Bool) {
        let code = code
        importingBusy = true
        importError = nil
        Task {
            defer { importingBusy = false }
            guard let api = daemon.api else {
                importError = fluent("daemon_unreachable")
                return
            }
            do {
                key = try await api.importHubAccountKey(.with {
                    $0.recoveryCode = code
                    $0.replace = replace
                })
                importing = false
                if sync?.enabled == true {
                    sync = try? await api.hubSyncNow(.init())
                }
            } catch {
                importError = Daemon.describe(error)
            }
        }
    }

    private func revoke(_ device: Kopuz_V1_HubDeviceInfo) {
        let id = device.deviceID
        Task {
            _ = await daemon.perform { try await $0.hubRevokeDevice(.with { $0.deviceID = id }) }
            await load()
        }
    }

    private func signOut() {
        let user = status.user.userID
        Task {
            _ = await daemon.perform { try await $0.hubLogout(.with { $0.userID = user }) }
            await Hub.shared.load()
        }
    }
}

/// Listening together: start a room or join one by its code, then its people and shared queue.
private struct JamSection: View {
    private var daemon: Daemon { .shared }
    private var hub: Hub { .shared }
    @State private var name = ""
    @State private var policy: Kopuz_V1_JamControlPolicy = .hostTransportSharedQueue
    @State private var seed = true
    @State private var code = ""

    var body: some View {
        Section {
            if hub.jam.hasLastError {
                Label(hub.jam.lastError, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let room = hub.room {
                LabeledContent(room.name.isEmpty ? String(localized: "Jam") : room.name) {
                    HStack {
                        Text(room.inviteCode)
                            .font(.body.monospaced())
                            .textSelection(.enabled)
                        Button("Copy Invite") {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(room.inviteURL.isEmpty ? room.inviteCode : room.inviteURL, forType: .string)
                        }
                        Button("Leave", role: .destructive) {
                            Task {
                                _ = await daemon.perform { try await $0.jamLeave(.init()) }
                                await hub.loadJam()
                            }
                        }
                    }
                }
                LabeledContent("Control") { Text(room.policy.title) }
                LabeledContent("People") {
                    Text(room.members.map { $0.isHost ? "\($0.displayName) (\(String(localized: "host")))" : $0.displayName }.joined(separator: ", "))
                        .multilineTextAlignment(.trailing)
                }
            } else {
                TextField("Room Name", text: $name, prompt: Text("Optional"))
                Picker("Control", selection: $policy) {
                    ForEach([Kopuz_V1_JamControlPolicy.hostTransportSharedQueue, .everyone, .hostOnly], id: \.self) {
                        Text($0.title).tag($0)
                    }
                }
                Toggle("Start with my queue", isOn: $seed)
                HStack {
                    Spacer()
                    Button("Start Jam") {
                        let (name, policy, seed) = (name, policy, seed)
                        Task {
                            _ = await daemon.perform { try await $0.jamCreate(.with {
                                $0.name = name
                                $0.policy = policy
                                $0.seedCurrentQueue = seed
                            }) }
                            await hub.loadJam()
                        }
                    }
                }
                LabeledContent("Invite Code") {
                    HStack {
                        TextField("Invite Code", text: $code)
                            .labelsHidden()
                            .autocorrectionDisabled()
                            .onSubmit(joinRoom)
                        Button("Join", action: joinRoom)
                            .disabled(code.trimmingCharacters(in: .whitespaces).isEmpty)
                    }
                }
            }
        } header: {
            Text("Jam")
        } footer: {
            if hub.room == nil {
                Text("Listen along with friends: everyone hears the same queue at the same moment, from their own source.")
                    .foregroundStyle(.secondary)
            }
        }
        .task(id: hub.room?.roomID) {
            while !Task.isCancelled, hub.room != nil {
                try? await Task.sleep(for: .seconds(3))
                await hub.loadJam()
            }
        }
        if let room = hub.room {
            let canEditQueue = room.isHost || room.policy != .hostOnly
            Section {
                if room.playback.queue.isEmpty {
                    Text("Nothing queued").foregroundStyle(.secondary)
                }
                ForEach(Array(room.playback.queue.enumerated()), id: \.element.entryID) { index, entry in
                    HStack {
                        Image(systemName: index == Int(room.playback.currentIndex) ? "speaker.wave.2.fill" : "music.note")
                            .foregroundStyle(index == Int(room.playback.currentIndex) ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                            .frame(width: 20)
                        VStack(alignment: .leading) {
                            Text(entry.title).lineLimit(1)
                            Text(entry.addedByName.isEmpty ? entry.artist : "\(entry.artist) · \(entry.addedByName)")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                        Spacer()
                        if room.isHost || room.policy == .everyone {
                            Button("Play", systemImage: "play.fill") { jump(to: index) }
                                .labelStyle(.iconOnly)
                                .buttonStyle(.borderless)
                        }
                        if canEditQueue {
                            Button("Remove", systemImage: "xmark.circle.fill") { remove(entry) }
                                .labelStyle(.iconOnly)
                                .buttonStyle(.borderless)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
                if canEditQueue {
                    HStack {
                        Spacer()
                        Button("Add Current Song") {
                            if let key = daemon.track?.key { hub.enqueue([key]) }
                        }
                        .disabled(daemon.track == nil)
                    }
                }
            } header: {
                Text("Jam Queue")
            }
        }
    }

    private func joinRoom() {
        let code = code.trimmingCharacters(in: .whitespaces)
        guard !code.isEmpty else { return }
        Task {
            if await daemon.perform({ try await $0.jamJoin(.with { $0.inviteCode = code }) }) != nil {
                self.code = ""
            }
            await hub.loadJam()
        }
    }

    private func jump(to index: Int) {
        Task {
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
        Task {
            _ = await daemon.perform { try await $0.jamRemoveTrack(.with { $0.entryID = id }) }
            await hub.loadJam()
        }
    }
}

private struct HubPasskeys: View {
    @State private var keys: [Kopuz_V1_HubPasskeyInfo] = []
    @State private var removing: Kopuz_V1_HubPasskeyInfo?
    @State private var error: String?

    var body: some View {
        Section(fluent("hub_passkeys")) {
            if let error {
                Label(error, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            } else if keys.isEmpty {
                Text(fluent("hub_no_passkeys")).foregroundStyle(.secondary)
            }
            ForEach(keys, id: \.id) { key in
                LabeledContent(key.name) {
                    Button("Remove…", role: .destructive) { removing = key }
                }
            }
        }
        .task(id: Hub.shared.status?.hubURL) { await load() }
        .confirmationDialog("Remove this passkey?", isPresented: Binding(
            get: { removing != nil }, set: { if !$0 { removing = nil } }
        ), presenting: removing) { key in
            Button("Remove", role: .destructive) {
                Task {
                    do {
                        _ = try await Daemon.shared.api?.hubDeletePasskey(.with { $0.passkeyID = key.id })
                        await load()
                    } catch { self.error = Daemon.describe(error) }
                }
            }
        } message: { key in Text(key.name) }
    }

    private func load() async {
        guard let api = Daemon.shared.api else { return }
        do {
            keys = try await api.hubListPasskeys(.init()).passkeys
            error = nil
        } catch { self.error = Daemon.describe(error) }
    }
}
