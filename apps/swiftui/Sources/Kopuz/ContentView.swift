import KopuzProto
import SwiftUI

struct ContentView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @FocusState private var searchFocused: Bool
    @State private var width: CGFloat = 1280
    @State private var columns = NavigationSplitViewVisibility.all
    @AppStorage("queue.left") private var queueLeft = false
    @AppStorage("tips.dismissed") private var tipsDismissed = false
    @Environment(\.windowIsFullScreen) private var fullScreen
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    var body: some View {
        @Bindable var shell = shell
        // The sidebar and inspector belong to separate split views. Reserve at
        // least 375 points between them for the header actions and transport.
        let extra = max(0, width - 900)
        let layout = SidebarLayout.shared
        let separate = layout.separate && (!shell.inspector || width >= 1260)
        NavigationSplitView(columnVisibility: Binding(
            get: { shell.fullPlayer ? .detailOnly : columns },
            set: { if !shell.fullPlayer { columns = $0 } }
        )) {
            Sidebar(separate: separate)
                .toolbar(removing: shell.fullPlayer ? .sidebarToggle : nil)
                .themedColumn()
                .navigationSplitViewColumnWidth(min: 190, ideal: layout.right ? 220 : CGFloat(layout.width), max: shell.inspector ? min(420, 225 + extra * 0.4) : 420)
        } detail: {
            HStack(spacing: 0) {
                if queueLeft && shell.inspector {
                    InspectorPane()
                        .themedColumn()
                        .frame(width: min(320, max(260, width * 0.26)))
                    Divider()
                }
                NavigationStack(path: $shell.path) {
                    page
                        .withPlayerBar()
                        .shellChrome()
                        .navigationDestination(for: Route.self) { route in
                            Group {
                                switch route {
                                case .album(let id, let title): AlbumPage(id: id, title: title)
                                case .artist(let key, let name): ArtistPage(key: key, name: name)
                                case .playlist(let id): PlaylistPage(id: id)
                                case .playlistFolder(let id): LibraryGridPage(.playlists, folderID: id)
                                case .genre(let name): GenrePage(genre: name)
                                case .catalog(let kind, let id, let title): CatalogDetailPage(kind: kind, id: id, title: title)
                                }
                            }
                            .withPlayerBar()
                            .shellChrome()
                            .navigationBarBackButtonHidden()
                        }
                }
                // Search swaps the whole stack, results for the pages that were open; sliding those
                // off as a pop would show the page under them for a moment.
                .transaction(value: shell.searching) { $0.disablesAnimations = true }
                if separate {
                    Divider()
                    List(selection: $shell.section) { PlaylistSections() }
                        .listStyle(.sidebar)
                        .frame(width: min(CGFloat(layout.width), width * 0.29))
                }
            }
        }
        .disabled(daemon.switching)
        .overlay {
            if daemon.switching {
                ZStack { Rectangle().fill(.regularMaterial); ProgressView("Switching Source…") }
            }
        }
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.18), value: daemon.switching)
        .toolbar(removing: .title)
        .windowToolbarFullScreenVisibility(.visible)
        .background {
            if !shell.fullPlayer {
                Color.clear
                    .searchable(text: $shell.query, placement: .toolbar, prompt: "Search")
                    .searchFocused($searchFocused)
                    .onChange(of: shell.focusSearch) { searchFocused = true }
                    .searchSuggestions { SearchSuggestionList() }
            }
        }
        .task(id: shell.query) { await shell.loadSuggestions() }
        .inspector(isPresented: Binding(get: { !shell.fullPlayer && !queueLeft && shell.inspector }, set: { shown in
            if !shell.fullPlayer && !queueLeft { shell.inspector = shown }
        })) {
            InspectorPane()
                .themedColumn()
                // Toolbar content of its own gives the inspector its section of the window
                // toolbar, and with it the full height of the window.
                .toolbar {
                    if !shell.fullPlayer {
                        if shell.inspector { InspectorSwitcher() }
                        InspectorToggle()
                    }
                }
                .inspectorColumnWidth(min: 260, ideal: 290, max: min(420, 300 + extra * 0.6))
        }
        .onKeyPress(.escape) {
            guard shell.inspector, !Palette.shared.isOpen, !shell.fullPlayer, !shell.searching else { return .ignored }
            shell.inspector = false
            return .handled
        }
        .accessibilityHidden(shell.fullPlayer || Palette.shared.isOpen || !daemon.connected || daemon.sources.isEmpty)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .clearToolbar()
        .background {
            if #available(macOS 26.0, *), fullScreen {
                FullScreenToolbar()
            }
        }
        .overlayScrollers()
        .allowsHitTesting(!shell.fullPlayer)
        .overlay {
            if shell.fullPlayer {
                NowPlayingView()
                    .accessibilityHidden(Palette.shared.isOpen)
                    .transition(reduceMotion ? .opacity : .move(edge: .bottom))
            }
        }
        .overlay {
            if Palette.shared.isOpen {
                PaletteView()
                    .transition(.opacity.combined(with: .scale(scale: 0.98, anchor: .top)))
            }
        }
        .animation(reduceMotion ? nil : .snappy(duration: 0.18), value: Palette.shared.isOpen)
        .overlay {
            if !daemon.connected {
                Connecting()
            } else if daemon.sources.isEmpty {
                Welcome()
            }
        }
        .overlay(alignment: .bottomTrailing) {
            if !tipsDismissed, daemon.connected, !daemon.sources.isEmpty, !shell.fullPlayer, !Palette.shared.isOpen {
                FirstUseTips { tipsDismissed = true }
                    .padding(.trailing)
                    .padding(.bottom, PlayerBar.clearance + 12)
            }
        }
        .overlay(alignment: .bottom) {
            if daemon.connected {
                VStack(spacing: 8) {
                    ForEach(daemon.notices.visible.suffix(3)) { notice in
                        NoticeToast(notice: notice)
                            .transition(.move(edge: .bottom).combined(with: .opacity))
                    }
                }
                .padding(.horizontal, 16)
                .padding(.bottom, shell.fullPlayer ? 16 : PlayerBar.clearance + 4)
            }
        }
        .animation(reduceMotion ? nil : .snappy, value: daemon.notice)
        .transaction { if reduceMotion { $0.disablesAnimations = true } }
        // Outside the reduce motion transaction, which would drop it: there Now Playing fades.
        .animation(NowPlayingView.motion(reduced: reduceMotion), value: shell.fullPlayer)
        .sheet(isPresented: Bindable(RipSession.shared).shown) { RipSheet() }
        .sheet(isPresented: $shell.showingShortcuts) { ShortcutsSheet() }
        .sheet(isPresented: $shell.quickControls) {
            VStack {
                GroupedSettingsForm { IntegrationControls(quick: true) }
                Button("Done") { shell.quickControls = false }.keyboardShortcut(.defaultAction)
            }
            .frame(width: 420, height: 340)
            .padding()
        }
        .sheet(isPresented: $shell.importingPlaylist) { PlaylistImportSheet() }
        .sheet(item: $shell.prompt) { prompt in
            PlaylistNamePrompt(prompt: prompt)
        }
        .sheet(item: $shell.editing) { track in
            MetadataEditor(track: track)
        }
        .sheet(item: Bindable(TagSheets.shared).sheet) { $0 }
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") {
            await Preferences.shared.load()
            await Plugins.shared.load()
            await daemon.checkQuickControls()
            await Hub.shared.load()
        }
    }

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    @ViewBuilder
    private var page: some View {
        if shell.searching {
            SearchPage(query: shell.query)
        } else {
            switch shell.section ?? .home {
            case .home: HomePage()
            case .artists: LibraryGridPage(.artists)
            case .albums: LibraryGridPage(.albums)
            case .library: SongsPage()
            case .favorites: FavoritesPage()
            case .playlists: LibraryGridPage(.playlists)
            case .discover: DiscoverPage()
            case .radio: RadioPage()
            case .genres: GenresPage()
            case .stats: StatsPage()
            case .downloads: DownloadsPage()
            case .folders: FoldersPage()
            case .playlist(let id): PlaylistPage(id: id)
            }
        }
    }
}

