import AppKit
import KopuzProto
import SwiftUI

struct ContentView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @FocusState private var searchFocused: Bool
    /// The first connection has loaded everything the sidebar lists. Until then the window is
    /// covered, and rows added one load at a time would only be laid out again and again.
    @State private var started = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    var body: some View {
        @Bindable var shell = shell
        let ready = daemon.connected && daemon.sourcesLoaded && !daemon.sources.isEmpty
        let fatalConnection: Bool = switch daemon.connectionPhase {
        case .protocolMismatch, .failed: true
        case .starting, .reconnecting: false
        }
        let hideToolbar = shell.fullPlayer
            || (!daemon.connected && fatalConnection)
            || (daemon.connected && !daemon.sourcesLoaded && daemon.sourcesError != nil)
            || (daemon.connected && daemon.sourcesLoaded && daemon.sources.isEmpty)

        NavigationSplitView {
            Group {
                if started {
                    Sidebar()
                } else {
                    List {}.listStyle(.sidebar)
                }
            }
            .themedColumn()
            .modifier(SidebarWidth())
        } detail: {
            DetailColumn()
        }
        .toolbar(removing: .title)
        .toolbar(hideToolbar ? .hidden : .visible, for: .windowToolbar)
        .windowToolbarFullScreenVisibility(hideToolbar ? .onHover : .visible)
        .searchable(text: $shell.query, placement: .toolbar, prompt: Text(fluent("search")))
        .searchFocused($searchFocused)
        .onChange(of: shell.focusSearch) { searchFocused = true }
        .onChange(of: daemon.connected, initial: true) { _, connected in
            if connected {
                started = true
            } else {
                Palette.shared.isOpen = false
            }
        }
        .searchSuggestions { SearchSuggestionList() }
        .task(id: shell.query) { await shell.loadSuggestions() }
        .inspector(isPresented: $shell.inspector) {
            InspectorPane()
                .themedColumn()
                // Toolbar content of its own gives the inspector its section of the window
                // toolbar, and with it the full height of the window.
                .toolbar {
                    Spacer()
                    InspectorToggle()
                }
                .modifier(InspectorWidth())
        }
        .accessibilityHidden(shell.fullPlayer || !ready)
        .onGeometryChange(for: CGFloat.self) { ($0.size.width / 20).rounded(.down) * 20 } action: {
            ColumnRoom.shared.width = $0
        }
        .clearToolbar()
        .background { FullScreenToolbarFix() }
        .background { SearchFieldWidth(compact: shell.inspector) }
        .overlay { NowPlayingOverlay() }
        .overlay { SnowOverlay() }
        .overlay { PaletteOverlay() }
        .overlay { StartupGateOverlay() }
        .overlay(alignment: .bottom) { NoticeOverlay() }
        .background { ShellSheets() }
        .transaction { if reduceMotion { $0.disablesAnimations = true } }
        // The daemon also moves to another source by itself, when the internet drops, and every open
        // page and result belongs to the source it left. What plays stays on screen.
        .onChange(of: daemon.activeSource?.id) { old, new in
            guard let old, let new, old != new else { return }
            let playerOpen = shell.fullPlayer
            shell.select(.home)
            shell.fullPlayer = playerOpen
        }
        .task(id: daemon.connected) {
            guard daemon.connected else { return }
            await Preferences.shared.load()
            async let plugins: Void = Plugins.shared.load()
            async let hub: Void = Hub.shared.load()
            _ = await (plugins, hub)
            Shell.shared.validatePanels(available: !Plugins.shared.panels(for: .nowPlaying).isEmpty)
            Shell.shared.validateJam(available: Hub.shared.signedIn || Hub.shared.room != nil)
        }
        .onChange(of: daemon.configRevision) {
            guard daemon.connected else { return }
            Task { await Preferences.shared.load() }
        }
    }

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }
}

/// The window's width in steps of 20 points, so a resize redraws only the two column limits, and
/// only when one can change. The sidebar and inspector belong to separate split views; the limits
/// keep at least 375 points between them for the header actions and transport.
@MainActor
@Observable
private final class ColumnRoom {
    static let shared = ColumnRoom()
    var width: CGFloat = 1280
    var extra: CGFloat { max(0, width - 900) }
}

private struct SidebarWidth: ViewModifier {
    func body(content: Content) -> some View {
        content.navigationSplitViewColumnWidth(
            min: 200,
            ideal: 224,
            max: Shell.shared.inspector ? min(300, 225 + ColumnRoom.shared.extra * 0.4) : 300
        )
    }
}

private struct InspectorWidth: ViewModifier {
    func body(content: Content) -> some View {
        content.inspectorColumnWidth(min: 260, ideal: 290, max: min(380, 300 + ColumnRoom.shared.extra * 0.6))
    }
}

private struct FullScreenToolbarFix: View {
    @Environment(\.windowIsFullScreen) private var fullScreen

    var body: some View {
        if #available(macOS 26.0, *), fullScreen {
            FullScreenToolbar()
        }
    }
}

/// Once focused, the toolbar's search field asks for a width that pushes the inspector's toggle out
/// of its section and into the overflow menu, and it keeps asking. While the inspector is open the
/// field asks for no more than fits beside the toggle.
private struct SearchFieldWidth: NSViewRepresentable {
    let compact: Bool

    func makeNSView(context: Context) -> Probe { Probe() }
    func updateNSView(_ probe: Probe, context: Context) {
        probe.compact = compact
        probe.apply()
    }

