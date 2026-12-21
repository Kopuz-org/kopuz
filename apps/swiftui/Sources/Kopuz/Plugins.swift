import AppKit
import KopuzProto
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
        self.actions = (try? await actions.actions) ?? []
        self.panels = (try? await panels.panels) ?? []
    }

    func actions(for place: Kopuz_V1_ActionPlace) -> [PluginAction] {
        actions.filter { $0.places.contains(place) }
    }

    func panels(for place: Kopuz_V1_PanelPlace) -> [PluginPanel] {
        panels.filter { $0.places.contains(place) }
    }

    /// Run an action, asking first for the text it wants when it names a question, and show
    /// what it answers.
    func run(_ action: PluginAction, tracks: [String] = [], album: String? = nil, artist: String? = nil) {
        var input: String?
        if action.hasAsk {
            guard let answer = ask(action.label, action.ask) else { return }
            input = answer
        }
        let request = Kopuz_V1_RunPluginActionRequest.with {
            $0.plugin = action.plugin
            $0.id = action.id
            $0.trackKeys = tracks
            if let album { $0.albumID = album }
            if let artist { $0.artistKey = artist }
            if let input { $0.input = input }
        }
        Task {
            let daemon = Daemon.shared
            guard let answer = await daemon.perform({ try await $0.runPluginAction(request) }) else { return }
            if answer.hasMessage, !answer.message.isEmpty {
                daemon.raise(Notice(level: .info, text: answer.message))
            }
        }
    }

    private func ask(_ title: String, _ question: String) -> String? {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = question
        alert.addButton(withTitle: String(localized: "Run"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 280, height: 24))
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        return alert.runModal() == .alertFirstButtonReturn ? field.stringValue : nil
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
        let actions = plugins.actions(for: place)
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

/// Every plugin panel for a place, one under another, each rendered for its item.
struct PluginPanels: View {
    private var plugins: Plugins { .shared }
    private var daemon: Daemon { .shared }
    let place: Kopuz_V1_PanelPlace
    let target: Kopuz_V1_RenderPluginPanelRequest.OneOf_Target
    var compact = false
    @State private var rendered: [PluginPanel: ([Kopuz_V1_PanelBlock], [String: [Track]])] = [:]

    var body: some View {
        let panels = plugins.panels(for: place)
        let active = panels.compactMap { panel -> (PluginPanel, [Kopuz_V1_PanelBlock], [String: [Track]])? in
            guard let entry = rendered[panel], !entry.0.isEmpty else { return nil }
            return (panel, entry.0, entry.1)
        }
        Group {
            if !active.isEmpty {
                VStack(alignment: .leading, spacing: compact ? 16 : 22) {
                    ForEach(active, id: \.0) { panel, blocks, tracks in
                        PluginPanelView(panel: panel, target: target, compact: compact, blocks: blocks, tracks: tracks)
                    }
                }
            }
        }
        .task(id: "\(panels.map { "\($0.plugin):\($0.id)" }.joined(separator: ","))-\(String(describing: target))") {
            await renderAll(panels)
        }
    }

    private func renderAll(_ panels: [PluginPanel]) async {
        guard let api = daemon.api, !panels.isEmpty else {
            rendered = [:]
            return
        }
        var next: [PluginPanel: ([Kopuz_V1_PanelBlock], [String: [Track]])] = [:]
        for panel in panels {
            guard !Task.isCancelled else { return }
            let request = Kopuz_V1_RenderPluginPanelRequest.with {
                $0.plugin = panel.plugin
                $0.id = panel.id
                $0.target = target
            }
            guard let answer = try? await api.renderPluginPanel(request), !Task.isCancelled else { continue }
            var loaded: [String: [Track]] = [:]
            for block in answer.blocks {
                guard case .tracks(let list) = block.kind, !list.keys.isEmpty else { continue }
                let found = try? await api.getTracksByKeys(.with { $0.keys = list.keys })
                guard !Task.isCancelled else { return }
                loaded[list.keys.joined(separator: ",")] = found?.items ?? []
            }
            next[panel] = (answer.blocks, loaded)
        }
        guard !Task.isCancelled else { return }
        rendered = next
    }
}

private struct PluginPanelView: View {
    let panel: PluginPanel
    let target: Kopuz_V1_RenderPluginPanelRequest.OneOf_Target
    let compact: Bool
    let blocks: [Kopuz_V1_PanelBlock]
    let tracks: [String: [Track]]

    private var padding: CGFloat { compact ? 14 : 28 }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label(panel.title, systemImage: "puzzlepiece.extension")
                .font(compact ? .headline : .title2.bold())
                .padding(.horizontal, padding)
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                self.block(block)
            }
        }
    }

    @ViewBuilder
    private func block(_ block: Kopuz_V1_PanelBlock) -> some View {
        switch block.kind {
        case .heading(let heading):
            Text(heading)
                .font(.headline)
                .padding(.horizontal, padding)
        case .text(let text):
            Text(text)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, padding)
        case .tracks(let list):
            let found = tracks[list.keys.joined(separator: ",")] ?? []
            if !found.isEmpty {
                TrackRows(tracks: found, showsAlbum: !compact) {
                    Playback.shared.play(row: $0, of: found, in: .songs("plugin"))
                }
                .padding(.horizontal, compact ? 4 : 18)
            }
        case .action(let button):
            Button(button.label) { runAction(button.action) }
                .glassButton()
                .padding(.horizontal, padding)
        case nil:
            EmptyView()
        }
    }

    private func runAction(_ id: String) {
        let action = Plugins.shared.actions.first { $0.plugin == panel.plugin && $0.id == id }
            ?? PluginAction.with {
                $0.plugin = panel.plugin
                $0.id = id
                $0.label = panel.title
            }
        switch target {
        case .albumID(let album): Plugins.shared.run(action, album: album)
        case .artistKey(let artist): Plugins.shared.run(action, artist: artist)
        case .trackKey(let track): Plugins.shared.run(action, tracks: [track])
        }
    }
}

