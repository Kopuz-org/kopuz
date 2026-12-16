import KopuzProto
import SwiftUI

enum Destination: Hashable {
    /// `library` is the Songs page.
    case home, artists, albums, library, favorites, playlists, discover, radio, genres, stats, downloads, folders
    case playlist(String)

    var title: LocalizedStringKey {
        switch self {
        case .home: LocalizedStringKey(fluent("home"))
        case .artists: LocalizedStringKey(fluent("artists"))
        case .albums: LocalizedStringKey(fluent("albums"))
        case .library: LocalizedStringKey(fluent("search_filter_songs"))
        case .favorites: LocalizedStringKey(fluent("favorites"))
        case .playlists: LocalizedStringKey(fluent("playlists"))
        case .discover: LocalizedStringKey(fluent("discover"))
        case .radio: LocalizedStringKey(fluent("radio"))
        case .genres: "Genres"
        case .stats: "Listening"
        case .downloads: LocalizedStringKey(fluent("downloads"))
        case .folders: "Folders"
        case .playlist: LocalizedStringKey(fluent("pinned_playlist"))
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

enum Pane: String, CaseIterable, Identifiable {
    case queue, lyrics, panels

    var id: Self { self }

    var title: LocalizedStringKey {
        switch self {
        case .queue: "Up Next"
        case .lyrics: "Lyrics"
        case .panels: "Plugins"
        }
    }

    var symbol: String {
        switch self {
        case .queue: "list.bullet"
        case .lyrics: "quote.bubble"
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

    /// Picking a page in the sidebar leaves search, the way Music does.
    var section: Destination? = .home {
        didSet {
            if section != oldValue { toRoot() }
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
                forward.append(contentsOf: path.dropFirst(newValue.count).reversed())
            } else {
                forward.removeAll()
            }
            if searching { searchPath = newValue } else { browsePath = newValue }
        }
    }
    private var forward: [Route] = []
    var canGoForward: Bool { !forward.isEmpty }

    func goForward() {
        guard let route = forward.popLast() else { return }
        if searching { searchPath.append(route) } else { browsePath.append(route) }
    }

    private var browsePath: [Route] = []
    private var searchPath: [Route] = []
    var focusSearch = false
    var focusFilter = false

    func libraryShortcut(_ event: NSEvent) -> Bool {
        let sections: [Destination] = [.playlists, .library, .albums, .artists]
        guard let section, let window = event.window, window.attachedSheet == nil,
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
            if searching != self.searching {
                searchPath = []
                forward.removeAll()
                self.searching = searching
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
    var importingPlaylist = false
    var prompt: Prompt?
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
        case nil: .lyrics
        case "none": nil
        case let raw?: Pane(rawValue: raw) ?? .lyrics
        }
    }

    /// A click on a sidebar row, also on the one already selected: always lands on that
    /// destination's root, leaving search and any pushed page.
    func select(_ destination: Destination) {
        fullPlayer = false
        if section == destination { toRoot() } else { section = destination }
    }

    private func toRoot() {
        forward.removeAll()
        browsePath = []
        searchPath = []
        query = ""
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