    final class Probe: NSView {
        var compact = false
        private var natural: CGFloat?
        private var observer: NSObjectProtocol?

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let observer { NotificationCenter.default.removeObserver(observer) }
            observer = nil
            guard let window else { return }
            observer = NotificationCenter.default.addObserver(
                forName: NSWindow.didUpdateNotification, object: window, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.apply() }
            }
            apply()
        }

        func apply() {
            guard let search = window?.toolbar?.items.lazy.compactMap({ $0 as? NSSearchToolbarItem }).first else { return }
            if natural == nil { natural = search.preferredWidthForSearchField }
            guard let natural else { return }
            let width = compact ? min(natural, 190) : natural
            if search.preferredWidthForSearchField != width { search.preferredWidthForSearchField = width }
        }
    }
}

/// Detail navigation stack. A pushed page replaces everything in the detail column, whatever is
/// attached to the stack included, so each page carries its own `PlayerBar`.
private struct DetailColumn: View {
    private var shell: Shell { .shared }

    var body: some View {
        @Bindable var shell = shell
        NavigationStack(path: $shell.path) {
            page
                .withPlayerBar()
                .shellToolbar()
                .navigationDestination(for: Route.self) { route in
                    destination(for: route)
                        .withPlayerBar()
                        .shellToolbar()
                        .navigationBarBackButtonHidden()
                }
        }
        // Search swaps the whole stack, results for the pages that were open; sliding those
        // off as a pop would show the page under them for a moment.
        .transaction(value: shell.searching) { $0.disablesAnimations = true }
    }

    @ViewBuilder
    private func destination(for route: Route) -> some View {
        switch route {
        case .album(let id, let title): AlbumPage(id: id, title: title)
        case .artist(let key, let name): ArtistPage(key: key, name: name)
        case .playlist(let id): PlaylistPage(id: id)
        case .playlistFolder(let id): PlaylistsPage(folderID: id)
        case .folder(let path): FoldersPage(initialPath: path)
        case .genre(let name): GenrePage(genre: name)
        case .catalog(let kind, let id, let title): CatalogDetailPage(kind: kind, id: id, title: title)
        }
    }

    @ViewBuilder
    private var page: some View {
        if shell.searching {
            SearchPage(query: shell.query)
        } else {
            switch shell.section ?? .home {
            case .home: HomePage()
            case .library: LibraryPage()
            case .favorites: FavoritesPage()
            case .discover: DiscoverPage()
            case .radio: RadioPage()
            case .genres: GenresPage()
            case .stats: StatsPage()
            case .downloads: DownloadsPage()
            case .folders: FoldersPage()
            case .playlist(let id): PlaylistPage(id: id).id(id)
            case .playlistFolder(let id): PlaylistsPage(folderID: id).id(id)
            }
        }
    }
}

private struct NowPlayingOverlay: View {
    private var shell: Shell { .shared }
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    var body: some View {
        Group {
            if shell.fullPlayer {
                NowPlayingView()
                    .transition(reduceMotion ? .opacity : .move(edge: .bottom))
            }
        }
        .animation(NowPlayingView.motion(reduced: reduceMotion), value: shell.fullPlayer)
    }
}

private struct PaletteOverlay: View {
    private var palette: Palette { .shared }
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    var body: some View {
        Group {
            if palette.isOpen {
                PaletteView()
                    .transition(.opacity.combined(with: .scale(scale: 0.98, anchor: .top)))
                    .accessibilityAddTraits(.isModal)
            }
        }
        .animation(reduceMotion ? nil : .snappy(duration: 0.18), value: palette.isOpen)
    }
}

private struct StartupGateOverlay: View {
    private var daemon: Daemon { .shared }
    @Environment(\.themeColors) private var colors

    var body: some View {
        if !daemon.connected {
            Connecting()
                .accessibilityAddTraits(.isModal)
        } else if !daemon.sourcesLoaded {
            if let error = daemon.sourcesError {
                SourcesLoadError(message: error)
                    .accessibilityAddTraits(.isModal)
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(colors["bg"] ?? Color(nsColor: .windowBackgroundColor), ignoresSafeAreaEdges: .all)
            }
        } else if daemon.sources.isEmpty {
            Welcome()
                .accessibilityAddTraits(.isModal)
        }
    }
}

private struct NoticeOverlay: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.colorScheme) private var scheme
    @Environment(\.glassTint) private var glassTint
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    private var bottomPadding: CGFloat {
        if shell.fullPlayer { return 58 }
        let ready = daemon.connected && daemon.sourcesLoaded && !daemon.sources.isEmpty
        return ready ? PlayerBar.clearance + 4 : 24
    }

    var body: some View {
        Group {
            if let notice = daemon.notice {
                HStack(spacing: 8) {
                    NoticeToast(notice: notice)
                    Button {
                        daemon.dismissNotice()
                    } label: {
                        Image(systemName: "xmark")
                            .font(.system(size: 11, weight: .semibold))
                    }
                    .chromeButton(circle: true)
                    .controlSize(.regular)
                    .accessibilityLabel("Dismiss notification")
                }
                .frame(maxWidth: 560)
                .padding(.horizontal, 16)
                .padding(.bottom, bottomPadding)
                .transition(.move(edge: .bottom).combined(with: .opacity))
                .onHover { daemon.setNoticeHovering($0) }
                .onDisappear { daemon.setNoticeHovering(false) }
            }
        }
        .environment(\.colorScheme, shell.fullPlayer ? .dark : scheme)
        .environment(\.glassTint, shell.fullPlayer ? nil : glassTint)
        .animation(reduceMotion ? nil : .snappy, value: daemon.notice)
    }
}