/// The plugin catalog: what is installed, what the marketplace offers, and updates waiting.
struct PluginsSettings: View {
    private var daemon: Daemon { .shared }
    @State private var catalog: Kopuz_V1_PluginCatalog?
    @State private var loadError: String?
    @State private var busy: Set<String> = []

    var body: some View {
        SettingsForm {
            if let catalog {
                if catalog.hasMarketplaceError {
                    Section {
                        Label(catalog.marketplaceError, systemImage: "exclamationmark.triangle.fill")
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                let installed = catalog.plugins.filter { $0.hasInstalledVersion }
                let available = catalog.plugins.filter { !$0.hasInstalledVersion }
                Section("Installed") {
                    if installed.isEmpty {
                        Text("No plugins installed").foregroundStyle(.secondary)
                    }
                    ForEach(installed, id: \.id) { row($0) }
                }
                if !available.isEmpty {
                    Section("Available") {
                        ForEach(available, id: \.id) { row($0) }
                    }
                }
            } else if let loadError {
                Section {
                    Label(loadError, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                    Button("Retry") { Task { await load() } }
                }
            } else {
                ProgressView().frame(maxWidth: .infinity)
            }
        }
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") { await load() }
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
                            .help("Official plugin")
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
                        Link("Website", destination: url).font(.caption)
                    }
                }
            }
            Spacer()
            buttons(plugin)
        }
        .padding(.vertical, 4)
    }

    @ViewBuilder
    private func buttons(_ plugin: Kopuz_V1_PluginInfo) -> some View {
        if busy.contains(plugin.id) {
            ProgressView().controlSize(.small)
        } else if plugin.hasInstalledVersion {
            VStack(alignment: .trailing, spacing: 6) {
                if plugin.hasUpdate {
                    Button("Update") { install(plugin, network: plugin.update.network, added: plugin.update.addedHosts) }
                        .glassButton(prominent: true)
                }
                if !plugin.system {
                    Button("Uninstall", role: .destructive) { uninstall(plugin) }
                }
            }
        } else {
            Button("Install") { install(plugin, network: plugin.network, added: plugin.network) }
        }
    }

    private func version(_ plugin: Kopuz_V1_PluginInfo) -> String {
        if plugin.hasInstalledVersion { return plugin.installedVersion }
        return plugin.hasAvailableVersion ? plugin.availableVersion : ""
    }

    private func permissions(_ plugin: Kopuz_V1_PluginInfo) -> [String] {
        var parts: [String] = []
        if !plugin.services.isEmpty { parts.append(plugin.services.joined(separator: ", ")) }
        if !plugin.network.isEmpty { parts.append(String(localized: "Connects to \(plugin.network.joined(separator: ", "))")) }
        if plugin.readsLibrary { parts.append(String(localized: "Reads your library")) }
        if plugin.readsFolders { parts.append(String(localized: "Reads music folders")) }
        if plugin.readsAudio { parts.append(String(localized: "Reads audio")) }
        if plugin.controlsPlayback { parts.append(String(localized: "Controls playback")) }
        if plugin.keepsStorage { parts.append(String(localized: "Keeps its own data")) }
        if !plugin.sandboxed { parts.append(String(localized: "Not sandboxed")) }
        return parts
    }

    private func load() async {
        guard let api = daemon.api else { return }
        do {
            catalog = try await api.getPlugins(.init())
            loadError = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                loadError = Daemon.describe(error)
            }
        }
    }

    private func install(_ plugin: Kopuz_V1_PluginInfo, network: [String], added: [String]) {
        if !added.isEmpty {
            let alert = NSAlert()
            alert.messageText = String(localized: "Allow \(plugin.name) to connect to the internet?")
            alert.informativeText = String(localized: "It will reach \(added.joined(separator: ", ")).")
            alert.addButton(withTitle: String(localized: "Allow"))
            alert.addButton(withTitle: String(localized: "Cancel"))
            guard alert.runModal() == .alertFirstButtonReturn else { return }
        }
        busy.insert(plugin.id)
        let id = plugin.id
        Task {
            defer { busy.remove(id) }
            _ = await daemon.perform { try await $0.installPlugin(.with {
                $0.id = id
                $0.network = network
            }) }
            await load()
            await Plugins.shared.load()
        }
    }

    private func uninstall(_ plugin: Kopuz_V1_PluginInfo) {
        let alert = NSAlert()
        alert.messageText = String(localized: "Uninstall \(plugin.name)?")
        alert.addButton(withTitle: String(localized: "Uninstall"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        alert.buttons.first?.hasDestructiveAction = true
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        busy.insert(plugin.id)
        let id = plugin.id
        Task {
            defer { busy.remove(id) }
            _ = await daemon.perform { try await $0.uninstallPlugin(.with { $0.id = id }) }
            await load()
            await Plugins.shared.load()
        }
    }
}