/// Home, Discover and Radio, then the library, activity, pinned and playlist sections, each
/// folding away. A source's own pages are not listed here: Discover leads with them.
struct Sidebar: View {
    var separate = false
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.themeColors) private var colors
    @AppStorage("sidebar.library") private var libraryExpanded = true
    @AppStorage("sidebar.activity") private var activityExpanded = true
    private var layout: SidebarLayout { .shared }
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        @Bindable var shell = shell
        List(selection: $shell.section) {
            Section {
                if Preferences.shared.view == nil || Preferences.shared.config.showSourceToggle { SourceMenu() }
                if layout.order.isEmpty {
                    rows(listen)
                } else {
                    rows(layout.destinations.filter { listen.contains($0) || library.contains($0) || $0 == .playlists })
                }
            }
            if layout.order.isEmpty {
                Section(fluent("library"), isExpanded: $libraryExpanded) {
                    rows(library.filter { !Self.activity.contains($0) } + [.playlists])
                }
                Section(fluent("activity"), isExpanded: $activityExpanded) {
                    rows(Self.activity)
                }
            }
            if layout.panel && !separate { PlaylistSections() }
        }
        .listStyle(.sidebar)
        .contextMenu {
            ForEach(layout.destinations, id: \.self) { page in
                Toggle(page.title, isOn: layout.visible(page))
            }
            Divider()
            PanelToggles()
            Button("Customize Sidebar…") {
                UserDefaults.standard.set("general", forKey: "settings.tab")
                openSettings()
            }
        }
        .background(Reselection(themed: colors["accent"] != nil))
        .scrollIndicators(.never, axes: .vertical)
        .bottomBar { SidebarStatus() }
    }

    private func rows(_ destinations: [Destination]) -> some View {
        ForEach(destinations.filter { !layout.hidden.contains($0.key) }, id: \.self) { destination in
            Label { Text(destination.title) } icon: { SidebarIcon(symbol: destination.symbol) }
                .lineLimit(1)
                .tag(destination)
                .themedSelection(destination)
        }
    }

    private var listen: [Destination] { Self.listen(daemon.capabilities) }

    private var library: [Destination] { Self.library(daemon.capabilities) }

    static func listen(_ capabilities: Kopuz_V1_SourceCapabilities) -> [Destination] {
        var destinations: [Destination] = [.home]
        if capabilities.discover || !capabilities.pages.isEmpty { destinations.append(.discover) }
        destinations.append(.radio)
        return destinations
    }

    /// Every library page, the Activity section's included, as the command palette lists them.
    static func library(_ capabilities: Kopuz_V1_SourceCapabilities) -> [Destination] {
        var destinations: [Destination] = [.artists, .albums, .library, .favorites, .genres]
        if capabilities.scanFolders { destinations.append(.folders) }
        destinations += activity
        return destinations
    }

    static let activity: [Destination] = [.downloads, .stats]
}

