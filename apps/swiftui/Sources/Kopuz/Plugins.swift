import AppKit
import GRPCCore
import KopuzProto
import OSLog
import SwiftUI

typealias PluginAction = Kopuz_V1_PluginAction
typealias PluginPanel = Kopuz_V1_PluginPanel

/// What installed plugins add to the window: actions for menus and panels for pages. Reloaded
/// on connect and whenever the configuration changes, which is when plugins come and go.
@MainActor
@Observable
final class Plugins {
    static let shared = Plugins()

    private(set) var actions: [PluginAction] = []
    private(set) var panels: [PluginPanel] = []

    func load() async {
        let daemon = Daemon.shared
        guard let api = daemon.api else { return }
        async let actions = api.getPluginActions(.init())
        async let panels = api.getPluginPanels(.init())
        do {
            let (commands, sections) = try await (actions.actions, panels.panels)
            guard !Task.isCancelled else { return }
            self.actions = commands
            self.panels = sections
        } catch {
            guard !Task.isCancelled else { return }
            // A daemon built without plugins has none to show. Any other failure keeps what the
            // last read found, so a plugin pane the user has open stays put.
            guard (error as? RPCError)?.code == .unimplemented else {
                daemon.raise(.failure(error))
                return
            }
            self.actions = []
            self.panels = []
        }
        let shell = Shell.shared
        if !Pane.available.contains(shell.pane) { shell.pane = .queue }
        if let side = shell.nowPlayingSide, !Pane.available.contains(side) { shell.nowPlayingSide = .lyrics }
    }

    func actions(for place: Kopuz_V1_ActionPlace) -> [PluginAction] {
        actions.filter { $0.places.contains(place) }
    }

    func panels(for place: Kopuz_V1_PanelPlace) -> [PluginPanel] {
        panels.filter { $0.places.contains(place) }
    }

    static func applies(_ action: PluginAction, tracks: [String] = [], album: String? = nil, artist: String? = nil) -> Bool {
        if let album { return !album.isEmpty && action.places.contains(.album) }
        if let artist { return !artist.isEmpty && action.places.contains(.artist) }
        if !tracks.isEmpty { return tracks.allSatisfy { !$0.isEmpty } && action.places.contains(.track) }
        return action.places.contains(.palette)
    }

    /// Run an action, asking first for the text it wants when it names a question, and show
    /// what it answers.
    func run(_ action: PluginAction, tracks: [String] = [], album: String? = nil, artist: String? = nil) {
        guard Self.applies(action, tracks: tracks, album: album, artist: artist) else { return }
        Task {
            var input: String?
            if action.hasAsk {
                guard let answer = await ask(action.label, action.ask) else { return }
                input = answer
            }
            guard actions.contains(action) else { return }
            let request = Kopuz_V1_RunPluginActionRequest.with {
                $0.plugin = action.plugin
                $0.id = action.id
                if let album { $0.albumID = album }
                else if let artist { $0.artistKey = artist }
                else { $0.trackKeys = tracks }
                if let input { $0.input = input }
            }
            let daemon = Daemon.shared
            guard let answer = await daemon.perform({ try await $0.runPluginAction(request) }) else { return }
            if answer.hasMessage, !answer.message.isEmpty {
                daemon.raise(Notice(level: .info, text: answer.message))
            }
        }
    }

    static func canRun(with answer: String) -> Bool {
        !answer.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private func ask(_ title: String, _ question: String) async -> String? {
        guard let window = NSApp.keyWindow ?? PlayerWindow.library else { return nil }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = question
        alert.addButton(withTitle: fluent("mac_run"))
        alert.addButton(withTitle: fluent("cancel"))
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 280, height: 24))
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        while await alert.beginSheetModal(for: window) == .alertFirstButtonReturn {
            if Self.canRun(with: field.stringValue) { return field.stringValue }
            alert.informativeText = question + "\n" + fluent("prompt_answer_required")
        }
        return nil
    }
}

/// The installed plugins' actions for one kind of item, as menu items under a divider.
struct PluginActionItems: View {
    private var plugins: Plugins { .shared }
    let place: Kopuz_V1_ActionPlace
    var tracks: [String] = []
    var album: String?
    var artist: String?

