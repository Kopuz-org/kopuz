import KopuzProto
import SwiftUI

/// Live window resizing writes frames to UserDefaults many times a second. Only invalidate
/// views reading the particular preference that changed, including its control in Settings.
@MainActor private var windowSettings: [String: AnyObject] = [:]

@MainActor @propertyWrapper
struct WindowSetting<Value: Equatable> {
    @Observable fileprivate final class Entry {
        var value: Value
        let save: (Value) -> Void

        init(_ value: Value, save: @escaping (Value) -> Void) {
            self.value = value
            self.save = save
        }
    }

    private let entry: Entry

    private init(_ key: String, load: () -> Value, save: @escaping (Value) -> Void) {
        if let stored = windowSettings[key] as? Entry {
            entry = stored
        } else {
            entry = Entry(load(), save: save)
            windowSettings[key] = entry
        }
    }

    private init(_ key: String, fallback: Value, read: (UserDefaults) -> Value?) {
        self.init(key) {
            let defaults = UserDefaults.standard
            return defaults.object(forKey: key) == nil ? fallback : read(defaults) ?? fallback
        } save: { UserDefaults.standard.set($0, forKey: key) }
    }

    init(wrappedValue fallback: Value, _ key: String) where Value == Bool {
        self.init(key, fallback: fallback) { $0.bool(forKey: key) }
    }

    init(wrappedValue fallback: Value, _ key: String) where Value == Int {
        self.init(key, fallback: fallback) { $0.integer(forKey: key) }
    }

    init(wrappedValue fallback: Value, _ key: String) where Value == Double {
        self.init(key, fallback: fallback) { $0.double(forKey: key) }
    }

    init(wrappedValue fallback: Value, _ key: String) where Value == String {
        self.init(key, fallback: fallback) { $0.string(forKey: key) }
    }

    init(wrappedValue fallback: Value, _ key: String) where Value == Data {
        self.init(key, fallback: fallback) { $0.data(forKey: key) }
    }

    init(wrappedValue fallback: Value, _ key: String) where Value: RawRepresentable, Value.RawValue == String {
        self.init(key) {
            UserDefaults.standard.string(forKey: key).flatMap { Value(rawValue: $0) } ?? fallback
        } save: { UserDefaults.standard.set($0.rawValue, forKey: key) }
    }

    init<Row>(wrappedValue fallback: Value, _ key: String) where Value == TableColumnCustomization<Row> {
        self.init(key) {
            guard let data = UserDefaults.standard.data(forKey: key) else { return fallback }
            return (try? JSONDecoder().decode(Value.self, from: data)) ?? fallback
        } save: { value in
            if let data = try? JSONEncoder().encode(value) { UserDefaults.standard.set(data, forKey: key) }
        }
    }

    var wrappedValue: Value {
        get { entry.value }
        nonmutating set {
            guard entry.value != newValue else { return }
            entry.save(newValue)
            entry.value = newValue
        }
    }

    var projectedValue: Binding<Value> {
        Binding(get: { wrappedValue }, set: { wrappedValue = $0 })
    }
}

enum Destination: Hashable {
    /// `library` is the Songs page.
    case home, artists, albums, library, favorites, playlists, discover, radio, genres, stats, downloads, folders
    case playlist(String)

    static let roots: [Self] = [.home, .discover, .radio, .artists, .albums, .library, .favorites, .genres, .folders, .downloads, .stats, .playlists]

    var key: String {
        switch self {
        case .playlist(let id): "playlist:\(id)"
        default: String(describing: self)
        }
    }

    static func root(_ key: String) -> Self? { roots.first { $0.key == key } }

    var title: String {
        switch self {
        case .home: fluent("home")
        case .artists: fluent("artists")
        case .albums: fluent("albums")
        case .library: fluent("search_filter_songs")
        case .favorites: fluent("favorites")
        case .playlists: fluent("playlists")
        case .discover: fluent("discover")
        case .radio: fluent("radio")
        case .genres: fluent("genres")
        case .stats: fluent("mac_listening")
        case .downloads: fluent("downloads")
        case .folders: fluent("folders")
        case .playlist: fluent("pinned_playlist")
        }
    }