private struct ShellSheets: View {
    private var shell: Shell { .shared }

    var body: some View {
        @Bindable var shell = shell
        Color.clear
            .confirmHost(.main)
            .sheet(isPresented: $shell.addingSource) {
                AddSourceSheet { _ in }
            }
            .sheet(isPresented: $shell.quickControls) {
                QuickControlsSheet()
            }
            .sheet(isPresented: $shell.importingPlaylist) { PlaylistImportSheet() }
            .sheet(isPresented: $shell.customizingSidebar) { SidebarCustomizeSheet() }
            .sheet(item: $shell.prompt) { prompt in
                PlaylistNamePrompt(prompt: prompt)
            }
            .sheet(item: $shell.folderPrompt) { prompt in
                FolderNamePrompt(prompt: prompt)
            }
            .sheet(item: $shell.editing) { track in
                MetadataEditor(track: track)
            }
            .sheet(item: Bindable(TagSheets.shared).sheet) { $0 }
            .modifier(DiagnosticsQuestion())
    }
}

/// Asks once whether to send diagnostics. The answer is saved either way, which ends the asking.
private struct DiagnosticsQuestion: ViewModifier {
    private var preferences: Preferences { .shared }
    @State private var asking = false

    private var unanswered: Bool {
        Daemon.shared.connected && preferences.view != nil && !Daemon.shared.sources.isEmpty
            && !preferences.config.hasLogCollectionEnabled && preferences.lock(.logCollectionEnabled) == nil
    }

    func body(content: Content) -> some View {
        content
            .onChange(of: unanswered, initial: true) { asking = unanswered }
            .alert(fluent("log_collection_prompt_title"), isPresented: $asking) {
                Button(fluent("log_collection_enable")) { answer(true) }
                Button(fluent("log_collection_keep_disabled"), role: .cancel) { answer(false) }
            } message: {
                Text(verbatim: fluent("log_collection_prompt_body"))
            }
    }

    private func answer(_ on: Bool) {
        preferences.edit(.logCollectionEnabled(.with { $0.value = on })) { $0.logCollectionEnabled = on }
    }
}

private struct QuickControlsSheet: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        SheetScaffold(
            title: "Integration Controls",
            width: 440,
            height: 360,
            minHeight: 300
        ) {
            GroupedSettingsForm { IntegrationControls(quick: true) }
        } actions: {
            Button("Done") { dismiss() }
                .keyboardShortcut(.defaultAction)
        }
        .onExitCommand { dismiss() }
    }
}

private struct FolderNamePrompt: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    let prompt: FolderPrompt
    @State private var name = ""
    @State private var saving = false
    @State private var error: String?
    @State private var task: Task<Void, Never>?
    @FocusState private var focused: Bool

    var body: some View {
        SheetScaffold(
            title: title,
            subtitle: subtitle,
            error: error,
            busy: saving,
            width: 380,
            height: 186
        ) {
            VStack(alignment: .leading, spacing: 10) {
                TextField("Name", text: $name, prompt: Text("Folder Name"))
                    .textFieldStyle(.roundedBorder)
                    .labelsHidden()
                    .focused($focused)
                    .onSubmit(submit)
            }
            .padding(18)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
        } actions: {
            if saving {
                ProgressView().controlSize(.small)
            }
            Button("Cancel", role: .cancel) {
                task?.cancel()
                dismiss()
            }
            .keyboardShortcut(.cancelAction)
            Button(isNew ? "Create" : "Rename", action: submit)
                .keyboardShortcut(.defaultAction)
                .disabled(!canSubmit)
        }
        .onAppear {
            if case .rename(let folder) = prompt { name = folder.name }
            focused = true
        }
        .onDisappear { task?.cancel() }
    }

    private var isNew: Bool {
        if case .new = prompt { return true }
        return false
    }

    private var title: LocalizedStringKey {
        isNew ? "New Folder" : "Rename Folder"
    }

    private var subtitle: String? {
        if case .new(let playlist?) = prompt {
            return String(localized: "\u{201C}\(playlist.name)\u{201D} moves into it.")
        }
        return nil
    }

    private var trimmed: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var canSubmit: Bool {
        guard !saving, !trimmed.isEmpty else { return false }
        if case .rename(let folder) = prompt { return trimmed != folder.name }
        return true
    }

    private func submit() {
        guard canSubmit else { return }
        guard let api = daemon.api else {
            error = fluent("daemon_unreachable")
            return
        }
        let value = trimmed
        saving = true
        error = nil
        task = Task {
            defer { saving = false }
            do {
                switch prompt {
                case .new(let playlist):
                    let folder = try await api.createPlaylistFolder(.with { $0.name = value })
                    guard !Task.isCancelled else { return }
                    if let playlist {
                        do {
                            _ = try await api.movePlaylist(.with {
                                $0.playlistID = playlist.id
                                $0.folderID = folder.id
                            })
                        } catch {
                            if !Task.isCancelled {
                                daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
                            }
                        }
                    }
                case .rename(let folder):
                    _ = try await api.renamePlaylistFolder(.with {
                        $0.id = folder.id
                        $0.name = value
                    })
                }
                guard !Task.isCancelled else { return }
                await daemon.loadPlaylists()
                dismiss()
            } catch {
                if !Task.isCancelled { self.error = Daemon.describe(error) }
            }
        }
    }
}