    var body: some View {
        let actions = plugins.actions(for: place).filter {
            Plugins.applies($0, tracks: tracks, album: album, artist: artist)
        }
        if !actions.isEmpty {
            Divider()
            ForEach(actions, id: \.self) { action in
                Button(action.hasAsk ? "\(action.label)…" : action.label, systemImage: "puzzlepiece.extension") {
                    plugins.run(action, tracks: tracks, album: album, artist: artist)
                }
            }
        }
    }
}

extension PluginPanel {
    var paneID: String { "panel:\(plugin.utf8.count):\(plugin)\(id)" }
}
struct PluginPanels: View {
    private var plugins: Plugins { .shared }
    let place: Kopuz_V1_PanelPlace
    let target: Kopuz_V1_RenderPluginPanelRequest.OneOf_Target
    var selected: String?

    var body: some View {
        ForEach(plugins.panels(for: place).filter { selected == nil || selected == $0.paneID }, id: \.self) { panel in
            PluginPanelView(panel: panel, target: target, showEmpty: selected != nil)
                .id(String(describing: target))
        }
    }
}

private struct PluginPanelView: View {
    private var daemon: Daemon { .shared }
    let panel: PluginPanel
    let target: Kopuz_V1_RenderPluginPanelRequest.OneOf_Target
    let showEmpty: Bool
    @State private var loaded = false
    @State private var blocks: [Kopuz_V1_PanelBlock] = []
    @State private var tracks: [String: [Track]] = [:]

    var body: some View {
        if !blocks.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                Label(panel.title, systemImage: "puzzlepiece.extension")
                    .font(.title2.bold())
                    .padding(.horizontal, 28)
                ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                    self.block(block)
                }
            }
        }
        if showEmpty && loaded && blocks.isEmpty {
            ContentUnavailableView(fluent("mac_nothing_here"), systemImage: "puzzlepiece.extension")
        }
        Color.clear.frame(height: 0)
            .task(id: "\(panel.plugin)-\(panel.id)-\(String(describing: target))") {
                await render()
                if !Task.isCancelled { loaded = true }
            }
    }

    @ViewBuilder
    private func block(_ block: Kopuz_V1_PanelBlock) -> some View {
        switch block.kind {
        case .heading(let heading):
            Text(heading)
                .font(.headline)
                .padding(.horizontal, 28)
        case .text(let text):
            Text(text)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 28)
        case .tracks(let list):
            let found = tracks[list.keys.joined(separator: ",")] ?? []
            if !found.isEmpty {
                TrackRows(tracks: found) { Playback.shared.play(row: $0, of: found, in: .songs("plugin")) }
                    .padding(.horizontal, 18)
            }
        case .action(let button):
            Button(button.label) { runAction(button.action) }
                .glassButton()
                .padding(.horizontal, 28)
        case nil:
            EmptyView()
        }
    }

    private func runAction(_ id: String) {
        guard let action = Plugins.shared.actions.first(where: { $0.plugin == panel.plugin && $0.id == id }) else {
            Logger().warning("A plugin panel referenced an unavailable action: \(id, privacy: .private)")
            return
        }
        switch target {
        case .albumID(let album): Plugins.shared.run(action, album: album)
        case .artistKey(let artist): Plugins.shared.run(action, artist: artist)
        case .trackKey(let track): Plugins.shared.run(action, tracks: [track])
        }
    }

    private func render() async {
        guard let api = daemon.api else { return }
        let request = Kopuz_V1_RenderPluginPanelRequest.with {
            $0.plugin = panel.plugin
            $0.id = panel.id
            $0.target = target
        }
        guard let answer = try? await api.renderPluginPanel(request) else {
            blocks = []
            return
        }
        var loaded: [String: [Track]] = [:]
        for block in answer.blocks {
            guard case .tracks(let list) = block.kind, !list.keys.isEmpty else { continue }
            let found = try? await api.getTracksByKeys(.with { $0.keys = list.keys })
            loaded[list.keys.joined(separator: ",")] = found?.items ?? []
        }
        tracks = loaded
        blocks = answer.blocks
    }
}

extension Kopuz_V1_PluginInfo {
    // The daemon checks hosts and grants together against the current listing.
    var consent: [String] {
        let grants = [("$playback:control", controlsPlayback), ("$library:read", readsLibrary),
                      ("$audio:read", readsAudio), ("$storage:own", keepsStorage), ("$folders:read", readsFolders)]
        return (hasUpdate ? update.network : network) + grants.compactMap { key, held in
            held || update.addedHosts.contains(key) ? key : nil
        }
    }

