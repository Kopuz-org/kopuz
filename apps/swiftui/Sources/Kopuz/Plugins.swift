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
    func run(
        _ action: PluginAction,
        tracks: [String] = [],
        album: String? = nil,
        artist: String? = nil,
        onComplete: (@MainActor () -> Void)? = nil
    ) {
        Task {
            var input: String?
            if action.hasAsk {
                guard let answer = await askSheet(action.label, action.ask) else { return }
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
            let daemon = Daemon.shared
            guard let answer = await daemon.perform({ try await $0.runPluginAction(request) }) else { return }
            if answer.hasMessage, !answer.message.isEmpty {
                daemon.raise(Notice(level: .info, text: answer.message))
            }
            onComplete?()
        }
    }

    /// Asks for text in a sheet on the window.
    private func askSheet(_ title: String, _ question: String) async -> String? {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = question
        alert.addButton(withTitle: String(localized: "Run"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 280, height: 24))
        alert.accessoryView = field
        alert.window.initialFirstResponder = field

        guard let window = NSApp.keyWindow ?? NSApp.mainWindow else {
            return nil
        }
        return await withCheckedContinuation { continuation in
            alert.beginSheetModal(for: window) { response in
                guard response == .alertFirstButtonReturn else {
                    continuation.resume(returning: nil)
                    return
                }
                let text = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
                continuation.resume(returning: text.isEmpty ? nil : field.stringValue)
            }
        }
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
    @State private var renderedTarget: Kopuz_V1_RenderPluginPanelRequest.OneOf_Target?
    @State private var refreshToken = 0

    var body: some View {
        let panels = plugins.panels(for: place)
        let active: [(PluginPanel, [Kopuz_V1_PanelBlock], [String: [Track]])] =
            renderedTarget == target
                ? panels.compactMap { panel in
                    guard let entry = rendered[panel], !entry.0.isEmpty else { return nil }
                    return (panel, entry.0, entry.1)
                }
                : []
        Group {
            if !active.isEmpty {
                VStack(alignment: .leading, spacing: compact ? 16 : 22) {
                    ForEach(active, id: \.0) { panel, blocks, tracks in
                        PluginPanelView(
                            panel: panel,
                            target: target,
                            compact: compact,
                            blocks: blocks,
                            tracks: tracks
                        ) {
                            refreshToken += 1
                        }
                    }
                }
            }
        }
        .task(id: "\(daemon.connected)-\(panels.map { "\($0.plugin):\($0.id)" }.joined(separator: ","))-\(String(describing: target))-\(refreshToken)") {
            await renderAll(panels)
        }
    }

    private func renderAll(_ panels: [PluginPanel]) async {
        if renderedTarget != target {
            rendered = [:]
            renderedTarget = nil
        }
        guard let api = daemon.api, !panels.isEmpty else {
            rendered = [:]
            renderedTarget = target
            return
        }
        let targetValue = target
        let next = await withTaskGroup(
            of: (PluginPanel, [Kopuz_V1_PanelBlock], [String: [Track]])?.self,
            returning: [PluginPanel: ([Kopuz_V1_PanelBlock], [String: [Track]])].self
        ) { group in
            for panel in panels {
                group.addTask {
                    guard !Task.isCancelled else { return nil }
                    let request = Kopuz_V1_RenderPluginPanelRequest.with {
                        $0.plugin = panel.plugin
                        $0.id = panel.id
                        $0.target = targetValue
                    }
                    guard let answer = try? await api.renderPluginPanel(request), !Task.isCancelled else { return nil }
                    var loaded: [String: [Track]] = [:]
                    for block in answer.blocks {
                        guard case .tracks(let list) = block.kind, !list.keys.isEmpty else { continue }
                        let found = (try? await api.getTracksByKeys(.with { $0.keys = list.keys }))?.items ?? []
                        guard !Task.isCancelled else { return nil }
                        let byKey = Dictionary(found.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
                        loaded[list.keys.joined(separator: "\u{1F}")] = list.keys.compactMap { byKey[$0] }
                    }
                    return (panel, answer.blocks, loaded)
                }
            }
            var collected: [PluginPanel: ([Kopuz_V1_PanelBlock], [String: [Track]])] = [:]
            for await result in group {
                if let (panel, blocks, loaded) = result {
                    collected[panel] = (blocks, loaded)
                }
            }
            return collected
        }
        guard !Task.isCancelled else { return }
        rendered = next
        renderedTarget = targetValue
    }
}

private struct PluginPanelView: View {
    let panel: PluginPanel
    let target: Kopuz_V1_RenderPluginPanelRequest.OneOf_Target
    let compact: Bool
    let blocks: [Kopuz_V1_PanelBlock]
    let tracks: [String: [Track]]
    let onActionComplete: @MainActor () -> Void

    private var padding: CGFloat { compact ? 14 : 28 }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Label(panel.title, systemImage: "puzzlepiece.extension")
                .font(compact ? .headline : .title2.bold())
                .lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)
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
                .font(compact ? .subheadline.weight(.semibold) : .headline)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, padding)
        case .text(let text):
            Text(text)
                .font(compact ? .callout : .body)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, padding)
        case .tracks(let list):
            let found = tracks[list.keys.joined(separator: "\u{1F}")] ?? []
            if !found.isEmpty {
                TrackRows(tracks: found, showsAlbum: !compact) {
                    Playback.shared.play(row: $0, of: found, in: .songs("plugin"))
                }
                .padding(.horizontal, compact ? 4 : 18)
            }
        case .action(let button):
            Button(button.label) { runAction(button.action) }
                .chromeButton()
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
        case .albumID(let album): Plugins.shared.run(action, album: album, onComplete: onActionComplete)
        case .artistKey(let artist): Plugins.shared.run(action, artist: artist, onComplete: onActionComplete)
        case .trackKey(let track): Plugins.shared.run(action, tracks: [track], onComplete: onActionComplete)
        }
    }
}

