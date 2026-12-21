import KopuzProto
import SwiftUI

struct ContentView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var room = ColumnRoom()
    @Environment(\.windowIsFullScreen) private var fullScreen
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    // Pane state is read only inside PaneSplit, DetailColumn and PaneInspector. A toggle that
    // re-ran this body would rebuild every modifier closure below and make SwiftUI re-check the
    // environment of all three columns before the first frame of the animation.
    var body: some View {
        @Bindable var shell = shell
        PaneSplit(room: room)
        .disabled(daemon.handingOver)
        .overlay {
            if daemon.handingOver {
                ZStack { Rectangle().fill(.regularMaterial); ProgressView(fluent("mac_switching_source") + "…") }
            }
        }
        .appAnimation(reduceMotion ? nil : .easeInOut(duration: 0.18), value: daemon.handingOver)
        .toolbar(removing: .title)
        .windowToolbarFullScreenVisibility(.visible)
        .modifier(PaneInspector(room: room))
        .onKeyPress(.escape) {
            guard !Palette.shared.isOpen, !shell.fullPlayer else { return .ignored }
            if shell.searching { shell.query = "" }
            else if shell.inspector { shell.inspector = false }
            else { return .ignored }
            return .handled
        }
        .accessibilityHidden(shell.fullPlayer || Palette.shared.isOpen || !daemon.connected || daemon.sources.isEmpty)
        .onGeometryChange(for: CGFloat.self) { min(1450, $0.size.width) } action: { room.width = $0 }
        .onGeometryChange(for: Bool.self) {
            $0.size.height + $0.safeAreaInsets.top + $0.safeAreaInsets.bottom >= 820
        } action: { shell.roomForStatistics = $0 }
        .clearToolbar()
        .background {
            if #available(macOS 26.0, *), fullScreen {
                FullScreenToolbar()
            }
        }
        .allowsHitTesting(!shell.fullPlayer)
        .overlay {
            if shell.fullPlayer {
                NowPlayingView()
                    .accessibilityHidden(Palette.shared.isOpen)
                    .transition(reduceMotion ? .opacity : .move(edge: .bottom))
            }
        }
        .overlay {
            // A result can push a route in the same transaction that closes the palette.
            // Keep the panel's transition out of NavigationStack and the split view.
            ZStack {
                if Palette.shared.isOpen {
                    PaletteView()
                        .transition(.opacity.combined(with: .scale(scale: 0.98, anchor: .top)))
                }
            }
            .appAnimation(reduceMotion ? nil : .snappy(duration: 0.18), value: Palette.shared.isOpen)
        }
        .overlay {
            if !daemon.connected {
                Connecting()
            } else if daemon.sources.isEmpty {
                Welcome()
            }
        }
        .overlay(alignment: .bottom) { NoticeStack() }
        .transaction { if reduceMotion { $0.disablesAnimations = true } }
        .onChange(of: reduceMotion, initial: true) { room.motion.reduceMotion = reduceMotion }
        // Outside the reduce motion transaction, which would drop it: there Now Playing fades.
        .appAnimation(NowPlayingView.motion(reduced: reduceMotion), value: shell.fullPlayer)
        .sheet(isPresented: Bindable(RipSession.shared).shown) { RipSheet() }
        .sheet(isPresented: $shell.showingShortcuts) { ShortcutsSheet() }
        .sheet(isPresented: $shell.quickControls) {
            VStack {
                GroupedSettingsForm { IntegrationControls(quick: true) }
                Button(fluent("done_editing")) { shell.quickControls = false }.keyboardShortcut(.defaultAction)
            }
            .frame(width: 420, height: 340)
            .padding()
        }
        .sheet(isPresented: $shell.importingPlaylist) { PlaylistImportSheet() }
        .sheet(item: $shell.prompt) { prompt in
            PlaylistNamePrompt(prompt: prompt)
        }
        .sheet(item: Bindable(TagSheets.shared).sheet) { $0 }
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") {
            await Preferences.shared.load()
            await Plugins.shared.load()
            await Hub.shared.load()
        }
        .modifier(QuickControlsWatch())
        .environment(\.paneMotion, room.motion)
        .focusedSceneValue(\.columnRoom, room)
    }

    private var reduceMotion: Bool {
        Preferences.shared.window.reduceAnimations || accessibilityReduceMotion
    }
}

/// The daemon sends no event when its integration panels change, so they are read on a timer,
/// and only while the window is in front. Its own view keeps a key window change from
/// evaluating ContentView again.
private struct QuickControlsWatch: ViewModifier {
    @Environment(\.appearsActive) private var appearsActive
    private var daemon: Daemon { .shared }

    func body(content: Content) -> some View {
        content.task(id: daemon.connected && appearsActive) {
            if appearsActive { await daemon.watchQuickControls() }
        }
    }
}