private struct PlaylistSections: View {
    private enum Item: Identifiable {
        case folder(Kopuz_V1_PlaylistFolderInfo)
        case playlist(Playlist)

        var id: String {
            switch self {
            case .folder(let folder): "folder:" + folder.id
            case .playlist(let playlist): "playlist:" + playlist.id
            }
        }
    }

    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private var layout: SidebarLayout { .shared }
    @AppStorage("sidebar.playlists") private var playlistsExpanded = true
    @State private var expandedFolders: Set<String> = []

    private var items: [Item] {
        let filed = Set(daemon.folders.flatMap(\.playlistIds))
        let all = daemon.folders.map(Item.folder) + daemon.playlists.filter { !filed.contains($0.id) }.map(Item.playlist)
        guard !layout.panelOrder.isEmpty else { return all }
        let rank = Dictionary(layout.panelOrder.enumerated().map { ($1, $0) }, uniquingKeysWith: min)
        return all.sorted { rank[$0.id, default: .max] < rank[$1.id, default: .max] }
    }

    var body: some View {
        PinnedSection()
        if layout.playlists {
            Section(isExpanded: $playlistsExpanded) {
                let rows = items
                if rows.isEmpty { Text("No playlists yet").foregroundStyle(.secondary) }
                ForEach(rows) { item in
                    switch item {
                    case .folder(let folder): folderRow(folder)
                    case .playlist(let playlist): PlaylistRow(playlist: playlist, covers: layout.covers)
                    }
                }
                .onMove { from, to in
                    var ids = rows.map(\.id)
                    ids.move(fromOffsets: from, toOffset: to)
                    layout.panelOrder = ids
                }
            } header: {
                HStack(spacing: 8) {
                    Text(fluent("playlists"))
                    Spacer()
                    if !layout.panelOrder.isEmpty {
                        Menu("Playlist Options", systemImage: "ellipsis.circle") {
                            Button("Reset Order") { layout.resetPanelOrder() }
                        }.menuIndicator(.hidden)
                    }
                    if daemon.capabilities.folders {
                        Button("New Folder", systemImage: "folder.badge.plus") { daemon.newFolder() }
                            .help("New Folder")
                    }
                    if daemon.capabilities.playlists != .none {
                        Button("New Playlist", systemImage: "plus") { shell.prompt = .newPlaylist([]) }
                            .help("New Playlist")
                    }
                }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
            }
        }
    }

