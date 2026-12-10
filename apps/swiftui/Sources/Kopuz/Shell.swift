import KopuzProto
import SwiftUI

enum Destination: Hashable {
    /// `library` is the Songs page.
    case home, artists, albums, library, favorites, playlists, discover, radio, genres, stats, downloads, folders
    case playlist(String)

    var title: LocalizedStringKey {
        switch self {
        case .home: "Home"
        case .artists: "Artists"
        case .albums: "Albums"
        case .library: "Songs"
        case .favorites: "Favorites"
        case .playlists: "All Playlists"
        case .discover: "Discover"
        case .radio: "Radio"
        case .genres: "Genres"
        case .stats: "Listening"
        case .downloads: "Downloads"
        case .folders: "Folders"
        case .playlist: "Playlist"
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
            if section != oldValue {
                path = []
                query = ""
            }
        }
    }
    var path: [Route] = []
    var query = ""
    var suggestions: [Kopuz_V1_SearchSuggestion] = []
    var inspector = false
    var pane: Pane = .queue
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
            if item.hasTrack { Daemon.shared.play(tracks: [item.track]) }
        default:
            open(.catalog(kind: item.kind, id: item.id, title: item.title))
        }
    }

    func openArtist(of track: Track) {
        if let credit = track.credits.first(where: { !$0.key.isEmpty }) {
            open(.artist(key: credit.key, name: credit.name))
        }
    }
}