    var symbol: String {
        switch self {
        case .home: "house"
        case .artists: "music.microphone"
        case .albums: "rectangle.stack"
        case .library: "music.note"
        case .favorites: "heart"
        case .playlists: "square.grid.2x2"
        case .discover: "sparkles"
        case .radio: "dot.radiowaves.left.and.right"
        case .genres: "music.quarternote.3"
        case .stats: "chart.bar.xaxis"
        case .downloads: "arrow.down.circle"
        case .folders: "folder"
        case .playlist: "music.note.list"
        }
    }
}

/// A row of the sidebar lists: a page, or an album, artist or folder pin, which opens its page on
/// top of the section.
enum SidebarItem: Hashable {
    case page(Destination)
    case pin(String)
}

enum Route: Hashable {
    case album(id: String, title: String)
    case artist(key: String, name: String)
    case playlist(String)
    case playlistFolder(String)
    case genre(String)
    /// A source's own album, playlist, artist or page, which only it can list.
    case catalog(kind: Kopuz_V1_CatalogItemKind, id: String, title: String)
}

/// A small question the window asks over its content.
enum Prompt: Identifiable {
    case newPlaylist([Track])
    case rename(Playlist)

    var id: String {
        switch self {
        case .newPlaylist: "new"
        case .rename(let playlist): "rename-\(playlist.id)"
        }
    }
}

enum Pane: Hashable, Identifiable, RawRepresentable {
    case queue, lyrics, plugin(String)

    var id: Self { self }

    init?(rawValue: String) {
        switch rawValue {
        case "queue": self = .queue
        case "lyrics": self = .lyrics
        case let id where id.hasPrefix("panel:"): self = .plugin(id)
        default: return nil
        }
    }

    var rawValue: String {
        switch self {
        case .queue: "queue"
        case .lyrics: "lyrics"
        case .plugin(let id): id
        }
    }

    @MainActor static var available: [Self] {
        [.queue, .lyrics] + Plugins.shared.panels(for: .nowPlaying).map { .plugin($0.paneID) }
    }

    @MainActor var title: String {
        switch self {
        case .queue: fluent("up_next")
        case .lyrics: fluent("lyrics")
        case .plugin(let id): Plugins.shared.panels.first { $0.paneID == id }?.title ?? fluent("plugins")
        }
    }

    var symbol: String {
        switch self {
        case .queue: "list.bullet"
        case .lyrics: "quote.bubble"
        case .plugin: "puzzlepiece.extension"
        }
    }
}

/// Window state every page can reach: the sidebar selection, the detail stack, the search field
/// and the inspector.
@MainActor
@Observable
final class Shell {
    static let shared = Shell(defaults: .standard)

    private struct Location {
        let section: Destination
        let path: [Route]
        let filter: LibraryFilter
    }

    private let defaults: UserDefaults?
    private var filters: [String: LibraryFilter] = [:]
    private var previous: [Location] = []
    private var next: [Location] = []
    @ObservationIgnored private var restoring = false

    private func location(_ page: Destination) -> Location {
        Location(section: page, path: browsePath, filter: filters[page.key] ?? .init())
    }

    private func remember(_ page: Destination) {
        previous.append(location(page))
        if previous.count > 100 { previous.removeFirst() }
        next.removeAll()
    }

    func filter(for page: Destination) -> Binding<LibraryFilter> {
        Binding(get: { self.filters[page.key] ?? .init() }, set: { value in
            var old = self.filters[page.key] ?? LibraryFilter()
            old.search = value.search
            if old != value && self.section == page { self.remember(page) }
            self.saveFilter(value, for: page)
        })
    }

    private func saveFilter(_ filter: LibraryFilter, for page: Destination) {
        filters[page.key] = filter
        defaults?.set(try? JSONEncoder().encode(filters), forKey: "navigation.filters")
    }

    private func restore(_ location: Location) {
        restoring = true
        defer { restoring = false }
        section = location.section
        browsePath = location.path
        saveFilter(location.filter, for: location.section)
        fullPlayer = false
    }

    var canGoBack: Bool { !path.isEmpty || searching || !previous.isEmpty }

    func goBack() {
        if !path.isEmpty { path.removeLast(); return }
        if searching { query = ""; return }
        guard let page = section, let entry = previous.popLast() else { return }
        next.append(location(page))
        restore(entry)
    }