    var newPermissions: [String] {
        let grants = [
            "$server": fluent("mac_connect_to_the_configured_server"),
            "$library:read": fluent("mac_read_your_library"),
            "$audio:read": fluent("mac_read_audio"),
            "$storage:own": fluent("mac_keep_its_own_data"),
            "$playback:control": fluent("mac_control_playback"),
            "$folders:read": fluent("mac_read_selected_folders")
        ]
        return update.addedHosts.map { grants[$0] ?? fluent("mac_connect_to_arg1", ["v1": "\($0)"]) }
    }
}

/// The plugin catalog: what is installed, what the marketplace offers, and updates waiting.
struct PluginsSettings: View {
    private var daemon: Daemon { .shared }
    @State private var catalog: Kopuz_V1_PluginCatalog?
    @State private var busy: String?
    @State private var failure: String?
    @State private var installing: Kopuz_V1_PluginInfo?
    /// The plugin an alert names. It outlives `installing` and `removing`, which clear as the
    /// alert starts to close, so the title does not lose the name while it animates out.
    @State private var named = ""
    @State private var removing: Kopuz_V1_PluginInfo?

    var body: some View {
        SettingsForm {
            if let failure {
                LabeledContent {
                    Button(fluent("retry")) { Task { await load() } }
                } label: {
                    Text(fluent("mac_couldn_t_load_plugins"))
                    Text(failure).textSelection(.enabled)
                }
            } else if let catalog {
                Section {
                    Text(fluent("plugins_description")).foregroundStyle(.secondary)
                }
                if catalog.hasMarketplaceError {
                    Section {
                        Label(fluent("plugins_marketplace_unreachable", ["error": catalog.marketplaceError]), systemImage: "exclamationmark.triangle.fill")
                            .foregroundStyle(.secondary)
                    }
                }
                let installed = catalog.plugins.filter { $0.hasInstalledVersion }
                let available = catalog.plugins.filter { !$0.hasInstalledVersion }
                Section(fluent("plugins_installed")) {
                    if installed.isEmpty {
                        Text(fluent("mac_no_plugins_installed")).foregroundStyle(.secondary)
                    }
                    ForEach(installed, id: \.id) { row($0) }
                }
                Section(fluent("marketplace")) {
                    if available.isEmpty && !catalog.hasMarketplaceError {
                        Text(fluent("mac_no_plugins_available")).foregroundStyle(.secondary)
                    }
                    ForEach(available, id: \.id) { row($0) }
                }
            } else {
                ProgressView().frame(maxWidth: .infinity)
            }
        }
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") { await load() }
        .alert(fluent("mac_allow_these_permissions_for_arg1_question", ["v1": named]),
               isPresented: Binding(get: { installing != nil }, set: { if !$0 { installing = nil } }),
               presenting: installing) { plugin in
            Button(fluent("mac_allow")) { install(plugin) }
            Button(fluent("cancel"), role: .cancel) {}
        } message: { plugin in
            Text(requestedPermissions(plugin).joined(separator: "\n"))
        }
        .confirmationDialog(fluent("mac_uninstall_arg1_question", ["v1": named]),
                            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
                            titleVisibility: .visible, presenting: removing) { plugin in
            Button(fluent("mac_uninstall"), role: .destructive) { uninstall(plugin) }
            Button(fluent("cancel"), role: .cancel) {}
        }
    }

