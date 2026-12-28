import AppKit
import KopuzProto
import SwiftUI

/// Segmented tabs inside the unified Library destination, defaulting to All Songs.
enum LibraryTab: String, CaseIterable, Identifiable {
    case songs, albums, artists, playlists

    var id: Self { self }

    var title: String {
        switch self {
        case .songs: String(localized: "All Songs")
        case .albums: fluent("albums")
        case .artists: fluent("artists")
        case .playlists: fluent("playlists")
        }
    }

    var symbol: String {
        switch self {
        case .songs: "music.note"
        case .albums: "rectangle.stack"
        case .artists: "music.microphone"
        case .playlists: "square.grid.2x2"
        }
    }
}

enum Destination: Hashable {
    /// `library` is the unified Library (All Songs · Albums · Artists · Playlists), defaulting to All Songs.
    case home, library, favorites, discover, radio, genres, stats, downloads, folders
    case playlist(String)
    case playlistFolder(String)

    var title: String {
        switch self {
        case .home: fluent("home")
        case .library: fluent("library")
        case .favorites: fluent("favorites")
        case .discover: fluent("discover")
        case .radio: fluent("radio")
        case .genres: fluent("genres")
        case .stats: String(localized: "Listening")
        case .downloads: fluent("downloads")
        case .folders: fluent("folders")
        case .playlist: fluent("pinned_playlist")
        case .playlistFolder: fluent("folders")
        }
    }

    var symbol: String {
        switch self {
        case .home: "house"
        case .library: "square.stack.3d.up"
        case .favorites: "heart"
        case .discover: "sparkles"
        case .radio: "dot.radiowaves.left.and.right"
        case .genres: "music.quarternote.3"
        case .stats: "chart.bar.xaxis"
        case .downloads: "arrow.down.circle"
        case .folders: "folder"
        case .playlist: "music.note.list"
        case .playlistFolder: "folder"
        }
    }
}

enum Route: Hashable {
    case album(id: String, title: String)
    case artist(key: String, name: String)
    case playlist(String)
    case playlistFolder(String)
    case folder(String)
    case genre(String)
    /// A source's own album, playlist, artist or page, which only it can list.
    case catalog(kind: Kopuz_V1_CatalogItemKind, id: String, title: String)

    /// Matches the same destination even when a deep link or pin carries an empty/different title.
    func isSameDestination(as other: Route) -> Bool {
        switch (self, other) {
        case (.album(let lhs, _), .album(let rhs, _)): lhs == rhs
        case (.artist(let lhs, _), .artist(let rhs, _)): lhs == rhs
        case (.catalog(let lKind, let lID, _), .catalog(let rKind, let rID, _)): lKind == rKind && lID == rID
        default: self == other
        }
    }
}

/// A small question the window asks over its content for playlists.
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

/// Sheet prompt for creating or renaming a playlist folder.
enum FolderPrompt: Identifiable {
    case new(moving: Playlist?)
    case rename(Kopuz_V1_PlaylistFolderInfo)

    var id: String {
        switch self {
        case .new(let playlist): "new-folder-\(playlist?.id ?? "")"
        case .rename(let folder): "rename-folder-\(folder.id)"
        }
    }
}

enum Pane: String, CaseIterable, Identifiable {
    case queue, lyrics, jam, panels

    var id: Self { self }

    var title: String {
        switch self {
        case .queue: fluent("up_next")
        case .lyrics: fluent("lyrics")
        case .jam: String(localized: "Jam")
        case .panels: fluent("plugins")
        }
    }

    var symbol: String {
        switch self {
        case .queue: "list.bullet"
        case .lyrics: "quote.bubble"
        case .jam: "person.2.wave.2"
        case .panels: "puzzlepiece.extension"
        }
    }
}

/// Window state every page can reach: the sidebar selection, the detail stack, the search field
/// and the inspector.
@MainActor
@Observable
final class Shell {
    static let shared = Shell()

