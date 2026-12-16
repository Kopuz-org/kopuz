import KopuzProto
import SwiftUI

extension Kopuz_V1_ServiceInfo: Identifiable {}

enum MusicGroup: Int, CaseIterable {
    case folders, server, streaming

    init(_ service: Kopuz_V1_ServiceInfo) {
        if service.fields.contains(where: { $0.kind.tag == .directories }) { self = .folders }
        else if service.fields.contains(where: { $0.kind.tag == .url }) { self = .server }
        else { self = .streaming }
    }

    var name: LocalizedStringKey {
        switch self {
        case .folders: "Local Folders"
        case .server: "Your Server"
        case .streaming: "Streaming"
        }
    }

    var hint: LocalizedStringKey {
        switch self {
        case .folders: "Choose folders on this Mac or a connected drive."
        case .server: "Connect with the address of your music server."
        case .streaming: "Listen with an account you already use."
        }
    }
}

struct SourcePicker: View {
    let choose: (Kopuz_V1_ServiceInfo) -> Void
    @State private var services: [Kopuz_V1_ServiceInfo]?
    @State private var failure: String?
    @State private var attempt = 0
    @FocusState private var focus: String?

    var body: some View {
        Group {
            if let services, !services.isEmpty {
                GroupedSettingsForm {
                    ForEach(MusicGroup.allCases, id: \.self) { group in
                        let members = services.filter { MusicGroup($0) == group }
                        if !members.isEmpty {
                            Section {
                                ForEach(members, id: \.id) { service in
                                    Button { choose(service) } label: {
                                        HStack(spacing: 12) {
                                            ServiceIcon(icon: service.icon, size: 24)
                                                .foregroundStyle(ThemeColors.readable(
                                                    Color(hex: service.accent) ?? .accentColor, on: Color(nsColor: .controlBackgroundColor)
                                                ))
                                            VStack(alignment: .leading, spacing: 3) {
                                                HStack {
                                                    Text(service.name.string).font(.headline)
                                                    if service.experimental { Text("Beta").foregroundStyle(.secondary) }
                                                    if service.sponsored { Text("Sponsored").foregroundStyle(.secondary) }
                                                }
                                                Text(service.summary.string).foregroundStyle(.secondary).font(.callout)
                                            }
                                            Spacer()
                                            Image(systemName: "chevron.right").foregroundStyle(.secondary)
                                        }
                                        .padding(.vertical, 4)
                                        .contentShape(.rect)
                                    }
                                    .buttonStyle(.plain)
                                    .focused($focus, equals: service.id)
                                }
                            } header: {
                                Text(group.name)
                            } footer: {
                                Text(group.hint)
                            }
                        }
                    }
                }
                .task { focus = services.first?.id }
            } else if let failure {
                ContentUnavailableView {
                    Label("Couldn’t Load Services", systemImage: "exclamationmark.triangle")
                } description: { Text(failure) } actions: { Button("Retry") { attempt += 1 } }
            } else if services != nil {
                ContentUnavailableView("No Music Services", systemImage: "music.note.list")
            } else {
                ProgressView("Loading Services…")
            }
        }
        .task(id: attempt) {
            failure = nil
            guard let api = Daemon.shared.api else { failure = fluent("daemon_unreachable"); return }
            do {
                services = try await api.getServices(.init()).services.sorted {
                    let a = MusicGroup($0), b = MusicGroup($1)
                    if a != b { return a.rawValue < b.rawValue }
                    return $0.name.string.localizedStandardCompare($1.name.string) == .orderedAscending
                }
            } catch { failure = Daemon.describe(error) }
        }
    }
}

extension Source: Identifiable {}

extension Source {
    var loginKind: Kopuz_V1_SignInKind {
        signIn == .none || state == .authExpired ? reauth : signIn
    }

    var requiresLogin: Bool {
        (!authenticated || state == .authExpired) && (loginKind == .password || loginKind == .browser)
    }
}

struct SourceSignIn: View {
    let source: Source
    @Environment(\.dismiss) private var dismiss
    @State private var busy = false
    @State private var error: String?
    @State private var profiles: [Kopuz_V1_BrowserSession]?
    @State private var browserAvailable = false

    var body: some View {
        if source.loginKind == .password {
            PasswordSignIn(source: source)
        } else {
            VStack(alignment: .leading, spacing: 16) {
                Text("Sign in to \(source.name)").font(.headline)
                if let profiles {
                    if !profiles.isEmpty {
                        Text("Use an existing browser profile").foregroundStyle(.secondary)
                        BrowserProfilePicker(profiles: profiles, choose: authenticate)
                    }
                    if !browserAvailable { Text("Kopuz can’t open a browser on this device.") }
                } else {
                    ProgressView("Checking sign-in options…")
                }
                if let error { Text(error).foregroundStyle(.red) }
                HStack {
                    if busy { ProgressView("Waiting for sign-in…").controlSize(.small) }
                    Spacer()
                    Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                    Button("Sign In with Browser…") { authenticate(nil) }.disabled(!browserAvailable)
                }
            }
            .disabled(busy)
            .padding(24)
            .frame(width: 440)
            .task {
                let api = Daemon.shared.api
                browserAvailable = (try? await api?.canOpenBrowser(.init()).available) ?? false
                profiles = (try? await api?.getBrowserSessions(.with { $0.service = source.service.id }).sessions) ?? []
            }
        }
    }

    private func authenticate(_ profile: String?) {
        guard !busy, let api = Daemon.shared.api else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                if let profile {
                    _ = try await api.importBrowserSession(.with { $0.id = source.id; $0.session = profile })
                } else {
                    _ = try await api.authenticateSource(.with { $0.id = source.id })
                }
                await Daemon.shared.loadSources()
                dismiss()
            } catch { self.error = Daemon.describe(error) }
        }
    }
}

struct BrowserProfilePicker: View {
    let profiles: [Kopuz_V1_BrowserSession]
    let choose: (String) -> Void

    var body: some View {
        Menu("Use Browser Profile") {
            ForEach(profiles, id: \.id) { profile in
                Button([profile.browser, profile.profile, profile.account].filter { !$0.isEmpty }.joined(separator: " · ")) {
                    choose(profile.id)
                }
            }
        }
    }
}