private struct PendingPluginInstall: Identifiable {
    let id = UUID()
    let plugin: Kopuz_V1_PluginInfo
    let network: [String]
    /// New hosts, and the grants below for what more the plugin may do.
    let addedHosts: [String]
    let isUpdate: Bool
}

/// The plugin catalog: what is installed, what the marketplace offers, and updates waiting.
struct PluginsSettings: View {
    private var daemon: Daemon { .shared }
    @State private var catalog: Kopuz_V1_PluginCatalog?
    @State private var loadError: String?
    @State private var busy: Set<String> = []
    @State private var pendingInstall: PendingPluginInstall?

    var body: some View {
        SettingsForm {
            if let loadError {
                Section {
                    HStack(spacing: 12) {
                        Label(loadError, systemImage: "exclamationmark.triangle.fill")
                            .foregroundStyle(.red)
                            .fixedSize(horizontal: false, vertical: true)
                        Spacer(minLength: 8)
                        Button("Retry") { Task { await load() } }
                    }
                }
            }
            if let catalog {
                if catalog.hasMarketplaceError {
                    Section {
                        HStack(spacing: 12) {
                            Label(catalog.marketplaceError, systemImage: "exclamationmark.triangle.fill")
                                .foregroundStyle(.orange)
                                .fixedSize(horizontal: false, vertical: true)
                            Spacer(minLength: 8)
                            Button("Retry") { Task { await load() } }
                        }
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
            } else if loadError == nil {
                Section {
                    ProgressView().frame(maxWidth: .infinity)
                }
            }
        }
        .sheet(item: $pendingInstall) { request in
            PluginConsentSheet(request: request) {
                performInstall(request.plugin, network: request.network)
            }
        }
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") { await load() }
    }

    private func row(_ plugin: Kopuz_V1_PluginInfo) -> some View {
        let ver = version(plugin)
        let homepageURL = plugin.hasHomepage ? URL(string: plugin.homepage) : nil
        return HStack(alignment: .top, spacing: 12) {
            Image(systemName: plugin.integration ? "link" : "puzzlepiece.extension.fill")
                .font(.body.weight(.semibold))
                .foregroundStyle(.tint)
                .frame(width: 30, height: 30)
                .background(.tint.opacity(0.12), in: .rect(cornerRadius: 7, style: .continuous))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Text(plugin.name)
                        .font(.headline)
                        .lineLimit(1)
                    if plugin.origin == .official {
                        Image(systemName: "checkmark.seal.fill")
                            .foregroundStyle(.tint)
                            .help("Official plugin")
                            .accessibilityLabel("Official plugin")
                    }
                    if !ver.isEmpty {
                        Text(ver)
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                if !plugin.description_p.isEmpty {
                    Text(plugin.description_p)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if !plugin.sandboxed {
                    Label("Not sandboxed", systemImage: "exclamationmark.shield.fill")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.orange)
                }
                let reach = permissions(plugin)
                if !reach.isEmpty {
                    Text(reach.joined(separator: " · "))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if !plugin.author.isEmpty || homepageURL != nil {
                    HStack(spacing: 10) {
                        if !plugin.author.isEmpty {
                            Text(plugin.author).font(.caption).foregroundStyle(.secondary)
                        }
                        if let homepageURL {
                            Link("Website", destination: homepageURL).font(.caption)
                        }
                    }
                }
            }
            Spacer(minLength: 8)
            buttons(plugin)
                .fixedSize()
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
                    Button("Update") {
                        requestInstall(plugin, network: plugin.update.network, added: plugin.update.addedHosts, isUpdate: true)
                    }
                    .buttonStyle(.borderedProminent)
                }
                if !plugin.system {
                    Button("Uninstall", role: .destructive) { uninstall(plugin) }
                }
            }
        } else {
            Button("Install") {
                requestInstall(plugin, network: plugin.network, added: plugin.network, isUpdate: false)
            }
        }
    }

    private func version(_ plugin: Kopuz_V1_PluginInfo) -> String {
        if plugin.hasInstalledVersion {
            if plugin.hasUpdate, !plugin.update.version.isEmpty, plugin.update.version != plugin.installedVersion {
                return "\(plugin.installedVersion) → \(plugin.update.version)"
            }
            return plugin.installedVersion
        }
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
        return parts
    }

    private func needsConsent(_ plugin: Kopuz_V1_PluginInfo, added: [String], isUpdate: Bool) -> Bool {
        if !added.isEmpty || !plugin.sandboxed { return true }
        if !isUpdate {
            return plugin.readsFolders || plugin.readsAudio || plugin.readsLibrary
                || plugin.controlsPlayback || plugin.keepsStorage
        }
        return false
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

    private func requestInstall(_ plugin: Kopuz_V1_PluginInfo, network: [String], added: [String], isUpdate: Bool) {
        if needsConsent(plugin, added: added, isUpdate: isUpdate) {
            pendingInstall = PendingPluginInstall(plugin: plugin, network: network, addedHosts: added, isUpdate: isUpdate)
        } else {
            performInstall(plugin, network: network)
        }
    }

    private func performInstall(_ plugin: Kopuz_V1_PluginInfo, network: [String]) {
        guard !busy.contains(plugin.id) else { return }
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
        let id = plugin.id
        guard !busy.contains(id) else { return }
        ConfirmCenter.shared.ask(
            String(localized: "Uninstall \(plugin.name)?"),
            message: String(localized: "Its actions, panels, and settings will be removed from Kopuz."),
            confirmTitle: String(localized: "Uninstall"),
            destructive: true,
            in: .settings
        ) {
            busy.insert(id)
            Task {
                defer { busy.remove(id) }
                _ = await daemon.perform { try await $0.uninstallPlugin(.with { $0.id = id }) }
                await load()
                await Plugins.shared.load()
            }
        }
    }
}

/// What an update newly asks to do. The daemon lists these among its new hosts.
enum PluginGrant: String, CaseIterable {
    case playback = "$playback:control"
    case library = "$library:read"
    case audio = "$audio:read"
    case storage = "$storage:own"
    case folders = "$folders:read"

    static func hosts(in added: [String]) -> [String] {
        added.filter { PluginGrant(rawValue: $0) == nil }
    }
}

private struct PluginConsentSheet: View {
    let request: PendingPluginInstall
    let onAllow: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let plugin = request.plugin
        let hosts = PluginGrant.hosts(in: request.addedHosts)
        let asks = { (grant: PluginGrant) in request.addedHosts.contains(grant.rawValue) }
        let readsFolders = plugin.readsFolders || asks(.folders)
        let readsAudio = plugin.readsAudio || asks(.audio)
        let readsLibrary = plugin.readsLibrary || asks(.library)
        let controlsPlayback = plugin.controlsPlayback || asks(.playback)
        let keepsStorage = plugin.keepsStorage || asks(.storage)
        let hasPermissions = !hosts.isEmpty || readsFolders || readsAudio || readsLibrary || controlsPlayback || keepsStorage
        SheetScaffold(
            verbatim: request.isUpdate
                ? String(localized: "Update \(plugin.name)?")
                : String(localized: "Install \(plugin.name)?"),
            subtitle: String(localized: "Review the permissions this plugin requests before continuing."),
            width: 440,
            height: plugin.sandboxed ? 340 : 400,
            minHeight: 280
        ) {
            GroupedSettingsForm {
                if !plugin.sandboxed {
                    Section {
                        HStack(alignment: .top, spacing: 10) {
                            Image(systemName: "exclamationmark.shield.fill")
                                .foregroundStyle(.orange)
                                .frame(width: 20)
                                .accessibilityHidden(true)
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Runs outside the plugin sandbox")
                                Text("This plugin executes native code with full access to your user account.")
                                    .font(.callout)
                                    .foregroundStyle(.secondary)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                    }
                }
                if hasPermissions {
                    Section("Permissions") {
                        if !hosts.isEmpty {
                            HStack(alignment: .top, spacing: 10) {
                                Image(systemName: "network")
                                    .foregroundStyle(.secondary)
                                    .frame(width: 20)
                                    .accessibilityHidden(true)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(request.isUpdate ? "New network hosts" : "Network access")
                                    Text(hosts.joined(separator: ", "))
                                        .font(.callout)
                                        .foregroundStyle(.secondary)
                                        .fixedSize(horizontal: false, vertical: true)
                                }
                            }
                        }
                        if readsFolders {
                            Label("Reads files in your selected music folders", systemImage: "folder")
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        if readsAudio {
                            Label("Reads decoded audio from library tracks", systemImage: "waveform")
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        if readsLibrary {
                            Label("Reads your library tracks, playlists, and favorites", systemImage: "music.note.list")
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        if controlsPlayback {
                            Label("Controls playback and modifies your queue", systemImage: "play.circle")
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        if keepsStorage {
                            Label("Stores persistent plugin data locally", systemImage: "internaldrive")
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
            }
        } actions: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button(request.isUpdate ? "Allow and Update" : "Allow and Install") {
                dismiss()
                onAllow()
            }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(.defaultAction)
        }
    }
}