    @ViewBuilder private func folderRow(_ folder: Kopuz_V1_PlaylistFolderInfo) -> some View {
        let expanded = expandedFolders.contains(folder.id)
        // A native DisclosureGroup reserves a leading arrow for every row in the list.
        HStack(spacing: 4) {
            Label { Text(folder.name + " (" + String(folder.playlistIds.count) + ")") } icon: { SidebarIcon(symbol: "folder") }
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
                .onTapGesture { shell.open(.playlistFolder(folder.id)) }
            if !folder.playlistIds.isEmpty {
                Button {
                    if expanded { expandedFolders.remove(folder.id) }
                    else { expandedFolders.insert(folder.id) }
                } label: {
                    Image(systemName: expanded ? "chevron.down" : "chevron.forward")
                        .font(.caption.weight(.semibold))
                        .frame(width: 22, height: 24)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(expanded ? "Collapse folder" : "Expand folder")
            }
        }
        .contextMenu { FolderMenu(folder: folder) }
        if expanded {
            let members = daemon.playlists.filter { folder.playlistIds.contains($0.id) }
            ForEach(members, id: \.id) { playlist in
                PlaylistRow(playlist: playlist, covers: layout.covers).padding(.leading, 18)
            }
        }
    }
}

private extension View {
    func shellChrome() -> some View { modifier(ShellChrome()) }
}

/// A pushed page replaces everything in the detail column, whatever is attached to the stack
/// included, so each page carries the toast and the toolbar itself.
private struct ShellChrome: ViewModifier {
    private func help(_ command: Command) -> String {
        [command == .back ? "Back" : "Forward", Shortcuts.shared.label(command)].compactMap { $0 }.joined(separator: "  ")
    }

    func body(content: Content) -> some View {
        let shell = Shell.shared
        let pageWidth = SidebarLayout.shared.pageWidth
        content
            .frame(maxWidth: pageWidth > 0 ? CGFloat(pageWidth) : .infinity)
            .frame(maxWidth: .infinity)
            .safeAreaInset(edge: .top, spacing: 0) { StatusBanners() }
            .toolbar {
                if !shell.fullPlayer {
                    ToolbarItemGroup(placement: .primaryAction) { ActivityButtons() }
                    ToolbarItemGroup(placement: .navigation) {
                        Button("Back", systemImage: "chevron.left") { Command.back.run() }
                            .disabled(!shell.canGoBack)
                            .help(help(.back))
                        Button("Forward", systemImage: "chevron.right") { Command.forward.run() }
                            .disabled(!shell.canGoForward)
                            .help(help(.forward))
                        Button("Refresh Everything", systemImage: "arrow.clockwise") { Daemon.shared.refresh() }
                            .disabled(Daemon.shared.refreshing)
                            .help("Refresh Everything")
                    }
                }
            }
    }
}

/// The inspector contributes its toolbar even when closed. The toggle then sits
/// beside the collapsed search field at the trailing edge of the page.
private struct InspectorToggle: View {
    var body: some View {
        let shell = Shell.shared
        Button(shell.inspector ? "Hide Inspector" : "Show Inspector", systemImage: "sidebar.trailing") {
            shell.inspector.toggle()
        }
        .help(shell.inspector ? "Hide Inspector" : "Show Inspector")
    }
}

/// A click on the sidebar row already selected takes its destination back to its root. The list
/// reports only a selection that changed, and the row's table tracks the click itself, so a
/// SwiftUI gesture on the row is not told about it; the window's mouse-down is the one place that
/// sees it. Sits behind the sidebar to know its bounds and passes every event on.
private struct Reselection: NSViewRepresentable {
    /// A theme draws the selected row itself, in its accent: the table's own highlight is the
    /// system accent color, which nothing in SwiftUI or AppKit lets one app change.
    let themed: Bool