private struct PaneSplit: View {
    let room: ColumnRoom

    var body: some View {
        NavigationSplitView(columnVisibility: Binding(
            get: { room.sidebarShown ? .all : .detailOnly },
            set: { room.requestSidebar(shown: $0 != .detailOnly) }
        )) {
            SidebarColumn(room: room)
        } detail: {
            DetailColumn(room: room)
                .background(PaneAttachment(motion: room.motion))
        }
    }
}

/// Hands the split view controllers SwiftUI made for the window to the pane motion.
private struct PaneAttachment: NSViewRepresentable {
    let motion: PaneMotion

    func makeNSView(context: Context) -> Marker { Marker(motion: motion) }
    func updateNSView(_ marker: Marker, context: Context) { marker.attach() }

    final class Marker: NSView {
        let motion: PaneMotion

        init(motion: PaneMotion) {
            self.motion = motion
            super.init(frame: .zero)
        }

        required init?(coder: NSCoder) { nil }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            attach()
        }

        func attach() {
            if window != nil { motion.attach(from: self) }
        }
    }
}

private struct PaneInspector: ViewModifier {
    let room: ColumnRoom
    @WindowSetting("queue.left") private var queueLeft = false

    func body(content: Content) -> some View {
        let shell = Shell.shared
        let motion = room.motion
        content.inspector(isPresented: Binding(get: { room.inspectorShown }, set: { shown in
            // The menu command reads the laid out state, which lags a slide: a press during one turns it back.
            guard !shell.fullPlayer, !room.queueLeft, shown != motion.inspector else { return }
            shell.inspector = motion.moving(.inspector) ? !shell.inspector : shown
        })) {
            InspectorColumn(room: room)
        }
        // In the left slot the queue is a column of the detail's own split, which needs no motion.
        .onChange(of: shell.inspector) { motion.inspectorRequested(shown: shell.inspector, animated: !queueLeft) }
        .onChange(of: queueLeft, initial: true) { room.queueLeft = queueLeft }
    }
}

private struct DetailColumn: View {
    let room: ColumnRoom
    private var shell: Shell { .shared }

    @WindowSetting("queue.left") private var queueLeft = false
    @WindowSetting("queue.leftWidth") private var leftWidth = 290.0

    // One structure whatever sits beside the page: a branch that dropped the split would give
    // the navigation stack a new identity and rebuild every page on it.
    var body: some View {
        let left = queueLeft && shell.inspector
        GeometryReader { proxy in
            // On macOS 26 the split spans the glass under the sidebar and inspector.
            // Keep those safe areas out of the stored widths.
            let leading = proxy.safeAreaInsets.leading
            HSplitView {
                if left {
                    let widest = max(260, min(420, room.width * 0.4))
                    InspectorPane()
                        .themedColumn()
                        .frame(minWidth: 260, idealWidth: min(leftWidth, widest), maxWidth: widest)
                        .background(PanelWidth(width: leading + min(leftWidth, widest)) { proposed in
                            leftWidth = min(max(proposed - leading, 260), widest)
                            return leading + leftWidth
                        })
                }
                navigation
                    .frame(minWidth: 320, maxWidth: .infinity)
                    .layoutPriority(1)
                if room.separate { PlaylistColumn(room: room, trailing: proxy.safeAreaInsets.trailing) }
            }
        }
    }

