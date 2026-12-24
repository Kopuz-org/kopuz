import KopuzProto
import SwiftUI

struct ContentView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @FocusState private var searchFocused: Bool
    @State private var width: CGFloat = 1280
    /// The first connection has loaded everything the sidebar lists. Until then the window is
    /// covered, and rows added one load at a time would only be laid out again and again.
    @State private var started = false
    @Environment(\.windowIsFullScreen) private var fullScreen
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    var body: some View {
        @Bindable var shell = shell
        // The sidebar and inspector belong to separate split views. Reserve at
        // least 375 points between them for the header actions and transport.
        let extra = max(0, width - 900)
        NavigationSplitView {
            Group {
                if started {
                    Sidebar()
                } else {
                    List {}.listStyle(.sidebar)
                }
            }
            .themedColumn()
            .navigationSplitViewColumnWidth(min: 190, ideal: 220, max: shell.inspector ? min(300, 225 + extra * 0.4) : 300)
        } detail: {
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
                            case .playlistFolder(let id): PlaylistsPage(folderID: id)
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
        .toolbar(removing: .title)
        .toolbar(shell.fullPlayer ? .hidden : .visible, for: .windowToolbar)
        .windowToolbarFullScreenVisibility(shell.fullPlayer ? .onHover : .visible)
        .searchable(text: $shell.query, placement: .toolbar, prompt: "Search")
        .searchFocused($searchFocused)
        .onChange(of: shell.focusSearch) { searchFocused = true }
        .onChange(of: daemon.connected, initial: true) { if daemon.connected { started = true } }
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
                .inspectorColumnWidth(min: 260, ideal: 290, max: min(420, 300 + extra * 0.6))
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
        .allowsHitTesting(!shell.fullPlayer && !Palette.shared.isOpen)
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
        .animation(reduceMotion ? nil : .snappy, value: daemon.notice)
        .transaction { if reduceMotion { $0.disablesAnimations = true } }
        // Outside the reduce motion transaction, which would drop it: there Now Playing fades.
        .animation(NowPlayingView.motion(reduced: reduceMotion), value: shell.fullPlayer)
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
        // The daemon also moves to another source by itself, when the internet drops, and every open
        // page and result belongs to the source it left. What plays stays on screen.
        .onChange(of: daemon.activeSource?.id) { old, new in
            guard let old, let new, old != new else { return }
            let playerOpen = shell.fullPlayer
            shell.select(.home)
            shell.fullPlayer = playerOpen
        }
        .task(id: "\(daemon.connected)-\(daemon.configRevision)") {
            await Preferences.shared.load()
            await Plugins.shared.load()
            Shell.shared.validatePanels(available: !Plugins.shared.panels(for: .nowPlaying).isEmpty)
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
            case .artists: ArtistsPage()
            case .albums: AlbumsPage()
            case .library: SongsPage()
            case .favorites: FavoritesPage()
            case .playlists: PlaylistsPage()
            case .discover: DiscoverPage()
            case .radio: RadioPage()
            case .genres: GenresPage()
            case .stats: StatsPage()
            case .downloads: DownloadsPage()
            case .folders: FoldersPage()
            case .playlist(let id): PlaylistPage(id: id).id(id)
            }
        }
    }
}

