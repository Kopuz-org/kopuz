import KopuzProto
import SwiftUI

enum Destination: Hashable {
    case home, library, favorites, playlists
    case playlist(String)

    var title: LocalizedStringKey {
        switch self {
        case .home: "Home"
        case .library: "Library"
        case .favorites: "Favorites"
        case .playlists: "Playlists"
        case .playlist: "Playlist"
        }
    }

    var symbol: String {
        switch self {
        case .home: "house"
        case .library: "books.vertical"
        case .favorites: "heart"
        case .playlists: "music.note.list"
        case .playlist: "music.note.list"
        }
    }
}

enum Route: Hashable {
    case album(id: String, title: String)
    case artist(key: String, name: String)
    case playlist(String)
}

enum Pane: String, CaseIterable, Identifiable {
    case queue, lyrics

    var id: Self { self }

    var title: LocalizedStringKey {
        switch self {
        case .queue: "Up Next"
        case .lyrics: "Lyrics"
        }
    }

    var symbol: String {
        switch self {
        case .queue: "list.bullet"
        case .lyrics: "quote.bubble"
        }
    }
}

/// Window state every page can reach: the sidebar selection, the detail stack, the search field
/// and the inspector.
@MainActor
@Observable
final class Shell {
    static let shared = Shell()

    var section: Destination? = .home {
        didSet { if section != oldValue { path = [] } }
    }
    var path: [Route] = []
    var query = ""
    var inspector = false
    var pane: Pane = .queue

    func open(_ route: Route) {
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

    func openArtist(of track: Track) {
        if let credit = track.credits.first(where: { !$0.key.isEmpty }) {
            open(.artist(key: credit.key, name: credit.name))
        }
    }
}