    private var navigation: some View {
        @Bindable var shell = shell
        return NavigationStack(path: $shell.path) {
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

/// Only column sizing reads the changing width. Above 1450 all columns have hit their caps.
/// Sizing follows the panes as laid out, which change between slides, not when one is asked for.
@MainActor @Observable
final class ColumnRoom {
    var width: CGFloat = 1280
    /// The queue sits in the detail's own split instead of the inspector.
    var queueLeft = false
    let motion = PaneMotion()

    init() {
        motion.overridden = { [weak self] side in self?.overrides(side) ?? false }
    }

    var extra: CGFloat { max(0, width - 900) }
    var compact: Bool { width < 900 }
    var separate: Bool { SidebarLayout.shared.separate && !compact && (!motion.inspector || width >= 1260) }
    /// A narrow window gives the inspector the sidebar's room.
    var sidebarShown: Bool { !overrides(.sidebar) && motion.sidebar }
    var inspectorShown: Bool { !overrides(.inspector) && motion.inspector }

    /// Whether the window's state hides a pane whatever its own visibility is.
    private func overrides(_ side: PaneMotion.Side) -> Bool {
        switch side {
        case .sidebar: Shell.shared.fullPlayer || (compact && motion.inspector)
        case .inspector: Shell.shared.fullPlayer || queueLeft
        }
    }

    /// From the toolbar button and the View menu alike. Showing the sidebar in a narrow window
    /// closes the inspector.
    func requestSidebar(shown: Bool) {
        let shell = Shell.shared
        guard !shell.fullPlayer else { return }
        if compact, shell.inspector {
            guard shown else { return }
            motion.sidebarOnceInspectorCloses()
            shell.inspector = false
            return
        }
        motion.sidebarRequested(shown: shown)
    }
}

private struct SidebarColumn: View {
    let room: ColumnRoom

    var body: some View {
        let shell = Shell.shared
        let layout = SidebarLayout.shared
        Sidebar(separate: room.separate)
            // AppKit can exclude the list from window dragging without visiting every row.
            .contentShape(.interaction, Rectangle())
            .toolbar(removing: shell.fullPlayer ? .sidebarToggle : nil)
            .themedColumn()
            .navigationSplitViewColumnWidth(min: 190, ideal: layout.right ? 220 : CGFloat(layout.panelWidth),
                                            max: room.compact ? 280 : room.motion.inspector ? min(420, 225 + room.extra * 0.4) : 420)
    }
}

private struct PlaylistColumn: View {
    let room: ColumnRoom
    let trailing: CGFloat

    var body: some View {
        @Bindable var shell = Shell.shared
        let layout = SidebarLayout.shared
        let widest = min(420, room.width * 0.29)
        let width = min(CGFloat(layout.width), widest)
        let rail = layout.width == SidebarLayout.rail
        List(selection: $shell.sidebarSelection) {
            if rail {
                PlaylistSections(rail: true).labelStyle(.iconOnly)
            } else {
                PlaylistSections()
            }
        }
        .listStyle(.sidebar)
        .sidebarFocus()
        .revealsSelection()
        .frame(minWidth: CGFloat(SidebarLayout.rail), idealWidth: width, maxWidth: widest)
        .background(PanelWidth(width: width + trailing) { proposed in
            layout.resizePanel(to: Int(min(proposed - trailing, widest)))
            return CGFloat(layout.width) + trailing
        })
    }
}

/// HSplitView uses the available space for its initial division, even with an ideal width.
/// Apply the saved width to the system divider and observe subsequent user adjustments.
private struct PanelWidth: NSViewRepresentable {
    let width: CGFloat
    let resize: (CGFloat) -> CGFloat

    func makeNSView(context: Context) -> Marker { Marker() }

    func updateNSView(_ marker: Marker, context: Context) {
        marker.resize = resize
        if marker.width != width {
            marker.width = width
            marker.schedule()
        }
    }

    final class Marker: NSView {
        var resize: ((CGFloat) -> CGFloat)?
        var width: CGFloat = 0
        private weak var split: NSSplitView?
        private weak var panel: NSView?
        private var pending = false
        private var columnCount = 0
        private var splitWidth: CGFloat = 0

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            NotificationCenter.default.removeObserver(self)
            split = nil
            panel = nil
            if window != nil { schedule() }
        }

        func schedule() {
            guard !pending else { return }
            pending = true
            Task { @MainActor [weak self] in self?.apply() }
        }

        private func apply() {
            defer { pending = false }
            guard window != nil else { return }
            var ancestor = superview
            while let view = ancestor {
                if let split = view as? NSSplitView,
                   let panel = split.arrangedSubviews.first(where: { isDescendant(of: $0) }) {
                    if self.split !== split {
                        NotificationCenter.default.removeObserver(self)
                        self.split = split
                        self.panel = panel
                        NotificationCenter.default.addObserver(self, selector: #selector(changed),
                            name: NSSplitView.didResizeSubviewsNotification, object: split)
                    }
                    columnCount = split.arrangedSubviews.count
                    splitWidth = split.bounds.width
                    guard abs(panel.frame.width - width) > 0.5 else { return }
                    if panel === split.arrangedSubviews.first {
                        split.setPosition(width, ofDividerAt: 0)
                    } else if panel === split.arrangedSubviews.last, split.arrangedSubviews.count > 1 {
                        split.setPosition(split.bounds.width - width - split.dividerThickness,
                                          ofDividerAt: split.arrangedSubviews.count - 2)
                    }
                    return
                }
                ancestor = view.superview
            }
        }

        @objc private func changed() {
            guard !pending, let panel, let split else { return }
            if split.arrangedSubviews.count != columnCount || split.bounds.width != splitWidth {
                schedule()
                return
            }
            guard abs(panel.frame.width - width) > 0.5 else { return }
            Task { @MainActor [weak self] in
                guard let self, !pending, let panel = self.panel, let resize, window != nil else { return }
                let proposed = panel.frame.width.rounded()
                guard proposed > 0, proposed != width else { return }
                width = resize(proposed)
                if width != proposed { schedule() }
            }
        }
    }
}


struct InspectorColumn: View {
    let room: ColumnRoom

    var body: some View {
        let shell = Shell.shared
        InspectorPane()
            .themedColumn()
            // Toolbar content of its own gives the inspector its section of the window
            // toolbar, and with it the full height of the window.
            .toolbar {
                if !shell.fullPlayer {
                    ToolbarItemGroup(placement: .primaryAction) {
                        InspectorMode()
                        InspectorToggle()
                    }
                    if #available(macOS 26, *) {
                        ToolbarSpacer(.fixed, placement: .primaryAction)
                    }
                    ToolbarItem(placement: .primaryAction) { SearchButton() }
                }
            }
            .inspectorColumnWidth(min: 260, ideal: 290, max: min(420, 300 + room.extra * 0.6))
    }
}

/// Home, Discover and Radio, then the library, activity, pinned and playlist sections, each
/// folding away. A source's own pages are not listed here: Discover leads with them.
struct Sidebar: View {
    var separate = false
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private var layout: SidebarLayout { .shared }
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        @Bindable var shell = shell
        List(selection: $shell.sidebarSelection) {
            Section {
                if Preferences.shared.window.showSourceToggle { SourceMenu() }
                if layout.order.isEmpty {
                    rows(listen)
                } else {
                    rows(layout.destinations.filter { listen.contains($0) || library.contains($0) || $0 == .playlists })
                }
            }
            if layout.order.isEmpty {
                Section(fluent("library"), isExpanded: $shell.libraryExpanded) {
                    rows(library.filter { !Self.activity.contains($0) } + [.playlists])
                }
                Section(fluent("activity"), isExpanded: $shell.activityExpanded) {
                    rows(Self.activity)
                }
            }
            if layout.panel && !separate { PlaylistSections() }
        }
        .listStyle(.sidebar)
        .sidebarFocus()
        .revealsSelection()
        .contextMenu {
            ForEach(layout.destinations, id: \.self) { page in
                Toggle(page.title, isOn: layout.visible(page))
            }
            Divider()
            PanelToggles()
            Button(fluent("mac_customize_sidebar") + "…") {
                UserDefaults.standard.set("general", forKey: "settings.tab")
                openSettings()
            }
        }
        .background(Reselection())
        .contentMargins(.trailing, 5, for: .scrollIndicators)
        .bottomBar { SidebarStatus() }
        .footEdge()
    }

