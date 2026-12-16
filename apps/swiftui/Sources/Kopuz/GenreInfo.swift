import KopuzProto
import SwiftUI

struct GenreInfo: Identifiable {
    let id: String
    var artwork: Kopuz_V1_ArtworkRef?

    static func names(in field: String) -> [String] {
        field.split { "/;,".contains($0) }
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
    }

    static func index(_ albums: [Album]) -> [Self] {
        var items: [String: Self] = [:]
        for album in albums {
            for name in names(in: album.genre) where items[name]?.artwork == nil {
                items[name] = Self(id: name, artwork: album.hasArtwork ? album.artwork : nil)
            }
        }
        return items.values.sorted { $0.id.localizedStandardCompare($1.id) == .orderedAscending }
    }

    @MainActor static func read(_ api: KopuzClient) async throws -> [Self] {
        let albums: [Album] = try await readAll { page in
            try Task.checkCancellation()
            let answer = try await api.getAlbums(.with { $0.page = page })
            return (answer.albums, answer.total)
        }
        return index(albums)
    }

    @MainActor static func songs(_ name: String, api: KopuzClient) async throws -> [Track] {
        let fields = try await api.getGenres(.init()).genres
        var tracks: [Track] = []
        for field in fields where names(in: field).contains(name) {
            tracks += try await readAll { page in
                try Task.checkCancellation()
                let result = try await api.getGenreTracks(.with { $0.genre = field; $0.page = page })
                return (result.items, result.total)
            }
        }
        return tracks
    }
}

struct GenreOrder {
    enum Column: String, CaseIterable {
        case title = "Song", artist = "Artist", album = "Album", time = "Time"

        var displayName: String {
            switch self {
            case .title: fluent("track_version_song")
            case .artist: fluent("artist")
            case .album: fluent("album")
            case .time: fluent("time")
            }
        }
    }
    private(set) var column: Column?
    private(set) var descending = false

    mutating func cycle(_ next: Column) {
        if column != next { column = next; descending = false }
        else if !descending { descending = true }
        else { column = nil; descending = false }
    }

    func apply(_ tracks: [Track]) -> [Track] {
        guard let column else { return tracks }
        return tracks.sorted { first, second in
            let (a, b) = descending ? (second, first) : (first, second)
            switch column {
            case .time: return a.durationMs < b.durationMs
            case .title: return a.title.localizedStandardCompare(b.title) == .orderedAscending
            case .artist: return a.artist.localizedStandardCompare(b.artist) == .orderedAscending
            case .album: return a.album.localizedStandardCompare(b.album) == .orderedAscending
            }
        }
    }
}