    /// Picking a page in the sidebar leaves search, the way Music does.
    var section: Destination? = .home {
        didSet {
            guard section != oldValue, !restoring else { return }
            pinCursor = nil
            if let oldValue, section != nil { remember(oldValue) }
            toRoot()
        }
    }
    /// What the detail stack shows: the search results and what was opened from them while
    /// searching, otherwise the section and the pages pushed on it. Each keeps its own pages, so
    /// clearing the field returns to exactly the page that was open.
    var path: [Route] {
        get { searching ? searchPath : browsePath }
        set {
            if newValue == path { return }
            if path.starts(with: newValue) {
                if searching {
                    forward.append(contentsOf: path.dropFirst(newValue.count).reversed())
                } else if let section {
                    for count in (newValue.count + 1...path.count).reversed() {
                        next.append(Location(section: section, path: Array(path.prefix(count)), filter: filters[section.key] ?? .init()))
                    }
                }
            } else {
                if !searching { next.removeAll() }
                forward.removeAll()
            }
            if searching { searchPath = newValue } else { browsePath = newValue }
        }
    }
    private var forward: [Route] = []
    var canGoForward: Bool { searching ? !forward.isEmpty : !next.isEmpty }

    func goForward() {
        if searching {
            if let route = forward.popLast() { searchPath.append(route) }
            return
        }
        guard let page = section, let entry = next.popLast() else { return }
        if page != entry.section || !entry.path.starts(with: browsePath) || entry.path == browsePath {
            previous.append(location(page))
        }
        restore(entry)
    }

    /// Mouse buttons 4 and 5, which AppKit numbers 3 and 4, go back and forward.
    func navigate(mouseButton: Int) -> Bool {
        switch mouseButton {
        case 3: goBack()
        case 4: goForward()
        default: return false
        }
        return true
    }

    @ObservationIgnored var shelfOffsets: [HomeShelf: CGFloat] = [:]

    func sourceChanged() {
        shelfOffsets.removeAll()
        if section != .downloads { select(.home) }
        previous.removeAll()
        next.removeAll()
        filters.removeAll()
        defaults?.removeObject(forKey: "navigation.filters")
    }

    private var browsePath: [Route] = []
    private var searchPath: [Route] = []
    var focusFilter = false
    /// The sidebar lists holding keyboard focus. Focus moving straight from one list to the
    /// other can report the new list before the old one lets go.
    @ObservationIgnored var focusedSidebars = Set<UUID>()
    var sidebarFocused: Bool { !focusedSidebars.isEmpty }

    /// The album, artist or folder pin last opened from the sidebar. Those pins open a page
    /// rather than becoming the list's selection, so the selection cannot say which one it was.
    @ObservationIgnored var pinCursor: String?

    /// The sidebar lists' selection: the album, artist or folder pin whose page is showing, which
    /// GPUI's panel marks active the same way, otherwise the section.
    var sidebarSelection: SidebarItem? {
        get { sidebarSelection(pins: .shared) }
        set { pick(newValue, pins: .shared) }
    }

    func sidebarSelection(pins: Pins) -> SidebarItem? {
        if pins.shown, let route = path.last, let pin = pins.pins.first(where: { $0.opens(route) }) {
            return .pin(pin.id)
        }
        return section.map(SidebarItem.page)
    }

    func pick(_ item: SidebarItem?, pins: Pins) {
        switch item {
        case .pin(let id):
            guard let pin = pins.pins.first(where: { $0.id == id }), let route = pin.route else { return }
            open(route)
            pinCursor = pin.id
        case .page(let page) where page == section:
            // Only reachable from a selected pin: its section's own row goes back to the top.
            select(page)
        case .page(let page):
            section = page
        case nil:
            section = nil
        }
    }

    /// Option-Up and Option-Down on the pin or playlist last picked in a focused sidebar list
    /// move it, the way GPUI's panel moves its cursor row.
    func sidebarShortcut(_ event: NSEvent, pins: Pins = .shared) -> Bool {
        guard sidebarFocused, let window = event.window,
              window === PlayerWindow.library, window.attachedSheet == nil,
              let delta = Pins.movement(event) else { return false }
        if let cursor = pinCursor, let pin = pins.pins.first(where: { $0.id == cursor }) {
            pins.move(pin, by: delta)
            return true
        }
        guard case .playlist(let id)? = section else { return false }
        let daemon = Daemon.shared
        let layout = SidebarLayout.shared
        return layout.move(playlist: id, by: delta,
                           panel: layout.panelIDs(playlists: daemon.playlists, folders: daemon.folders), pins: pins)
    }