    private func rows(_ destinations: [Destination]) -> some View {
        ForEach(destinations.filter { !layout.hidden.contains($0.key) }, id: \.self) { destination in
            Label { Text(destination.title) } icon: { SidebarIcon(symbol: destination.symbol) }
                .lineLimit(1)
                .sidebarRow(.page(destination))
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

/// Tells the shell while a sidebar list has keyboard focus, for the keys that move its rows.
private struct SidebarFocus: ViewModifier {
    @FocusState private var focused: Bool
    @State private var id = UUID()

    func body(content: Content) -> some View {
        content
            .focused($focused)
            .onChange(of: focused) { _, focused in
                if focused { Shell.shared.focusedSidebars.insert(id) } else { Shell.shared.focusedSidebars.remove(id) }
            }
            .onDisappear { Shell.shared.focusedSidebars.remove(id) }
    }
}

private extension View {
    func sidebarFocus() -> some View { modifier(SidebarFocus()) }
}

private struct PlaylistSections: View {
    var rail = false
    private enum Item: Identifiable {
        case folder(Kopuz_V1_PlaylistFolderInfo)
        case playlist(Playlist)

        var id: String {
            switch self {
            case .folder(let folder): SidebarLayout.row(folder: folder.id)
            case .playlist(let playlist): SidebarLayout.row(playlist: playlist.id)
            }
        }
    }

    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private var layout: SidebarLayout { .shared }
    @State private var expandedFolders: Set<String> = []

    private var items: [Item] {
        let all = daemon.folders.map(Item.folder) + daemon.playlists.map(Item.playlist)
        let byID = Dictionary(all.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        return layout.panelIDs(playlists: daemon.playlists, folders: daemon.folders).compactMap { byID[$0] }
    }

    private func move(_ id: String, in rows: [String], by delta: Int) {
        if let order = Pins.reordered(rows, moving: id, by: delta) { layout.panelOrder = order }
    }

    var body: some View {
        @Bindable var shell = shell
        PinnedSection(rail: rail)
        if layout.playlists {
            if rail {
                playlistRows
            } else {
                Section(isExpanded: $shell.playlistsExpanded) {
                    playlistRows
                } header: {
                    playlistHeader
                }
            }
        }
    }

    @ViewBuilder private var playlistRows: some View {
        let rows = items
        if !rail, rows.isEmpty { Text(fluent("mac_no_playlists_yet")).foregroundStyle(.secondary) }
        ForEach(rows) { item in
            Group {
                switch item {
                case .folder(let folder): folderRow(folder)
                case .playlist(let playlist): PlaylistRow(playlist: playlist, covers: layout.covers)
                }
            }
            .accessibilityAction(named: Strings.label("move_up", "Move Up")) { move(item.id, in: rows.map(\.id), by: -1) }
            .accessibilityAction(named: Strings.label("move_down", "Move Down")) { move(item.id, in: rows.map(\.id), by: 1) }
        }
        .onMove { from, to in
            var ids = rows.map(\.id)
            ids.move(fromOffsets: from, toOffset: to)
            layout.panelOrder = ids
        }
    }

    private var playlistHeader: some View {
        HStack(spacing: 2) {
            Text(fluent("playlists")).lineLimit(1)
            Spacer(minLength: 4)
            if !layout.panelOrder.isEmpty {
                Menu(fluent("mac_playlist_options"), systemImage: "ellipsis.circle") {
                    Button(Strings.label("panel_reset_order", "Reset Sidebar Order"), systemImage: "clock.arrow.circlepath") {
                        layout.resetPanelOrder()
                    }
                }.menuIndicator(.hidden)
            }
            if daemon.capabilities.folders {
                Button { daemon.newFolder() } label: {
                    Label(fluent("new_folder"), systemImage: "folder.badge.plus")
                        .frame(minWidth: 24, minHeight: 24).contentShape(.rect)
                }
                .help(fluent("new_folder"))
            }
            if daemon.capabilities.playlists != .none {
                Button { shell.prompt = .newPlaylist([]) } label: {
                    Label(fluent("mac_new_playlist"), systemImage: "plus")
                        .frame(minWidth: 24, minHeight: 24).contentShape(.rect)
                }
                .help(fluent("mac_new_playlist"))
            }
            let hide = fluent("mac_hide_arg1", ["v1": fluent("interface_panel")])
            Button { layout.panel = false } label: {
                Label(hide, systemImage: "xmark")
                    .frame(minWidth: 24, minHeight: 24).contentShape(.rect)
            }
            .help(hide)
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .controlSize(.regular)
        .tint(.secondary)
        .padding(.trailing, 12)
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
                .help(folder.name)
            if !rail, !folder.playlistIds.isEmpty {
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
                .accessibilityLabel(expanded ? fluent("mac_collapse_folder") : fluent("mac_expand_folder"))
            }
        }
        .contextMenu { FolderMenu(folder: folder) }
        if !rail, expanded {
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
        [command == .back ? fluent("go_back") : fluent("go_forward"), Shortcuts.shared.label(command)].compactMap { $0 }.joined(separator: "  ")
    }

    func body(content: Content) -> some View {
        let shell = Shell.shared
        content
            .toolbar {
                if !shell.fullPlayer {
                    ToolbarItemGroup(placement: .primaryAction) { ActivityButtons() }
                    ToolbarItemGroup(placement: .navigation) {
                        Button(fluent("go_back"), systemImage: "chevron.left") { Command.back.run() }
                            .disabled(!shell.canGoBack)
                            .help(help(.back))
                        Button(fluent("go_forward"), systemImage: "chevron.right") { Command.forward.run() }
                            .disabled(!shell.canGoForward)
                            .help(help(.forward))
                        Button(fluent("mac_refresh_everything"), systemImage: "arrow.clockwise") { Daemon.shared.refresh() }
                            .disabled(Daemon.shared.refreshing)
                            .help(fluent("mac_refresh_everything"))
                    }
                }
            }
    }
}

struct SearchButton: View {
    var body: some View {
        Button(fluent("search"), systemImage: "magnifyingglass") { Command.palette.run() }
            .keyboardShortcut("f")
            .help([fluent("search"), Shortcuts.shared.label(.palette)].compactMap { $0 }.joined(separator: "  "))
    }
}

/// The inspector contributes its toolbar even while closed. Removing a toolbar item
/// makes AppKit retile the whole window toolbar when the split animation starts.
private struct InspectorMode: View {
    @Environment(\.paneMotion) private var motion

    var body: some View {
        let presented = motion?.inspector ?? Shell.shared.inspector
        InspectorSwitcher()
            .fixedSize()
            .frame(width: presented ? nil : 0)
            .opacity(presented ? 1 : 0)
            .accessibilityHidden(!presented)
            .allowsHitTesting(presented)
    }
}

private struct InspectorToggle: View {
    var body: some View {
        let shell = Shell.shared
        Button(shell.inspector ? fluent("mac_hide_inspector") : fluent("mac_show_inspector"), systemImage: "sidebar.trailing") {
            shell.inspector.toggle()
        }
        .help(shell.inspector ? fluent("mac_hide_inspector") : fluent("mac_show_inspector"))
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
            monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .otherMouseDown]) { [weak self] event in
                let handled = MainActor.assumeIsolated {
                    guard let self, event.window === self.window else { return false }
                    if event.type == .leftMouseDown { self.mouseDownSeen(event); return false }
                    guard event.window?.attachedSheet == nil else { return false }
                    return Shell.shared.navigate(mouseButton: event.buttonNumber)
                }
                return handled ? nil : event
            }
        }

        private func mouseDownSeen(_ event: NSEvent) {
            guard let window, event.window === window, !event.modifierFlags.contains(.control),
                  bounds.contains(convert(event.locationInWindow, from: nil)),
                  case .page(let section)? = Shell.shared.sidebarSelection else { return }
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
private struct SidebarIcon: View {
    let symbol: String
    @Environment(\.themeColors) private var colors
    @Environment(\.backgroundProminence) private var prominence

    var body: some View {
        let icon = Image(systemName: symbol)
            .resizable()
            .scaledToFit()
            .frame(maxWidth: 17, maxHeight: 15)
            .frame(width: 20, height: 18)
        // A sidebar icon takes the system accent whatever the window's tint is, so a theme
        // colors it here, except on the selected row, where the system's own color reads.
        if let accent = colors["accent"], prominence == .standard {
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
                    Text(counted(playlist.trackKeys.count, .song)).font(.caption).foregroundStyle(.secondary)
                }
                if Playback.shared.isCurrent(.playlist(playlist.id)) {
                    Spacer(minLength: 0)
                    Image(systemName: daemon.playing ? "waveform" : "pause.fill")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.tint)
                        .accessibilityLabel(daemon.playing ? fluent("mac_playing") : fluent("mac_paused"))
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
        .sidebarRow(.page(.playlist(playlist.id)))
        .help(playlist.name)
        .contextMenu { PlaylistActions(playlist: playlist) }
        .background(targeted ? Color.accentColor.opacity(0.2) : .clear, in: .rect(cornerRadius: 5))
        .dropDestination(for: SongDragPayload.self) { songs, _ in
            let keys = songs.flatMap(\.keys)
            guard daemon.capabilities.playlists != .none, !keys.isEmpty else { return false }
            daemon.add(keys: keys, to: playlist)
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

    @State private var dismissedSource: String?

    private var returnSource: Source? {
        guard !daemon.network.internetDown, daemon.network.hasLeftSource else { return nil }
        return daemon.sources.first { $0.id == daemon.network.leftSource && !$0.active }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if let job = daemon.runningJobs.first(where: { $0.kind != .scan }) {
                JobProgressView(job: job)
                    .controlSize(.small)
                    .font(.caption)
                    .padding(.horizontal, 8)
                    .padding(.bottom, 6)
            }
            if let source = returnSource {
                if dismissedSource != source.id {
                    HStack {
                        Button(fluent("mac_return_to_arg1", ["v1": source.name]), systemImage: "wifi") {
                            daemon.selectSource(source.id)
                        }
                        Spacer(minLength: 4)
                        Button(fluent("mac_dismiss"), systemImage: "xmark") { dismissedSource = source.id }
                            .labelStyle(.iconOnly)
                    }
                }
            } else if !daemon.network.internetDown, daemon.network.offlineMode == .automatic {
                Button(fluent("mac_go_back_online"), systemImage: "wifi") { daemon.setOffline(false) }
            } else if daemon.network.offlineMode != .off || daemon.network.internetDown {
                Button {
                    daemon.setOffline(false)
                } label: {
                    Label(daemon.network.offlineMode == .requested ? fluent("mac_working_offline") : fluent("mac_no_internet"), systemImage: "wifi.slash")
                }
                .help(daemon.network.offlineMode == .requested ? fluent("mac_click_to_go_back_online") : fluent("mac_kopuz_plays_what_it_has_offline"))
                .disabled(daemon.network.offlineMode != .requested)
            }
            Button {
                openSettings()
            } label: {
                Label(fluent("settings"), systemImage: "gearshape")
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(.rect)
            }
            .help(fluent("settings") + " (⌘,)")
        }
        .onChange(of: returnSource?.id) { dismissedSource = nil }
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
            Text(fluent("mac_sources_arg1", ["v1": "\(daemon.sources.count)"]))
            Picker(fluent("source"), selection: Binding(
                get: { daemon.activeSource?.id ?? "" },
                set: { daemon.selectSource($0) }
            )) {
                ForEach(daemon.sources, id: \.id) { source in
                    let unavailable = daemon.network.internetDown && !source.worksOffline && !source.active
                    Label("\(source.name) · \(source.service.name.string)", systemImage: unavailable ? "wifi.slash" : source.service.icon.symbol)
                        .foregroundStyle(unavailable ? .secondary : .primary)
                        .help(unavailable ? fluent("mac_no_internet_connection") : source.name)
                        .tag(source.id)
                }
            }
            .pickerStyle(.inline)
            SourceAccounts()
            Divider()
            Toggle(Strings.label("offline_mode", "Offline Mode"), isOn: Binding(get: { daemon.network.offlineMode != .off }, set: { daemon.setOffline($0) }))
            Button(fluent("mac_add_or_manage_sources") + "…") {
                UserDefaults.standard.set("sources", forKey: "settings.tab")
                openSettings()
            }
            Button(fluent("settings") + "…") { openSettings() }
        } label: {
            Label {
                HStack(spacing: 6) {
                    Text(daemon.activeSource?.name ?? fluent("mac_no_source"))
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
        .help(fluent("mac_music_source"))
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

struct StatusBanners: View {
    private var daemon: Daemon { .shared }
    @WindowSetting("updates.dismissed") private var dismissed = ""
    @Environment(\.openURL) private var openURL
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private var update: Kopuz_V1_UpdateStatus.OneOf_State? {
        switch daemon.update?.state {
        case .available(let offer), .failed(let offer):
            guard Preferences.shared.window.autoCheckUpdates, dismissed != offer.version else { return nil }
        case .current, nil: return nil
        default: break
        }
        return daemon.update?.state
    }

    var body: some View {
        let scan = daemon.runningJobs.first { $0.kind == .scan }
        let state = update
        VStack(spacing: 0) {
            switch state {
            case .available(let update): offer(update, failed: false)
            case .failed(let update): offer(update, failed: true)
            case .downloading(let download):
                banner("arrow.down.circle") {
                    ProgressView(value: download.hasTotal ? Double(download.done) : nil, total: max(1, Double(download.total))) {
                        Text(fluent("update_downloading", ["version": download.version])).font(.headline)
                    }
                    .progressViewStyle(.linear)
                }
            case .ready(let version):
                banner("checkmark.circle", color: .green) {
                    actionable(title: release(version), detail: fluent("mac_kopuz_is_ready_to_restart")) {
                        Button(fluent("mac_quit_to_update")) { NSApp.terminate(nil) }
                            .buttonStyle(.borderedProminent)
                    }
                }
            default: EmptyView()
            }
            if daemon.network.internetDown {
                banner("wifi.slash", color: .orange) {
                    message(fluent("mac_no_internet_connection"), fluent("mac_kopuz_plays_what_it_has_offline"))
                }
            }
            if let scan {
                banner("music.note.list") { JobProgressView(job: scan) }
            }
            if let error = daemon.playbackError {
                banner("exclamationmark.triangle", color: .orange, dismiss: { daemon.playbackError = nil }) {
                    message(fluent("settings_group_playback"), error).textSelection(.enabled)
                }
            }
        }
        .padding(.horizontal, 28)
        .pageInset()
        .appAnimation(reduceMotion ? nil : .easeOut(duration: 0.18),
                      value: [state != nil, daemon.network.internetDown, scan != nil, daemon.playbackError != nil])
    }

    private func release(_ version: String) -> String {
        "\(fluent("ui_style_kopuz")) \(version)"
    }

    private func offer(_ update: Kopuz_V1_AvailableUpdate, failed: Bool) -> some View {
        let detail = failed ? fluent("mac_couldn_t_update_to_arg1", ["v1": update.version]) : fluent("update_available")
        return banner(failed ? "exclamationmark.triangle" : "arrow.down.circle",
                      color: failed ? .orange : .accentColor, dismiss: { dismissed = update.version }) {
            actionable(title: failed ? fluent("mac_updates") : release(update.version), detail: detail) {
                if let url = URL(string: update.releaseURL), url.scheme == "https" {
                    Button(Strings.label("view_release", "View Release")) { openURL(url) }
                        .buttonStyle(.bordered)
                }
                if update.installable {
                    Button(failed ? fluent("retry") : fluent("plugin_install")) { daemon.installUpdate() }
                        .buttonStyle(.borderedProminent)
                }
            }
        }
    }

    private func message(_ title: String, _ detail: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.headline)
            Text(detail).font(.callout).foregroundStyle(.secondary)
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    private func actionable<Actions: View>(title: String, detail: String, @ViewBuilder actions: () -> Actions) -> some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) {
                message(title, detail).fixedSize()
                Spacer(minLength: 4)
                actions()
            }
            VStack(alignment: .leading, spacing: 8) {
                message(title, detail)
                ViewThatFits(in: .horizontal) {
                    HStack { actions() }
                    VStack(alignment: .leading) { actions() }
                }
                .controlSize(.small)
            }
        }
    }

    private func banner<Content: View>(_ symbol: String, color: Color = .accentColor, dismiss: (() -> Void)? = nil,
                                       @ViewBuilder content: () -> Content) -> some View {
        HStack(spacing: 12) {
            Image(systemName: symbol)
                .font(.title2.weight(.medium))
                .foregroundStyle(color)
                .frame(width: 24)
                .accessibilityHidden(true)
            content()
                .buttonBorderShape(.capsule)
                .frame(maxWidth: .infinity, alignment: .leading)
            if let dismiss {
                Button(fluent("mac_dismiss"), systemImage: "xmark", action: dismiss)
                    .labelStyle(.iconOnly)
                    .buttonStyle(.bordered)
                    .buttonBorderShape(.circle)
                    .help(fluent("mac_dismiss"))
            }
        }
        .padding(.leading, 14)
        .padding(.trailing, 12)
        .padding(.vertical, 10)
        .glassPanel(radius: 16)
        .padding(.top, 8)
        .transition(.opacity.combined(with: .offset(y: -5)))
    }
}

private struct Connecting: View {
    private var daemon: Daemon { .shared }
    @State private var delayed = false

    private var title: String {
        if daemon.setupFailed { return fluent("mac_couldn_t_connect_to_kopuz") }
        if daemon.starting { return fluent("mac_starting_kopuz") }
        return daemon.attempts == 0 ? fluent("mac_connecting_to_kopuz") : fluent("mac_reconnecting_to_kopuz_attempt_arg1", ["v1": "\(daemon.attempts)"])
    }

    /// A daemon that went away after the page loaded leaves the page on screen behind the status.
    private var lost: Bool { daemon.attempts > 0 && !daemon.setupFailed && !daemon.starting }

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: "music.note.house")
        } description: {
            if (delayed || daemon.setupFailed) && !daemon.status.isEmpty {
                Text(daemon.status).textSelection(.enabled).frame(maxWidth: 420)
            }
        } actions: {
            if daemon.setupFailed {
                Button(fluent("tray_quit")) { NSApp.terminate(nil) }
            } else {
                ProgressView().controlSize(.small)
                if delayed && !daemon.starting {
                    Button(Strings.label("retry_now", "Retry Now")) { daemon.retryNow() }
                }
            }
        }
        .modifier(ReconnectCard(lost: lost))
        .task {
            try? await Task.sleep(for: .seconds(3))
            if !Task.isCancelled { delayed = true }
        }
    }
}

private struct ReconnectCard: ViewModifier {
    let lost: Bool

    func body(content: Content) -> some View {
        if lost {
            content
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: 480)
                .background(.regularMaterial, in: .rect(cornerRadius: 16))
                .padding(.top, 64)
                .padding(.horizontal, 24)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .background(.background.opacity(0.45))
        } else {
            content
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(.regularMaterial)
        }
    }
}

/// First run: nothing to play from until a source is added.
private struct Welcome: View {
    @State private var adding = false

    var body: some View {
        ContentUnavailableView {
            Label(fluent("welcome_title"), systemImage: "music.note.house")
        } description: {
            Text(fluent("mac_add_your_music_to_get_started"))
        } actions: {
            Button(fluent("mac_add_music") + "…") { adding = true }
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

/// A sidebar list leaves a selected row it has not drawn unselected, so a selection made from
/// elsewhere (a shortcut, the palette, Back) brings its row into view.
private struct RevealSelection: ViewModifier {
    func body(content: Content) -> some View {
        ScrollViewReader { proxy in
            content.onChange(of: Shell.shared.sidebarSelection) { _, item in
                if let item { proxy.scrollTo(item) }
            }
        }
    }
}

extension View {
    /// A sidebar row: selected by `item`, and found by it to scroll into view.
    func sidebarRow(_ item: SidebarItem) -> some View {
        tag(item).id(item)
    }

    func revealsSelection() -> some View { modifier(RevealSelection()) }

    /// Rows scrolling under the sidebar's foot fade out under the system's hard edge, which the
    /// soft one leaves legible as blurred text between the foot's items.
    @ViewBuilder
    func footEdge() -> some View {
        if #available(macOS 26.0, *) {
            scrollEdgeEffectStyle(.hard, for: .bottom)
        } else {
            self
        }
    }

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

/// Toasts above the player bar, and above a selection bar while one is up so its buttons stay reachable.
private struct NoticeStack: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    private var reduceMotion: Bool { Preferences.shared.window.reduceAnimations || accessibilityReduceMotion }

    var body: some View {
        if daemon.connected {
            VStack(spacing: 8) {
                ForEach(daemon.notices.visible.suffix(3)) { notice in
                    NoticeToast(notice: notice)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .padding(.horizontal, 16)
            .padding(.bottom, shell.fullPlayer ? 16 : PlayerBar.clearance + 4 + shell.selectionBar)
            .appAnimation(reduceMotion ? nil : .snappy, value: daemon.notice)
        }
    }
}