struct Sidebar: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private var layout: SidebarLayout { .shared }
    @Environment(\.sidebarRowSize) private var systemRowSize
    @AppStorage("sidebar.playlists") private var playlistsExpanded = true
    @State private var expandedFolders: Set<String> = []
    @State private var playlistsByFolder: [String: [Playlist]] = [:]
    @State private var unfiledPlaylists: [Playlist] = []

    /// A Library tab with a row of its own is selected there, and on the Library row otherwise.
    private var selection: Binding<SidebarTarget?> {
        Binding(
            get: {
                guard !shell.searching, let section = shell.section else { return nil }
                let tab = SidebarTarget.tab(shell.libraryTab)
                let hasRow = layout.order.contains { $0.target == tab && layout.isShown($0) }
                return section == .library && hasRow ? tab : .page(section)
            },
            set: { next in
                switch next {
                case .page(let destination): shell.select(destination)
                case .tab(let tab): shell.openLibrary(tab)
                case nil: break
                }
            }
        )
    }

    private var showPlaylistsSection: Bool {
        daemon.capabilities.playlists != .none
            || daemon.capabilities.folders
            || !daemon.playlists.isEmpty
            || !daemon.folders.isEmpty
    }

    var body: some View {
        List(selection: selection) {
            ForEach(Array(layout.blocks(daemon.capabilities).enumerated()), id: \.offset) { _, block in
                switch block {
                case .pages(let items): Section { rows(items) }
                case .pinned: PinnedSection()
                case .playlists: if showPlaylistsSection { playlistsSection }
                }
            }
        }
        .environment(\.sidebarRowSize, layout.size.resolved(system: systemRowSize))
        .listStyle(.sidebar)
        .topBar {
            VStack(spacing: 0) {
                SourceMenu()
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                Divider()
                    .opacity(0.35)
            }
        }
        .bottomBar {
            VStack(spacing: 0) {
                SidebarStatus()
                Button {
                    shell.customizingSidebar = true
                } label: {
                    Label("Customize Sidebar", systemImage: "slider.horizontal.3")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(.rect)
                }
                .buttonStyle(.accessoryBar)
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
            }
        }
        .background { Reselection() }
        .task(id: "\(daemon.connected)-\(daemon.activeSource?.id ?? "")") { await Pins.shared.load() }
        .onAppear {
            rebuildPlaylistGroups()
            revealActivePlaylistFolder()
        }
        .onChange(of: daemon.playlists) { rebuildPlaylistGroups() }
        .onChange(of: daemon.folders) {
            rebuildPlaylistGroups()
            revealActivePlaylistFolder()
        }
        .onChange(of: shell.section) { revealActivePlaylistFolder() }
    }

    private var playlistsSection: some View {
        Section(isExpanded: $playlistsExpanded) {
            ForEach(daemon.folders, id: \.id) { folder in
                let expanded = expandedFolders.contains(folder.id)
                let members = playlistsByFolder[folder.id] ?? []
                FolderRow(
                    folder: folder,
                    selected: !shell.searching && shell.section == .playlistFolder(folder.id),
                    expanded: expanded,
                    hasMembers: !members.isEmpty,
                    toggleExpand: {
                        if expanded { expandedFolders.remove(folder.id) }
                        else { expandedFolders.insert(folder.id) }
                    }
                )
                if expanded {
                    ForEach(members, id: \.id) { playlist in
                        PlaylistRow(
                            playlist: playlist,
                            selected: !shell.searching && shell.section == .playlist(playlist.id),
                            indented: true
                        )
                    }
                }
            }
            ForEach(unfiledPlaylists, id: \.id) { playlist in
                PlaylistRow(
                    playlist: playlist,
                    selected: !shell.searching && shell.section == .playlist(playlist.id)
                )
            }
        } header: {
            HStack(spacing: 6) {
                Text(fluent("playlists"))
                Spacer()
                playlistsHeaderAction
            }
            .contentShape(.rect)
            .contextMenu { SidebarItemMenu(item: .playlists) }
        }
    }

    @ViewBuilder
    private var playlistsHeaderAction: some View {
        let canCreatePlaylist = daemon.capabilities.playlists != .none
        let canCreateFolder = daemon.capabilities.folders
        if canCreatePlaylist && canCreateFolder {
            Menu {
                Button("New Playlist…", systemImage: "music.note.list") {
                    shell.prompt = .newPlaylist([])
                }
                Button("New Folder…", systemImage: "folder.badge.plus") {
                    shell.folderPrompt = .new(moving: nil)
                }
            } label: {
                Image(systemName: "plus")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 20, height: 18)
                    .contentShape(.rect)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .padding(.trailing, 4)
            .help("New Playlist or Folder")
            .accessibilityLabel("New Playlist or Folder")
        } else if canCreatePlaylist {
            Button {
                shell.prompt = .newPlaylist([])
            } label: {
                Image(systemName: "plus")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 20, height: 18)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .padding(.trailing, 4)
            .help("New Playlist…")
            .accessibilityLabel("New Playlist")
        } else if canCreateFolder {
            Button {
                shell.folderPrompt = .new(moving: nil)
            } label: {
                Image(systemName: "plus")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .frame(width: 20, height: 18)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .padding(.trailing, 4)
            .help("New Folder…")
            .accessibilityLabel("New Folder")
        }
    }

    private func rebuildPlaylistGroups() {
        let filed = Set(daemon.folders.flatMap(\.playlistIds))
        var byFolder: [String: [Playlist]] = [:]
        byFolder.reserveCapacity(daemon.folders.count)
        let byID = Dictionary(daemon.playlists.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        for folder in daemon.folders {
            byFolder[folder.id] = folder.playlistIds.compactMap { byID[$0] }
        }
        playlistsByFolder = byFolder
        unfiledPlaylists = daemon.playlists.filter { !filed.contains($0.id) }
    }

    private func revealActivePlaylistFolder() {
        guard case .playlist(let id)? = shell.section,
              let holder = daemon.folders.first(where: { $0.playlistIds.contains(id) }) else { return }
        expandedFolders.insert(holder.id)
    }

    private func rows(_ items: [SidebarItem]) -> some View {
        ForEach(items) { item in
            if let target = item.target {
                Label {
                    Text(item.title)
                } icon: {
                    SidebarIcon(symbol: item.symbol, active: selection.wrappedValue == target)
                }
                .lineLimit(1)
                .tag(target)
                .contextMenu { SidebarItemMenu(item: item) }
            }
        }
        .onMove { layout.move(in: items, from: $0, to: $1) }
    }

    static func listen(_ capabilities: Kopuz_V1_SourceCapabilities) -> [Destination] {
        var destinations: [Destination] = [.home, .library]
        if capabilities.discover || !capabilities.pages.isEmpty { destinations.append(.discover) }
        destinations.append(.radio)
        return destinations
    }

    static func library(_ capabilities: Kopuz_V1_SourceCapabilities) -> [Destination] {
        var destinations: [Destination] = [.favorites, .genres]
        if capabilities.scanFolders { destinations.append(.folders) }
        destinations += [.downloads, .stats]
        return destinations
    }
}

private extension View {
    func shellToolbar() -> some View { modifier(ShellToolbar()) }
}

/// A pushed page replaces the toolbar's items, so each page adds Back and Forward itself.
private struct ShellToolbar: ViewModifier {
    func body(content: Content) -> some View {
        let shell = Shell.shared
        let daemon = Daemon.shared
        let ready = daemon.connected && daemon.sourcesLoaded && !daemon.sources.isEmpty
        content
            .toolbar {
                ToolbarItemGroup(placement: .navigation) {
                    Button("Back", systemImage: "chevron.backward") { Command.back.run() }
                        .disabled(!ready || shell.path.isEmpty)
                        .help("Back")
                    Button("Forward", systemImage: "chevron.forward") { Command.forward.run() }
                        .disabled(!ready || !shell.canGoForward)
                        .help("Forward")
                }
            }
    }
}

/// The inspector contributes its toolbar even when closed. The toggle then sits
/// beside the collapsed search field at the trailing edge of the page.
private struct InspectorToggle: View {
    var body: some View {
        let shell = Shell.shared
        let daemon = Daemon.shared
        let ready = daemon.connected && daemon.sourcesLoaded && !daemon.sources.isEmpty
        Button(shell.inspector ? "Hide Inspector" : "Show Inspector", systemImage: "sidebar.trailing") {
            shell.inspector.toggle()
        }
        .disabled(!ready)
        .help(shell.inspector ? "Hide Inspector" : "Show Inspector")
    }
}

/// A sidebar glyph fitted to one box, subdued unless the person asked for accent colored icons.
struct SidebarIcon: View {
    let symbol: String
    var active = false
    @Environment(\.backgroundProminence) private var prominence
    @Environment(\.sidebarRowSize) private var rowSize

    var body: some View {
        let glyph: CGFloat = rowSize == .small ? 13 : rowSize == .large ? 19 : 16
        Image(systemName: symbol)
            .resizable()
            .scaledToFit()
            .frame(maxWidth: glyph, maxHeight: glyph - 1)
            .frame(width: glyph + 4, height: glyph + 2)
            .foregroundStyle(style)
    }

    private var style: AnyShapeStyle {
        if prominence == .increased { return AnyShapeStyle(.primary) }
        if SidebarLayout.shared.tintedIcons { return AnyShapeStyle(.tint) }
        return active ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary)
    }
}