/// Home, Discover and Radio, then the library, activity, pinned and playlist sections, each
/// folding away. A source's own pages are not listed here: Discover leads with them.
struct Sidebar: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.themeColors) private var colors
    @AppStorage("sidebar.library") private var libraryExpanded = true
    @AppStorage("sidebar.activity") private var activityExpanded = true
    @AppStorage("sidebar.playlists") private var playlistsExpanded = true
    @State private var expandedFolders: Set<String> = []

    var body: some View {
        @Bindable var shell = shell
        List(selection: $shell.section) {
            Section {
                SourceMenu()
                rows(listen)
            }
            Section(fluent("library"), isExpanded: $libraryExpanded) {
                rows(library.filter { !Self.activity.contains($0) })
            }
            Section(fluent("activity"), isExpanded: $activityExpanded) {
                rows(Self.activity)
            }
            PinnedSection()
            Section(isExpanded: $playlistsExpanded) {
                rows([.playlists])
                let filed = Set(daemon.folders.flatMap(\.playlistIds))
                ForEach(daemon.folders, id: \.id) { folder in
                    let expanded = expandedFolders.contains(folder.id)
                    // A native DisclosureGroup reserves a leading arrow for every row in the list.
                    HStack(spacing: 4) {
                        Label { Text(folder.name) } icon: { SidebarIcon(symbol: "folder") }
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
                            PlaylistRow(playlist: playlist).padding(.leading, 18)
                        }
                    }
                }
                ForEach(daemon.playlists.filter { !filed.contains($0.id) }, id: \.id) { playlist in
                    PlaylistRow(playlist: playlist)
                }
            } header: {
                HStack(spacing: 8) {
                    Text(fluent("playlists"))
                    Spacer()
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
        .listStyle(.sidebar)
        .background(Reselection(themed: colors["accent"] != nil))
        // The native list can reserve a second gutter even with overlay scrollers preferred.
        .scrollIndicators(.never, axes: .vertical)
        .bottomBar { SidebarStatus() }
    }

    private func rows(_ destinations: [Destination]) -> some View {
        ForEach(destinations, id: \.self) { destination in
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

private extension View {
    func shellChrome() -> some View { modifier(ShellChrome()) }
}

/// A pushed page replaces everything in the detail column, whatever is attached to the stack
/// included, so each page carries the toast and the toolbar itself.
private struct ShellChrome: ViewModifier {
    func body(content: Content) -> some View {
        let shell = Shell.shared
        content
            .overlay(alignment: .bottom) {
                if let notice = Daemon.shared.notice {
                    NoticeToast(notice: notice)
                        .padding(.horizontal, 16)
                        .padding(.bottom, PlayerBar.clearance + 4)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                        .onTapGesture { Daemon.shared.notice = nil }
                }
            }
            .toolbar {
                ToolbarItemGroup(placement: .navigation) {
                    Button("Back", systemImage: "chevron.backward") { Command.back.run() }
                        .disabled(shell.path.isEmpty)
                        .help("Back")
                    Button("Forward", systemImage: "chevron.forward") { Command.forward.run() }
                        .disabled(!shell.canGoForward)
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
        guard probe.themed != themed else { return }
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
            monitor = NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { [weak self] event in
                MainActor.assumeIsolated { self?.mouseDownSeen(event) }
                return event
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

/// A sidebar glyph fitted to one box, so wide symbols such as the theatre masks line up with
/// the rest instead of drawing at their natural, larger width.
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

    var body: some View {
        Label {
            HStack {
                Text(playlist.name)
                    .lineLimit(1)
                    .truncationMode(.tail)
                if Playback.shared.isCurrent(.playlist(playlist.id)) {
                    Spacer(minLength: 0)
                    Image(systemName: daemon.playing ? "waveform" : "pause.fill")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.tint)
                        .accessibilityLabel(daemon.playing ? "Playing" : "Paused")
                }
            }
        } icon: {
            if let ref {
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
        .dropDestination(for: String.self) { keys, _ in
            Task {
                guard let found = await daemon.perform({ try await $0.getTracksByKeys(.with { $0.keys = keys }) }) else { return }
                // A streamed song need not be in the library to join a playlist. A folder source takes
                // only what it holds, since dropped text would otherwise be stored as a song.
                let tracks = daemon.capabilities.scanFolders ? found.items : keys.map { key in Track.with { $0.key = key } }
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

/// The foot of the sidebar: running jobs and the offline state when there are any, then
/// Settings, so it does not hide in the app menu.
private struct SidebarStatus: View {
    private var daemon: Daemon { .shared }
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if let job = daemon.runningJobs.first {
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
            Picker("Source", selection: Binding(
                get: { daemon.activeSource?.id ?? "" },
                set: { daemon.selectSource($0) }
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
                Image(systemName: "circle.fill")
                    .font(.system(size: 7))
                    .foregroundStyle(stateColor)
                    .frame(width: 20)
            }
            .contentShape(.rect)
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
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
    @State private var details = false

    var body: some View {
        ContentUnavailableView {
            Label("Connecting to Kopuz", systemImage: "music.note.house")
        } description: {
            Text("Kopuz is starting its music service. This takes a moment the first time.")
        } actions: {
            VStack(spacing: 12) {
                ProgressView()
                    .controlSize(.small)
                if !daemon.status.isEmpty {
                    DisclosureGroup("Details", isExpanded: $details) {
                        Text(daemon.status)
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                            .frame(maxWidth: 420, alignment: .leading)
                    }
                    .frame(maxWidth: 420)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(.windowBackground)
        // By now it is not a slow start, and the reason must not stay folded away.
        .task {
            try? await Task.sleep(for: .seconds(8))
            if !Task.isCancelled { details = true }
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
    func updateNSView(_ probe: Probe, context: Context) {}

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
            if let scroll = view as? NSScrollView, !(scroll.documentView is NSTableView), scroll.scrollerStyle != .overlay {
                scroll.scrollerStyle = .overlay
            }
            for subview in view.subviews { apply(in: subview) }
        }
    }
}