    func makeNSView(context: Context) -> Probe { Probe() }
    func updateNSView(_ probe: Probe, context: Context) {
        probe.themed = themed
        DispatchQueue.main.async { probe.styleTable() }
    }

    final class Probe: NSView {
        private var monitor: Any?
        var themed = false
        private var native: NSTableView.SelectionHighlightStyle?

        func styleTable() {
            guard let window, let root = window.contentView?.superview else { return }
            let frame = convert(bounds, to: nil)
            var stack: [NSView] = [root]
            while let view = stack.popLast() {
                if let table = view as? NSTableView, table.convert(table.visibleRect, to: nil).intersects(frame) {
                    if native == nil { native = table.selectionHighlightStyle }
                    let style = themed ? .none : native ?? .sourceList
                    if table.selectionHighlightStyle != style { table.selectionHighlightStyle = style }
                    return
                }
                stack.append(contentsOf: view.subviews)
            }
        }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
            guard window != nil else { return }
            DispatchQueue.main.async { [weak self] in self?.styleTable() }
            monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .otherMouseDown]) { [weak self] event in
                let handled = MainActor.assumeIsolated {
                    guard let self, event.window === self.window else { return false }
                    if event.type == .leftMouseDown { self.mouseDownSeen(event); return false }
                    guard event.window?.attachedSheet == nil else { return false }
                    switch event.buttonNumber {
                    case 3: Shell.shared.goBack()
                    case 4: Shell.shared.goForward()
                    default: return false
                    }
                    return true
                }
                return handled ? nil : event
            }
        }

        private func mouseDownSeen(_ event: NSEvent) {
            guard let window, event.window === window, !event.modifierFlags.contains(.control),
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

/// A sidebar glyph fitted to one box, so wide symbols such as the theatre masks line up with
/// the rest instead of drawing at their natural, larger width.
extension EnvironmentValues {
    /// The label color of a sidebar row a theme draws as selected.
    @Entry var themedSelection: Color? = nil
}

private extension View {
    func themedSelection(_ destination: Destination) -> some View {
        modifier(ThemedSelection(destination: destination))
    }
}

/// The selected row in the theme's accent with a white label, as the system draws it in its own
/// accent, and in the system's quiet grey while the window is not the active one.
private struct ThemedSelection: ViewModifier {
    let destination: Destination
    @Environment(\.themeColors) private var colors
    @Environment(\.appearsActive) private var active

    func body(content: Content) -> some View {
        if let accent = colors["accent"], Shell.shared.section == destination {
            let pill = RoundedRectangle(cornerRadius: 8, style: .continuous)
            if active {
                let label: Color = ThemeColors.scheme(accent) == .light ? .black : .white
                content
                    .fontWeight(.semibold)
                    .foregroundStyle(label)
                    .environment(\.themedSelection, label)
                    .listRowBackground(pill.fill(accent).padding(.horizontal, 10))
            } else {
                content.listRowBackground(pill.fill(.primary.opacity(0.1)).padding(.horizontal, 10))
            }
        } else {
            content
        }
    }
}

private struct SidebarIcon: View {
    let symbol: String
    @Environment(\.themeColors) private var colors
    @Environment(\.backgroundProminence) private var prominence
    @Environment(\.themedSelection) private var selected

    var body: some View {
        let icon = Image(systemName: symbol)
            .resizable()
            .scaledToFit()
            .frame(maxWidth: 17, maxHeight: 15)
            .frame(width: 20, height: 18)
        // A sidebar icon takes the system accent whatever the window's tint is, so a theme
        // colors it here, except on the selected row, where the system's own color reads.
        if let selected {
            icon.foregroundStyle(selected)
        } else if let accent = colors["accent"], prominence == .standard {
            icon.foregroundStyle(accent)
        } else {
            icon
        }
    }
}

/// A playlist with its cover, or its first song's when it has none of its own, so streaming
/// playlists without artwork still read as playlists. Only an empty one shows a glyph.
private struct PlaylistRow: View {
    private var daemon: Daemon { .shared }
    let playlist: Playlist
    var covers = true
    @State private var targeted = false

    var body: some View {
        Label {
            HStack {
                VStack(alignment: .leading) {
                    Text(playlist.name).lineLimit(1).truncationMode(.tail)
                    Text(counted(playlist.trackKeys.count, "song")).font(.caption).foregroundStyle(.secondary)
                }
                if Playback.shared.isCurrent(.playlist(playlist.id)) {
                    Spacer(minLength: 0)
                    Image(systemName: daemon.playing ? "waveform" : "pause.fill")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.tint)
                        .accessibilityLabel(daemon.playing ? "Playing" : "Paused")
                }
            }
        } icon: {
            if covers, let ref {
                Artwork(ref: ref, symbol: "music.note.list")
                    .cover(18, radius: 4)
            } else {
                RoundedRectangle(cornerRadius: 4, style: .continuous)
                    .fill(.tint.opacity(0.16))
                    .frame(width: 18, height: 18)
                    .overlay {
                        Image(systemName: "music.note.list")
                            .font(.system(size: 9, weight: .semibold))
                            .foregroundStyle(.tint)
                    }
            }
        }
        .tag(Destination.playlist(playlist.id))
        .themedSelection(.playlist(playlist.id))
        .help(playlist.name)
        .contextMenu { PlaylistActions(playlist: playlist) }
        .background(targeted ? Color.accentColor.opacity(0.2) : .clear, in: .rect(cornerRadius: 5))
        .dropDestination(for: SongDragPayload.self) { songs, _ in
            guard daemon.capabilities.playlists != .none else { return false }
            daemon.add(keys: songs.flatMap(\.keys), to: playlist)
            return true
        } isTargeted: { targeted = $0 && daemon.capabilities.playlists != .none }
    }

    private var ref: Kopuz_V1_ArtworkRef? {
        if playlist.hasArtwork { return playlist.artwork }
        guard let first = playlist.trackKeys.first else { return nil }
        return .with { $0.target = .with { $0.track = first } }
    }
}