/// The folder whose arrow the pointer is on, as a click there is not one on its row.
@MainActor
private enum FolderDisclosure {
    static var hovered: String?
}

private struct FolderRow: View {
    let folder: Kopuz_V1_PlaylistFolderInfo
    let selected: Bool
    let expanded: Bool
    let hasMembers: Bool
    let toggleExpand: () -> Void
    @Environment(\.backgroundProminence) private var prominence

    var body: some View {
        HStack(spacing: 4) {
            Label {
                Text(folder.name)
                    .lineLimit(1)
                    .truncationMode(.tail)
            } icon: {
                SidebarIcon(symbol: "folder", active: selected)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if hasMembers {
                Button(action: toggleExpand) {
                    Image(systemName: expanded ? "chevron.down" : "chevron.forward")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(selected || prominence == .increased ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
                        .frame(width: 24, height: 24)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .onHover { inside in
                    if inside {
                        FolderDisclosure.hovered = folder.id
                    } else if FolderDisclosure.hovered == folder.id {
                        FolderDisclosure.hovered = nil
                    }
                }
                .onDisappear {
                    if FolderDisclosure.hovered == folder.id { FolderDisclosure.hovered = nil }
                }
                .accessibilityLabel(expanded ? "Collapse folder" : "Expand folder")
            }
        }
        .tag(SidebarTarget.page(.playlistFolder(folder.id)))
        .contextMenu { FolderMenu(folder: folder) }
    }
}

/// A playlist with its cover, or its first song's when it has none of its own, so streaming
/// playlists without artwork still read as playlists. Only an empty one shows a glyph.
private struct PlaylistRow: View {
    private var daemon: Daemon { .shared }
    @Environment(\.backgroundProminence) private var prominence
    let playlist: Playlist
    var selected = false
    var indented = false

    /// Drops take track keys such as `ytmusic:...`, not any dragged text.
    var body: some View {
        let accentStyle: AnyShapeStyle = (selected || prominence == .increased)
            ? AnyShapeStyle(.primary)
            : AnyShapeStyle(.secondary)
        Label {
            HStack(spacing: 6) {
                Text(playlist.name)
                    .lineLimit(1)
                    .truncationMode(.tail)
                if Playback.shared.isCurrent(.playlist(playlist.id)) {
                    Spacer(minLength: 0)
                    Image(systemName: daemon.playing ? "waveform" : "pause.fill")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(accentStyle)
                        .accessibilityLabel(daemon.playing ? "Playing" : "Paused")
                }
            }
        } icon: {
            Group {
                if let ref {
                    Artwork(ref: ref, symbol: "music.note.list")
                        .cover(18, radius: 4)
                } else {
                    RoundedRectangle(cornerRadius: 4, style: .continuous)
                        .fill(prominence == .increased ? AnyShapeStyle(.primary.opacity(0.16)) : AnyShapeStyle(.quaternary))
                        .frame(width: 18, height: 18)
                        .overlay {
                            Image(systemName: "music.note.list")
                                .font(.system(size: 9, weight: .semibold))
                                .foregroundStyle(accentStyle)
                        }
                }
            }
            .frame(width: 20, height: 18)
        }
        .padding(.leading, indented ? 18 : 0)
        .tag(SidebarTarget.page(.playlist(playlist.id)))
        .contextMenu { PlaylistActions(playlist: playlist) }
        .dropDestination(for: String.self) { keys, _ in
            guard daemon.capabilities.playlists != .none else { return false }
            let clean = keys.filter { !$0.isEmpty && !$0.contains("\n") && !$0.contains("\r") }
            guard !clean.isEmpty else { return false }
            Task {
                guard let found = await daemon.perform({ try await $0.getTracksByKeys(.with { $0.keys = clean }) }) else { return }
                let tracks: [Track]
                if !found.items.isEmpty || daemon.capabilities.scanFolders {
                    tracks = found.items
                } else {
                    let remoteKeys = clean.filter { $0.contains(":") && !$0.contains(" ") }
                    tracks = remoteKeys.map { key in Track.with { $0.key = key } }
                }
                if !tracks.isEmpty { daemon.add(tracks, to: playlist) }
            }
            return true
        }
    }

    private var ref: Kopuz_V1_ArtworkRef? {
        if playlist.hasArtwork { return playlist.artwork }
        guard let first = playlist.trackKeys.first else { return nil }
        return .with { $0.target = .with { $0.track = first } }
    }
}

/// A running job, or the offline notice.
private struct SidebarStatus: View {
    private var daemon: Daemon { .shared }

    private var returnSource: Source? {
        guard !daemon.network.internetDown, daemon.network.hasLeftSource else { return nil }
        return daemon.sources.first { $0.id == daemon.network.leftSource && !$0.active }
    }

    private var hasNetworkStatus: Bool {
        returnSource != nil
            || (!daemon.network.internetDown && daemon.network.offlineMode == .automatic)
            || daemon.network.offlineMode != .off
            || daemon.network.internetDown
    }

    var body: some View {
        let job = daemon.runningJobs.first
        let extraJobs = max(0, daemon.runningJobs.count - 1)
        if job != nil || hasNetworkStatus {
            VStack(alignment: .leading, spacing: 0) {
                Divider()
                    .opacity(0.35)
                VStack(alignment: .leading, spacing: 8) {
                    if let job {
                        VStack(alignment: .leading, spacing: 2) {
                            JobProgressView(job: job)
                                .controlSize(.small)
                                .font(.caption)
                            if extraJobs > 0 {
                                Text("+\(extraJobs) more")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        .padding(.horizontal, 6)
                    }
                    if let source = returnSource {
                        Button {
                            daemon.selectSource(source.id)
                        } label: {
                            Label("Return to \(source.name)", systemImage: "wifi")
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(.rect)
                        }
                    } else if !daemon.network.internetDown, daemon.network.offlineMode == .automatic {
                        Button {
                            daemon.setOffline(false)
                        } label: {
                            Label("Go Back Online", systemImage: "wifi")
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(.rect)
                        }
                    } else if daemon.network.offlineMode == .requested {
                        Button {
                            daemon.setOffline(false)
                        } label: {
                            Label("Working Offline", systemImage: "wifi.slash")
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(.rect)
                        }
                        .help("Click to go back online")
                    } else if daemon.network.offlineMode != .off || daemon.network.internetDown {
                        Label("No Internet", systemImage: "wifi.slash")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .help("Kopuz plays what it has offline until the connection is back")
                    }
                }
                .buttonStyle(.accessoryBar)
                .lineLimit(1)
                .truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
            }
        }
    }
}

extension Kopuz_V1_Icon {
    /// The SF Symbol closest to a Font Awesome class a source names for one of its pages.
    var symbol: String {
        let name = value.split(separator: " ").last.map(String.init) ?? ""
        return switch name {
        case "fa-house": "house"
        case "fa-compass": "safari"
        case "fa-compact-disc": "opticaldisc"
        case "fa-record-vinyl": "rectangle.stack"
        case "fa-chart-simple", "fa-chart-line": "chart.line.uptrend.xyaxis"
        case "fa-masks-theater": "theatermasks"
        case "fa-podcast": "mic"
        case "fa-microphone": "music.microphone"
        case "fa-music": "music.note"
        case "fa-heart": "heart"
        case "fa-clock-rotate-left": "clock.arrow.circlepath"
        case "fa-user-check": "person.crop.rectangle.stack"
        case "fa-upload": "arrow.up.circle"
        case "fa-user": "person"
        case "fa-users": "person.2"
        case "fa-radio", "fa-tower-broadcast": "dot.radiowaves.left.and.right"
        case "fa-folder-tree": "folder"
        case "fa-cloud": "cloud"
        case "fa-list", "fa-list-ul": "list.bullet.rectangle"
        case "fa-star": "star"
        case "fa-fire": "flame"
        default: "square.grid.2x2"
        }
    }
}

/// The active source and a switch to any other, pinned at the top of the sidebar.
struct SourceMenu: View {
    private var daemon: Daemon { .shared }
    @Environment(\.openSettings) private var openSettings
    @Environment(\.colorScheme) private var scheme
    @State private var hovering = false

    var body: some View {
        Menu {
            Picker("Source", selection: Binding(
                get: { daemon.activeSource?.id ?? "" },
                set: { next in
                    if next != daemon.activeSource?.id {
                        daemon.selectSource(next)
                    }
                }
            )) {
                ForEach(daemon.sources, id: \.id) { source in
                    Text(source.name).tag(source.id)
                }
            }
            .pickerStyle(.inline)
            SourceAccounts()
            Divider()
            Button("Add or Manage Sources…") {
                UserDefaults.standard.set("sources", forKey: "settings.tab")
                openSettings()
            }
            Button("\(fluent("settings"))…") { openSettings() }
        } label: {
            HStack(spacing: 8) {
                Group {
                    if let source = daemon.activeSource {
                        ServiceIcon(icon: source.service.icon, id: source.service.id, size: 15)
                            .foregroundStyle(Color.legibleServiceAccent(source.service.accent, scheme: scheme))
                    } else {
                        Image(systemName: "music.note.house")
                            .font(.system(size: 13, weight: .medium))
                            .foregroundStyle(.secondary)
                    }
                }
                .frame(width: 20, height: 18)
                Text(daemon.activeSource?.name ?? String(localized: "No Source"))
                    .font(.headline)
                    .lineLimit(1)
                    .truncationMode(.tail)
                Spacer(minLength: 4)
                if let source = daemon.activeSource, source.hasState {
                    Circle()
                        .fill(stateColor)
                        .frame(width: 6, height: 6)
                        .accessibilityHidden(true)
                }
                Image(systemName: "chevron.up.chevron.down")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 5)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(Color.primary.opacity(hovering ? 0.07 : 0))
            )
            .contentShape(.rect(cornerRadius: 7, style: .continuous))
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .onHover { hovering = $0 }
        .help(stateText.map { "Music source: \($0)" } ?? "Music source")
        .accessibilityValue(stateText ?? "")
    }

    private var stateText: String? {
        guard let source = daemon.activeSource, source.hasState else { return nil }
        return switch source.state {
        case .online: fluent("source_state_online")
        case .checking: fluent("source_state_checking")
        case .authExpired: fluent("source_state_auth_expired")
        case .offline: fluent("source_state_offline")
        default: nil
        }
    }

    private var stateColor: Color {
        guard let source = daemon.activeSource, source.hasState else { return .secondary }
        return switch source.state {
        case .online: .green
        case .checking: .yellow
        case .authExpired: .orange
        case .offline: .red
        default: .secondary
        }
    }
}

private struct Connecting: View {
    private var daemon: Daemon { .shared }
    @Environment(\.themeColors) private var colors
    @State private var details = false

    private var isFatal: Bool {
        switch daemon.connectionPhase {
        case .protocolMismatch, .failed: true
        case .starting, .reconnecting: false
        }
    }

    private var showRetry: Bool {
        isFatal || daemon.connectionPhase == .reconnecting || details
    }

    private var isMismatch: Bool {
        if case .protocolMismatch = daemon.connectionPhase { return true }
        return false
    }

    var body: some View {
        ContentUnavailableView {
            Label(heading, systemImage: symbol)
        } description: {
            Text(summary)
                .frame(maxWidth: 440)
                .fixedSize(horizontal: false, vertical: true)
        } actions: {
            VStack(spacing: 12) {
                if !isFatal {
                    ProgressView()
                        .controlSize(.small)
                }
                if showRetry || isMismatch {
                    HStack(spacing: 10) {
                        if showRetry {
                            Button("Retry") { daemon.retryConnection() }
                                .chromeButton(prominent: isFatal)
                        }
                        if isMismatch {
                            Button("Quit Kopuz") { NSApp.terminate(nil) }
                                .chromeButton()
                        }
                    }
                }
                if !daemon.status.isEmpty {
                    if isFatal {
                        Text(daemon.status)
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                            .multilineTextAlignment(.center)
                            .frame(maxWidth: 440)
                    } else {
                        DisclosureGroup("Details", isExpanded: $details) {
                            Text(daemon.status)
                                .font(.caption.monospaced())
                                .foregroundStyle(.secondary)
                                .textSelection(.enabled)
                                .multilineTextAlignment(.leading)
                                .frame(maxWidth: 420, alignment: .leading)
                                .padding(.top, 4)
                        }
                        .frame(maxWidth: 420)
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(colors["bg"] ?? Color(nsColor: .windowBackgroundColor), ignoresSafeAreaEdges: .all)
        .task(id: daemon.connectionPhase) {
            guard !isFatal else {
                details = true
                return
            }
            details = false
            try? await Task.sleep(for: .seconds(5))
            if !Task.isCancelled { details = true }
        }
    }

    private var heading: LocalizedStringKey {
        switch daemon.connectionPhase {
        case .starting: "Connecting to Kopuz"
        case .reconnecting: "Reconnecting to Kopuz"
        case .protocolMismatch: "Kopuz Service Version Mismatch"
        case .failed: "Couldn't Start Music Service"
        }
    }

    private var symbol: String {
        switch daemon.connectionPhase {
        case .starting, .reconnecting: "music.note.house"
        case .protocolMismatch, .failed: "exclamationmark.triangle"
        }
    }

    private var summary: LocalizedStringKey {
        switch daemon.connectionPhase {
        case .starting:
            "Kopuz is starting its music service."
        case .reconnecting:
            "The connection to the music service was interrupted. Trying to reconnect…"
        case .protocolMismatch(let daemonRev, let appRev):
            "The running music service uses protocol \(daemonRev), but this app requires \(appRev). Quit other Kopuz apps and restart."
        case .failed:
            "Kopuz couldn't start or reach its background music service."
        }
    }
}

private struct SourcesLoadError: View {
    private var daemon: Daemon { .shared }
    @Environment(\.themeColors) private var colors
    let message: String

    var body: some View {
        ContentUnavailableView {
            Label("Couldn't Load Sources", systemImage: "exclamationmark.triangle")
        } description: {
            Text(message)
                .frame(maxWidth: 440)
                .fixedSize(horizontal: false, vertical: true)
        } actions: {
            Button("Retry") { daemon.retryLoadSources() }
                .chromeButton(prominent: true)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(colors["bg"] ?? Color(nsColor: .windowBackgroundColor), ignoresSafeAreaEdges: .all)
    }
}

/// First run: nothing to play from until a source is added.
private struct Welcome: View {
    @Environment(\.themeColors) private var colors

    var body: some View {
        ContentUnavailableView {
            Label("Welcome to Kopuz", systemImage: "music.note.house")
        } description: {
            Text("Add your music to get started: folders on this Mac, a server like Jellyfin or Navidrome, or a streaming service.")
                .frame(maxWidth: 440)
                .fixedSize(horizontal: false, vertical: true)
        } actions: {
            Button("Add Music…") { Shell.shared.addingSource = true }
                .chromeButton(prominent: true)
                .controlSize(.large)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(colors["bg"] ?? Color(nsColor: .windowBackgroundColor), ignoresSafeAreaEdges: .all)
    }
}

extension View {
    @ViewBuilder
    func clearToolbar() -> some View {
        if #available(macOS 26.0, *) {
            toolbarBackgroundVisibility(.automatic, for: .windowToolbar)
        } else {
            self
        }
    }
}

/// A click on the sidebar row already selected takes its destination back to its root. The list
/// reports only a selection that changed, and the row's table tracks the click itself, so a
/// SwiftUI gesture on the row is not told about it; the window's mouse-down is the one place that
/// sees it. Sits behind the sidebar to know its bounds and passes every event on.
private struct Reselection: NSViewRepresentable {
    func makeNSView(context: Context) -> Probe { Probe() }
    func updateNSView(_ probe: Probe, context: Context) {}

    final class Probe: NSView {
        private var monitor: Any?

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
            guard window != nil else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { [weak self] event in
                MainActor.assumeIsolated { self?.mouseDownSeen(event) }
                return event
            }
        }

        private func mouseDownSeen(_ event: NSEvent) {
            guard let window, event.window === window, !event.modifierFlags.contains(.control),
                  FolderDisclosure.hovered == nil,
                  bounds.contains(convert(event.locationInWindow, from: nil)),
                  let section = Shell.shared.section else { return }
            var hit = window.contentView?.superview?.hitTest(event.locationInWindow)
            while let view = hit, !(view is NSTableView) { hit = view.superview }
            guard let table = hit as? NSTableView else { return }
            let row = table.row(at: table.convert(event.locationInWindow, from: nil))
            guard row >= 0, table.isRowSelected(row) else { return }
            Shell.shared.select(section)
        }
    }
}

/// AppKit moves the toolbar to a child window in full screen. Each split column
/// gets an opaque backing there even with a clear toolbar style. Showing the
/// toolbar again after Now Playing resets their opacity.
private struct FullScreenToolbar: NSViewRepresentable {
    func makeNSView(context: Context) -> Probe { Probe() }
    func updateNSView(_ probe: Probe, context: Context) {}

    final class Probe: NSView {
        private var restorations: [() -> Void] = []

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            for restore in restorations { restore() }
            restorations.removeAll()
            guard let window, window.styleMask.contains(.fullScreen),
                  let toolbar = window.standardWindowButton(.closeButton)?.window,
                  toolbar.parent === window,
                  let content = toolbar.contentView,
                  let background = NSClassFromString("NSTitlebarBackgroundView") else { return }
            for container in content.subviews {
                for view in container.subviews where view.isKind(of: background) {
                    let opacity = view.alphaValue
                    view.alphaValue = 0
                    let observation = view.observe(\.alphaValue) { view, _ in
                        MainActor.assumeIsolated {
                            if view.alphaValue > 0 { view.alphaValue = 0 }
                        }
                    }
                    restorations.append { [weak view] in
                        observation.invalidate()
                        view?.alphaValue = opacity
                    }
                }
            }
        }
    }
}