    func libraryShortcut(_ event: NSEvent) -> Bool {
        let sections: [Destination] = [.playlists, .library, .albums, .artists]
        guard let section, let window = event.window, window === PlayerWindow.library, window.attachedSheet == nil,
              window.sheetParent == nil, !fullPlayer, !Palette.shared.isOpen,
              !searching, path.isEmpty, !(window.firstResponder is NSText),
              section == .favorites || sections.contains(section) else { return false }
        let flags = event.modifierFlags.intersection([.command, .control, .option, .shift])
        if flags.isEmpty, event.charactersIgnoringModifiers == "/" {
            focusFilter.toggle()
            return true
        }
        guard event.keyCode == 48, flags.subtracting(.shift) == .control,
              let index = sections.firstIndex(of: section) else { return false }
        select(sections[(index + (flags.contains(.shift) ? sections.count - 1 : 1)) % sections.count])
        return true
    }
    var query = "" {
        didSet {
            let searching = !query.trimmingCharacters(in: .whitespaces).isEmpty
            if searching != self.searching || (searching && query != oldValue) {
                searchPath = []
                forward.removeAll()
                self.searching = searching
            }
        }
    }
    private(set) var searching = false
    var inspector = UserDefaults.standard.bool(forKey: "shell.inspector") {
        didSet { UserDefaults.standard.set(inspector, forKey: "shell.inspector") }
    }
    // While the queue is selected, its split animation must not invalidate hidden lyrics.
    var showsInspectorLyrics: Bool { pane == .lyrics && inspector }
    var pane = UserDefaults.standard.string(forKey: "shell.pane").flatMap(Pane.init) ?? .queue {
        didSet { UserDefaults.standard.set(pane.rawValue, forKey: "shell.pane") }
    }
    // Disclosure state the main window keeps across launches. Held here rather than in
    // @AppStorage: an @AppStorage view re-evaluates on every write to the app's defaults, and a
    // live resize writes the window and split view frames there on each frame.
    var libraryExpanded = Shell.stored("sidebar.library") {
        didSet { UserDefaults.standard.set(libraryExpanded, forKey: "sidebar.library") }
    }
    var activityExpanded = Shell.stored("sidebar.activity") {
        didSet { UserDefaults.standard.set(activityExpanded, forKey: "sidebar.activity") }
    }
    var playlistsExpanded = Shell.stored("sidebar.playlists") {
        didSet { UserDefaults.standard.set(playlistsExpanded, forKey: "sidebar.playlists") }
    }
    var pinnedExpanded = Shell.stored("sidebar.pinned") {
        didSet { UserDefaults.standard.set(pinnedExpanded, forKey: "sidebar.pinned") }
    }
    var showsQueueHistory = Shell.stored("queue.history", default: false) {
        didSet { UserDefaults.standard.set(showsQueueHistory, forKey: "queue.history") }
    }
    /// What Now Playing shows beside the artwork, nil for the artwork alone. Kept apart from the
    /// inspector's pane: each remembers its own choice.
    var nowPlayingSide: Pane? = Shell.storedSide() {
        didSet { UserDefaults.standard.set(nowPlayingSide?.rawValue ?? "none", forKey: "shell.nowPlayingSide") }
    }
    var quickControls = false
    var roomForStatistics = false
    private var statisticsChoice: Bool?
    var showsStatistics: Bool {
        get { statisticsChoice ?? roomForStatistics }
        set { statisticsChoice = newValue }
    }
    var importingPlaylist = false
    var prompt: Prompt?
    /// The full-window Now Playing view, over everything else.
    var fullPlayer = false
    /// Heights of the selection bars on screen. A bar leaving in the same transaction as the next
    /// one arrives removes only its own entry.
    var selectionBars: [UUID: CGFloat] = [:]
    /// Height of the selection bar on the current page, 0 when none is shown.
    var selectionBar: CGFloat { selectionBars.values.max() ?? 0 }
    var focusDownloadURL = false
    var showingShortcuts = false
    /// False while no window of the app can be seen (hidden, minimized or covered), so drifting
    /// washes and playhead clocks stop redrawing.
    private(set) var onScreen = true
    /// The player bar and the inspector can be seen: the window is on screen and Now Playing
    /// does not cover them.
    var barInView: Bool { onScreen && !fullPlayer }