/// The foot of the sidebar: running jobs and the offline state when there are any, then
/// Settings, so it does not hide in the app menu.
private struct SidebarStatus: View {
    private var daemon: Daemon { .shared }
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if let job = daemon.runningJobs.first(where: { $0.kind != .scan }) {
                JobProgressView(job: job)
                    .controlSize(.small)
                    .font(.caption)
                    .padding(.horizontal, 8)
                    .padding(.bottom, 6)
            }
            if !daemon.network.internetDown, daemon.network.hasLeftSource,
               let source = daemon.sources.first(where: { $0.id == daemon.network.leftSource && !$0.active }) {
                Button("Return to \(source.name)", systemImage: "wifi") { daemon.selectSource(source.id) }
            } else if !daemon.network.internetDown, daemon.network.offlineMode == .automatic {
                Button("Go Back Online", systemImage: "wifi") { daemon.setOffline(false) }
            } else if daemon.network.offlineMode != .off || daemon.network.internetDown {
                Button {
                    daemon.setOffline(false)
                } label: {
                    Label(daemon.network.offlineMode == .requested ? "Working Offline" : "No Internet", systemImage: "wifi.slash")
                }
                .help(daemon.network.offlineMode == .requested ? "Click to go back online" : "Kopuz plays what it has offline until the connection is back")
                .disabled(daemon.network.offlineMode != .requested)
            }
            Button {
                openSettings()
            } label: {
                Label("Settings", systemImage: "gearshape")
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(.rect)
            }
            .help("Settings (\u{2318},)")
        }
        .buttonStyle(.accessoryBar)
        .lineLimit(1)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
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