    /// Active tab in the unified Library destination, defaulting to All Songs.
    var libraryTab: LibraryTab = .songs

    private var _section: Destination = .home
    /// Picking a page in the sidebar leaves search, the way Music does.
    var section: Destination? {
        get { _section }
        set {
            guard let newValue else { return }
            let oldValue = _section
            _section = newValue
            if newValue != oldValue { toRoot() }
        }
    }

    /// What the detail stack shows: the search results and what was opened from them while
    /// searching, otherwise the section and the pages pushed on it. Each keeps its own forward
    /// stack, so entering or leaving search preserves browse history.
    var path: [Route] {
        get { searching ? searchPath : browsePath }
        set {
            let current = searching ? searchPath : browsePath
            if newValue == current { return }
            if current.starts(with: newValue) {
                let popped = current.dropFirst(newValue.count).reversed()
                if searching { searchForward.append(contentsOf: popped) }
                else { browseForward.append(contentsOf: popped) }
            } else {
                if searching { searchForward.removeAll() }
                else { browseForward.removeAll() }
            }
            if searching { searchPath = newValue } else { browsePath = newValue }
        }
    }

    private var browsePath: [Route] = []
    private var searchPath: [Route] = []
    private var browseForward: [Route] = []
    private var searchForward: [Route] = []

    var canGoForward: Bool {
        searching ? !searchForward.isEmpty : !browseForward.isEmpty
    }

    func goForward() {
        if searching {
            guard let route = searchForward.popLast() else { return }
            searchPath.append(route)
        } else {
            guard let route = browseForward.popLast() else { return }
            browsePath.append(route)
        }
    }

    var focusSearch = false
    @ObservationIgnored private var lastTrimmedQuery = ""
    var query = "" {
        didSet {
            let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
            let nowSearching = !trimmed.isEmpty
            if trimmed != lastTrimmedQuery {
                lastTrimmedQuery = trimmed
                searchPath = []
                searchForward.removeAll()
            }
            if nowSearching != searching {
                searching = nowSearching
            }
        }
    }
    private(set) var searching = false
    var suggestions: [Kopuz_V1_SearchSuggestion] = []
    var inspector = UserDefaults.standard.bool(forKey: "shell.inspector") {
        didSet { UserDefaults.standard.set(inspector, forKey: "shell.inspector") }
    }
    var pane = UserDefaults.standard.string(forKey: "shell.pane").flatMap(Pane.init) ?? .queue {
        didSet { UserDefaults.standard.set(pane.rawValue, forKey: "shell.pane") }
    }
    /// What Now Playing shows beside the artwork, nil for the artwork alone. Kept apart from the
    /// inspector's pane: each remembers its own choice.
    var nowPlayingSide: Pane? = Shell.storedSide() {
        didSet { UserDefaults.standard.set(nowPlayingSide?.rawValue ?? "none", forKey: "shell.nowPlayingSide") }
    }
    var quickControls = false
    var addingSource = false
    var importingPlaylist = false
    var customizingSidebar = false
    var prompt: Prompt?
    var folderPrompt: FolderPrompt?
    /// The full-window Now Playing view, over everything else.
    var fullPlayer = false
    /// A song whose tags are open for editing.
    var editing: Track?
    /// False while no window of the app can be seen (hidden, minimized or covered), so drifting
    /// washes and playhead clocks stop redrawing.
    private(set) var onScreen = true
    /// The player bar and the inspector can be seen: the window is on screen and Now Playing
    /// does not cover them.
    var barInView: Bool { onScreen && !fullPlayer }