    init(defaults: UserDefaults? = nil) {
        self.defaults = defaults
        if let page = defaults?.string(forKey: "navigation.start"), let destination = Destination.root(page) {
            restoring = true
            section = destination
            restoring = false
        }
        if let data = defaults?.data(forKey: "navigation.filters") {
            filters = (try? JSONDecoder().decode([String: LibraryFilter].self, from: data)) ?? [:]
        }
        let names = [
            NSWindow.didChangeOcclusionStateNotification,
            NSApplication.didHideNotification,
            NSApplication.didUnhideNotification,
        ]
        for name in names {
            NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.updateOnScreen() }
            }
        }
    }

    private static func stored(_ key: String, default value: Bool = true) -> Bool {
        UserDefaults.standard.object(forKey: key) as? Bool ?? value
    }

    private static func storedSide() -> Pane? {
        switch UserDefaults.standard.string(forKey: "shell.nowPlayingSide") {
        case nil: .lyrics
        case "none": nil
        case let raw?: Pane(rawValue: raw) ?? .lyrics
        }
    }

    /// A click on a sidebar row, also on the one already selected: always lands on that
    /// destination's root, leaving search and any pushed page.
    func select(_ destination: Destination) {
        fullPlayer = false
        if section == destination {
            if !browsePath.isEmpty { remember(destination) }
            toRoot()
        } else { section = destination }
    }

    private func toRoot() {
        forward.removeAll()
        browsePath = []
        searchPath = []
        query = ""
    }

    private func updateOnScreen() {
        #if KOPUZ_PERF
        // Measured runs happen on a headless or locked session, where every window is occluded.
        let visible = true
        #else
        let visible = !NSApp.isHidden && NSApp.windows.contains {
            $0.isVisible && $0.canBecomeMain && $0.occlusionState.contains(.visible)
        }
        #endif
        if visible != onScreen { onScreen = visible }
    }

    /// Push `route`, closing Now Playing first so the page it opens is not hidden under it.
    func open(_ route: Route) {
        fullPlayer = false
        if path.last != route { path.append(route) }
    }

    func show(_ pane: Pane) {
        if inspector && self.pane == pane {
            inspector = false
        } else {
            self.pane = pane
            inspector = true
        }
    }

    func openAlbum(of track: Track) {
        guard !track.albumID.isEmpty else { return }
        open(.album(id: track.albumID, title: track.album))
    }

    func open(_ item: Kopuz_V1_CatalogItem) {
        switch item.kind {
        case .track, .episode, .video:
            Playback.shared.playSong(item)
        default:
            open(.catalog(kind: item.kind, id: item.id, title: item.title))
        }
    }

    /// The page the queue was built from and its name, for the "playing from" link; a plain list
    /// of songs or a station has none.
    var playingFrom: (name: String, route: Route)? {
        let daemon = Daemon.shared
        guard let context = daemon.context?.kind, let track = daemon.track else { return nil }
        switch context {
        case .album(let album), .albumRadio(let album):
            let name = track.albumID == album.id ? track.album : ""
            return name.isEmpty ? nil : (name, .album(id: album.id, title: name))
        case .artistKey, .artistRadio:
            let key = if case .artistRadio(let radio) = context { radio.key } else { daemon.context?.artistKey ?? "" }
            guard let credit = track.credits.first(where: { $0.key == key }) else { return nil }
            return (credit.name, .artist(key: key, name: credit.name))
        case .genre(let genre):
            return (genre.name, .genre(genre.name))
        case .playlist(let playlist), .playlistRadio(let playlist):
            guard let name = daemon.playlists.first(where: { $0.id == playlist.id })?.name else { return nil }
            return (name, .playlist(playlist.id))
        default:
            return nil
        }
    }

    func openArtist(of track: Track) {
        let billed = track.artist.trimmingCharacters(in: .whitespaces)
        let credit = track.credits.first { $0.name.trimmingCharacters(in: .whitespaces) == billed } ?? track.credits.first
        if let credit, !credit.key.isEmpty {
            open(.artist(key: credit.key, name: credit.name))
        }
    }
}