    private func row(_ plugin: Kopuz_V1_PluginInfo) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: plugin.integration ? "link" : "puzzlepiece.extension.fill")
                .font(.title2)
                .foregroundStyle(.tint)
                .frame(width: 28)
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Text(plugin.name).font(.headline)
                    if plugin.origin == .official {
                        Image(systemName: "checkmark.seal.fill")
                            .foregroundStyle(.tint)
                            .help(fluent("mac_official_plugin"))
                    }
                    Text(version(plugin))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                if !plugin.description_p.isEmpty {
                    Text(plugin.description_p)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                HStack(spacing: 8) {
                    Text(plugin.origin == .official ? fluent("plugin_official") : fluent("plugin_community"))
                    if plugin.system { Text(fluent("plugin_system")) }
                    if !plugin.sandboxed { Text(fluent("mac_native")) }
                    if plugin.integration { Text(fluent("plugin_integration")) }
                }
                .font(.caption.weight(.medium))
                .foregroundStyle(.secondary)
                if plugin.hasUpdate, !plugin.newPermissions.isEmpty {
                    Label(fluent("mac_new_permissions_arg1", ["v1": "\(plugin.newPermissions.joined(separator: ", "))"]), systemImage: "exclamationmark.triangle")
                        .font(.callout)
                        .fixedSize(horizontal: false, vertical: true)
                }
                let reach = permissions(plugin)
                if !reach.isEmpty {
                    Text(reach.joined(separator: " · "))
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                }
                HStack(spacing: 10) {
                    if !plugin.author.isEmpty {
                        Text(plugin.author).font(.caption).foregroundStyle(.secondary)
                    }
                    if plugin.hasHomepage, let url = URL(string: plugin.homepage) {
                        Link(fluent("mac_website"), destination: url).font(.caption)
                    }
                }
            }
            Spacer()
            buttons(plugin).disabled(busy != nil)
        }
        .padding(.vertical, 4)
    }

    @ViewBuilder
    private func buttons(_ plugin: Kopuz_V1_PluginInfo) -> some View {
        if busy == plugin.id {
            ProgressView().controlSize(.small)
        } else if plugin.hasInstalledVersion {
            VStack(alignment: .trailing, spacing: 6) {
                if plugin.hasUpdate {
                    Button(fluent("plugin_update")) { requestInstall(plugin) }
                        .glassButton(prominent: true)
                }
                if plugin.integration {
                    Button(Strings.label("plugin_set_up", "Set Up") + "…") {
                        UserDefaults.standard.set("integrations", forKey: "settings.tab")
                        SettingsSelection.shared.query = ""
                    }
                }
                if !plugin.system && plugin.origin == .community {
                    Button(fluent("mac_uninstall"), role: .destructive) { named = plugin.name; removing = plugin }
                }
            }
        } else if plugin.origin == .community {
            Button(fluent("plugin_install")) { requestInstall(plugin) }
        }
    }

    private func version(_ plugin: Kopuz_V1_PluginInfo) -> String {
        if plugin.hasInstalledVersion { return plugin.installedVersion }
        return plugin.hasAvailableVersion ? plugin.availableVersion : ""
    }

    private func permissions(_ plugin: Kopuz_V1_PluginInfo) -> [String] {
        var parts: [String] = []
        if !plugin.services.isEmpty { parts.append(plugin.services.joined(separator: ", ")) }
        if !plugin.network.isEmpty { parts.append(fluent("mac_connects_to_arg1", ["v1": "\(plugin.network.joined(separator: ", "))"])) }
        if plugin.readsLibrary { parts.append(fluent("mac_reads_your_library")) }
        if plugin.readsFolders { parts.append(fluent("mac_reads_music_folders")) }
        if plugin.readsAudio { parts.append(fluent("mac_reads_audio")) }
        if plugin.controlsPlayback { parts.append(fluent("mac_controls_playback")) }
        if plugin.keepsStorage { parts.append(fluent("mac_keeps_its_own_data")) }
        if !plugin.sandboxed { parts.append(fluent("mac_not_sandboxed")) }
        return parts
    }

    private func load() async {
        guard let api = daemon.api else { return }
        do {
            let answer = try await api.getPlugins(.init())
            guard !Task.isCancelled else { return }
            failure = nil
            catalog = answer
        } catch {
            if !Task.isCancelled { failure = Daemon.describe(error) }
        }
    }

    private func requestedPermissions(_ plugin: Kopuz_V1_PluginInfo) -> [String] {
        plugin.hasUpdate ? plugin.newPermissions : permissions(plugin)
    }

    private func requestInstall(_ plugin: Kopuz_V1_PluginInfo) {
        if requestedPermissions(plugin).isEmpty { install(plugin) }
        else { named = plugin.name; installing = plugin }
    }

    private func install(_ plugin: Kopuz_V1_PluginInfo) {
        guard busy == nil else { return }
        let network = plugin.consent
        busy = plugin.id
        let id = plugin.id
        Task {
            _ = await daemon.perform { try await $0.installPlugin(.with {
                $0.id = id
                $0.network = network
            }) }
            await load()
            await Plugins.shared.load()
            busy = nil
        }
    }

    private func uninstall(_ plugin: Kopuz_V1_PluginInfo) {
        guard busy == nil else { return }
        busy = plugin.id
        let id = plugin.id
        Task {
            _ = await daemon.perform { try await $0.uninstallPlugin(.with { $0.id = id }) }
            await load()
            await Plugins.shared.load()
            busy = nil
        }
    }
}