/// The active source and a switch to any other, where the current app keeps its source switcher.
struct SourceMenu: View {
    private var daemon: Daemon { .shared }
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        Menu {
            Text("Sources (\(daemon.sources.count))")
            Picker("Source", selection: Binding(
                get: { daemon.activeSource?.id ?? "" },
                set: { daemon.selectSource($0) }
            )) {
                ForEach(daemon.sources, id: \.id) { source in
                    let unavailable = daemon.network.internetDown && !source.worksOffline && !source.active
                    Label("\(source.name) · \(source.service.name.string)", systemImage: unavailable ? "wifi.slash" : source.service.icon.symbol)
                        .foregroundStyle(unavailable ? .secondary : .primary)
                        .help(unavailable ? "No Internet Connection" : source.name)
                        .tag(source.id)
                }
            }
            .pickerStyle(.inline)
            SourceAccounts()
            Divider()
            Toggle("Offline Mode", isOn: Binding(get: { daemon.network.offlineMode != .off }, set: { daemon.setOffline($0) }))
            Button("Add or Manage Sources…") {
                UserDefaults.standard.set("sources", forKey: "settings.tab")
                openSettings()
            }
            Button("Settings…") { openSettings() }
        } label: {
            Label {
                HStack(spacing: 6) {
                    Text(daemon.activeSource?.name ?? String(localized: "No Source"))
                        .font(.headline)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.up.chevron.down")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                }
            } icon: {
                Image(systemName: daemon.activeSource?.service.icon.symbol ?? "music.note.house")
                    .frame(width: 20)
                    .overlay(alignment: .bottomTrailing) {
                        Image(systemName: "circle.fill")
                            .font(.system(size: 7))
                            .foregroundStyle(stateColor)
                            .symbolEffect(.pulse, isActive: daemon.activeSource?.state == .checking && !reduceMotion)
                    }
            }
            .contentShape(.rect)
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .help("Music source")
    }

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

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

private struct FirstUseTips: View {
    let dismiss: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Getting Started").font(.headline)
                Spacer()
                Button("Dismiss Tips", systemImage: "xmark.circle.fill", action: dismiss)
                    .buttonStyle(.plain).labelStyle(.iconOnly).foregroundStyle(.secondary)
            }
            Label {
                Text("Search or run a command")
                if let key = Shortcuts.shared.combo(.palette) { Text(key.label).foregroundStyle(.secondary) }
            } icon: { Image(systemName: "magnifyingglass") }
            Label("Click the cover to open Now Playing.", systemImage: "music.note")
            Label("Switch sources at the top of the sidebar.", systemImage: "sidebar.left")
        }
        .font(.callout)
        .padding()
        .frame(width: 304, alignment: .leading)
        .background(.regularMaterial, in: .rect(cornerRadius: 16))
        .shadow(color: .black.opacity(0.12), radius: 8, y: 3)
    }
}

private struct StatusBanners: View {
    private var daemon: Daemon { .shared }
    @AppStorage("updates.dismissed") private var dismissed = ""

    var body: some View {
        VStack(spacing: 0) {
            switch daemon.update?.state {
            case .available(let update): offer(update, failed: false)
            case .failed(let update): offer(update, failed: true)
            case .downloading(let download):
                HStack {
                    Text("Downloading Kopuz \(download.version)…")
                    ProgressView(value: download.hasTotal ? Double(download.done) : nil, total: max(1, Double(download.total)))
                        .frame(maxWidth: 140)
                }.padding(8)
            case .ready:
                HStack {
                    Text("Kopuz is ready to restart.")
                    Button("Quit to Update") { NSApp.terminate(nil) }
                }.padding(8)
            default: EmptyView()
            }
            if daemon.network.internetDown {
                Label("No Internet Connection", systemImage: "wifi.slash").padding(8)
            }
            if let job = daemon.runningJobs.first(where: { $0.kind == .scan }) {
                JobProgressView(job: job).padding(8)
            }
            if let error = daemon.playbackError {
                HStack {
                    Label(error, systemImage: "exclamationmark.triangle").textSelection(.enabled)
                    Spacer()
                    Button("Dismiss", systemImage: "xmark") { daemon.playbackError = nil }.labelStyle(.iconOnly)
                }.padding(8)
            }
        }
        .font(.callout)
        .controlSize(.small)
        .frame(maxWidth: .infinity)
        .background(.bar)
    }

    @ViewBuilder private func offer(_ update: Kopuz_V1_AvailableUpdate, failed: Bool) -> some View {
        if Preferences.shared.config.autoCheckUpdates && dismissed != update.version {
            HStack {
                Text(failed ? "Couldn’t update to \(update.version)" : "Kopuz \(update.version) is available")
                Spacer()
                if update.installable {
                    Button(failed ? "Retry" : "Install") { daemon.installUpdate() }
                }
                if let url = URL(string: update.releaseURL), url.scheme == "https" {
                    Link("View Release", destination: url)
                }
                Button("Dismiss", systemImage: "xmark") { dismissed = update.version }.labelStyle(.iconOnly)
            }.padding(8)
        }
    }
}

private struct Connecting: View {
    private var daemon: Daemon { .shared }
    @State private var delayed = false