    init() {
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

    private static func storedSide() -> Pane? {
        switch UserDefaults.standard.string(forKey: "shell.nowPlayingSide") {
        case nil: return .lyrics
        case "none": return nil
        case let raw?:
            let parsed = Pane(rawValue: raw) ?? .lyrics
            return parsed == .jam ? .queue : parsed
        }
    }

    /// Select a sidebar destination, landing cleanly on its root and leaving search/player.
    func select(_ destination: Destination) {
        fullPlayer = false
        if section == destination { toRoot() } else { section = destination }
    }

    /// Open the unified Library destination on a specific tab (defaults to All Songs).
    func openLibrary(_ tab: LibraryTab = .songs) {
        libraryTab = tab
        select(.library)
    }

    /// Open the live Jam pane in the inspector.
    func openJam() {
        fullPlayer = false
        pane = .jam
        inspector = true
    }

    private func toRoot() {
        browseForward.removeAll()
        searchForward.removeAll()
        browsePath = []
        searchPath = []
        lastTrimmedQuery = ""
        query = ""
        searching = false
        suggestions = []
    }

    private func updateOnScreen() {
        let visible = !NSApp.isHidden && NSApp.windows.contains {
            $0.isVisible && $0.canBecomeMain && $0.occlusionState.contains(.visible)
        }
        if visible != onScreen { onScreen = visible }
    }

    /// Push `route`, closing Now Playing first so the page it opens is not hidden under it.
    func open(_ route: Route) {
        fullPlayer = false
        if let last = path.last, last.isSameDestination(as: route) { return }
        path.append(route)
    }

    /// Push `route` from a deep link or sidebar pin, exiting active search cleanly without
    /// polluting forward history.
    func openFromLink(_ route: Route) {
        fullPlayer = false
        if searching {
            lastTrimmedQuery = ""
            query = ""
            searchPath = []
            searchForward.removeAll()
            searching = false
            suggestions = []
        }
        if let last = browsePath.last, last.isSameDestination(as: route) { return }
        browseForward.removeAll()
        browsePath.append(route)
    }

    /// Open or focus search from a deep link without dumping old search routes into forward history.
    func searchFromLink(_ text: String) {
        fullPlayer = false
        searchPath = []
        searchForward.removeAll()
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        lastTrimmedQuery = trimmed
        query = text
        searching = !trimmed.isEmpty
        if trimmed.isEmpty {
            browsePath = []
            browseForward.removeAll()
            focusSearch.toggle()
        }
    }

    /// Remove every matching route from both stacks and forward histories without pushing it to Forward.
    func leave(where predicate: (Route) -> Bool) {
        browsePath.removeAll(where: predicate)
        searchPath.removeAll(where: predicate)
        browseForward.removeAll(where: predicate)
        searchForward.removeAll(where: predicate)
    }

    /// Take a page off every stack and forward history once what it showed is deleted.
    func leave(_ route: Route) {
        leave { $0 == route }
    }

    func leaveAlbum(id: String) {
        leave {
            if case .album(let shown, _) = $0 { return shown == id }
            return false
        }
    }

    func leavePlaylist(id: String) {
        if section == .playlist(id) { openLibrary(.playlists) }
        leave { $0 == .playlist(id) }
    }

    func leavePlaylistFolder(id: String) {
        if section == .playlistFolder(id) { openLibrary(.playlists) }
        leave { $0 == .playlistFolder(id) }
    }

    func show(_ pane: Pane) {
        if fullPlayer {
            nowPlayingSide = nowPlayingSide == pane ? nil : pane
        } else if inspector && self.pane == pane {
            inspector = false
        } else {
            self.pane = pane
            inspector = true
        }
    }

    func validatePanels(available: Bool) {
        guard !available else { return }
        if pane == .panels { pane = .queue }
        if nowPlayingSide == .panels { nowPlayingSide = .lyrics }
    }

    func validateJam(available: Bool) {
        guard !available else { return }
        if pane == .jam { pane = .queue }
        if nowPlayingSide == .jam { nowPlayingSide = .queue }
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
        let keyed = track.credits.filter { !$0.key.isEmpty }
        let credit = keyed.first { $0.name.trimmingCharacters(in: .whitespaces) == billed } ?? keyed.first
        if let credit {
            open(.artist(key: credit.key, name: credit.name))
        }
    }
}
