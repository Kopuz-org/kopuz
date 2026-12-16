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

    var name: String {
        switch self {
        case .folders: fluent("mac_local_folders")
        case .server: Strings.label("plugin_your_server", "Your Server")
        case .streaming: fluent("settings_group_streaming")
        }
    }

    var hint: String {
        switch self {
        case .folders: fluent("mac_choose_folders_on_this_mac_or_a_connected_drive")
        case .server: fluent("mac_connect_with_the_address_of_your_music_server")
        case .streaming: fluent("mac_listen_with_an_account_you_already_use")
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
                                                    if service.experimental { Text(fluent("mac_beta")).foregroundStyle(.secondary) }
                                                    if service.sponsored { Text(Strings.label("sponsored", "Sponsored")).foregroundStyle(.secondary) }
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
                    Label(fluent("mac_couldn_t_load_services"), systemImage: "exclamationmark.triangle")
                } description: { Text(failure) } actions: { Button(fluent("retry")) { attempt += 1 } }
            } else if services != nil {
                ContentUnavailableView(fluent("mac_no_music_services"), systemImage: "music.note.list")
            } else {
                ProgressView(fluent("mac_loading_services") + "…")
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
    @State private var authentication: Task<Void, Never>?
    @State private var attempt = 0
    private var busy: Bool { authentication != nil }
    @State private var error: String?
    @State private var profiles: [Kopuz_V1_BrowserSession]?
    @State private var browserAvailable = false

    var body: some View {
        if source.loginKind == .password {
            PasswordSignIn(source: source)
        } else {
            VStack(alignment: .leading, spacing: 16) {
                Text(fluent("mac_sign_in_to_arg1", ["v1": source.name])).font(.headline)
                if let profiles {
                    if !profiles.isEmpty {
                        Text(fluent("mac_use_an_existing_browser_profile")).foregroundStyle(.secondary)
                        BrowserProfilePicker(profiles: profiles, choose: authenticate).disabled(busy)
                    }
                    if !browserAvailable { Text(fluent("mac_kopuz_can_t_open_a_browser_on_this_device")) }
                } else if error != nil {
                    Button(fluent("retry")) { attempt += 1 }
                } else {
                    ProgressView(fluent("mac_checking_sign_in_options") + "…")
                }
                if let error { Text(error).foregroundStyle(.red) }
                HStack {
                    if busy { ProgressView(fluent("mac_waiting_for_sign_in") + "…").controlSize(.small) }
                    Spacer()
                    Button(fluent("cancel"), role: .cancel) { authentication?.cancel(); dismiss() }.keyboardShortcut(.cancelAction)
                    Button(fluent("mac_sign_in_with_browser") + "…") { authenticate(nil) }.disabled(!browserAvailable || busy)
                }
            }
            .onDisappear { authentication?.cancel() }
            .padding(24)
            .frame(width: 440)
            .task(id: attempt) {
                error = nil
                guard let api = Daemon.shared.api else { error = fluent("daemon_unreachable"); return }
                do {
                    browserAvailable = try await api.canOpenBrowser(.init()).available
                    profiles = try await api.getBrowserSessions(.with { $0.service = source.service.id }).sessions
                } catch {
                    if !Task.isCancelled { self.error = Daemon.describe(error) }
                }
            }
        }
    }

    private func authenticate(_ profile: String?) {
        guard !busy, let api = Daemon.shared.api else { return }
        error = nil
        authentication = Task {
            defer { authentication = nil }
            do {
                if let profile {
                    _ = try await api.importBrowserSession(.with { $0.id = source.id; $0.session = profile })
                } else {
                    _ = try await api.authenticateSource(.with { $0.id = source.id })
                }
                guard !Task.isCancelled else { return }
                await Daemon.shared.loadSources()
                dismiss()
            } catch { if !Task.isCancelled { self.error = Daemon.describe(error) } }
        }
    }
}

struct BrowserProfilePicker: View {
    let profiles: [Kopuz_V1_BrowserSession]
    let choose: (String) -> Void

    var body: some View {
        Menu(fluent("mac_use_browser_profile")) {
            ForEach(profiles, id: \.id) { profile in
                Button([profile.browser, profile.profile, profile.account].filter { !$0.isEmpty }.joined(separator: " · ")) {
                    choose(profile.id)
                }
            }
        }
    }
}