    private var title: LocalizedStringKey {
        if daemon.setupFailed { return "Couldn’t Connect to Kopuz" }
        if daemon.starting { return "Starting Kopuz" }
        return daemon.attempts == 0 ? "Connecting to Kopuz" : "Reconnecting to Kopuz (Attempt \(daemon.attempts))"
    }

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: "music.note.house")
        } description: {
            if (delayed || daemon.setupFailed) && !daemon.status.isEmpty {
                Text(daemon.status).textSelection(.enabled).frame(maxWidth: 420)
            }
        } actions: {
            if daemon.setupFailed {
                Button("Quit Kopuz") { NSApp.terminate(nil) }
            } else {
                ProgressView().controlSize(.small)
                if delayed && !daemon.starting {
                    Button("Retry Now") { daemon.retryNow() }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.regularMaterial)
        .task {
            try? await Task.sleep(for: .seconds(3))
            if !Task.isCancelled { delayed = true }
        }
    }
}

/// First run: nothing to play from until a source is added.
private struct Welcome: View {
    @State private var adding = false

    var body: some View {
        ContentUnavailableView {
            Label("Welcome to Kopuz", systemImage: "music.note.house")
        } description: {
            Text("Add your music to get started: folders on this Mac, a server like Jellyfin or Navidrome, or a streaming service.")
        } actions: {
            Button("Add Music…") { adding = true }
                .glassButton(prominent: true)
                .controlSize(.large)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.windowBackground)
        .sheet(isPresented: $adding) {
            AddSourceSheet { _ in }
        }
    }
}

extension View {
    /// Keep the same soft scroll edge under both the native and full-screen toolbar surfaces.
    @ViewBuilder
    func clearToolbar() -> some View {
        if #available(macOS 26.0, *) {
            scrollEdgeEffectStyle(.soft, for: .top)
        } else {
            self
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

extension View {
    /// Keeps the window's scroll views, other than lists and tables, on overlay scrollers, also
    /// when the system setting shows scroll bars always: a legacy scroller sits in an opaque
    /// track that cuts the page's wash and the toolbar glass off at the window's trailing edge.
    /// SwiftUI offers no scroller style, so a probe sets the AppKit one on each scroll view in its
    /// window when it lands in one, when SwiftUI updates it, and when the system preference
    /// changes. Attach it where new scroll views appear: the window's root and each page.
    func overlayScrollers() -> some View {
        background(OverlayScrollers())
    }
}

private struct OverlayScrollers: NSViewRepresentable {
    func makeNSView(context: Context) -> Probe { Probe() }
    func updateNSView(_ probe: Probe, context: Context) { probe.schedule() }

    final class Probe: NSView {
        private var observer: NSObjectProtocol?
        private var pending = false
        private static var lastPass: TimeInterval = 0

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let observer { NotificationCenter.default.removeObserver(observer) }
            observer = nil
            guard window != nil else { return }
            // AppKit resets each scroll view's style to the preferred one when the setting changes.
            observer = NotificationCenter.default.addObserver(
                forName: NSScroller.preferredScrollerStyleDidChangeNotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.schedule() }
            }
            schedule()
        }

        /// Runs after the current update, once the views SwiftUI is adding are in the window.
        /// Each pass walks every view in the window, and SwiftUI updates the probe on every frame
        /// of a scroll through a long list, so passes come at most a few times a second.
        func schedule() {
            guard !pending else { return }
            pending = true
            let wait = max(0, Self.lastPass + 0.25 - ProcessInfo.processInfo.systemUptime)
            DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
                guard let self else { return }
                pending = false
                Self.lastPass = ProcessInfo.processInfo.systemUptime
                guard let root = window?.contentView?.superview ?? window?.contentView else { return }
                Self.apply(in: root)
            }
        }

        private static func apply(in view: NSView) {
            // A List or Table puts the system style back on its next update, inside SwiftUI's
            // graph update; with a legacy scroller showing, that resizes the table mid-update and
            // lays out its row hosting views re-entrantly, which aborts on macOS 27.
            if let scroll = view as? NSScrollView, scroll.scrollerStyle != .overlay {
                if scroll.documentView is NSTableView {
                    if let scroller = scroll.verticalScroller, scroller.controlSize != .small {
                        scroller.controlSize = .small
                    }
                } else {
                    scroll.scrollerStyle = .overlay
                }
            }
            for subview in view.subviews { apply(in: subview) }
        }
    }
}
