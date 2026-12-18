import KopuzProto
import SwiftUI

enum SongField: String, CaseIterable {
    case liked = "Order Liked", added = "Date Added", title = "Title", artist = "Artist", album = "Album"
    case genre = "Genre", plays = "Plays", rating = "Rating", duration = "Time"
    case format = "Format", sampleRate = "Sample Rate", depth = "Bit Depth", bitrate = "Bitrate", year = "Year"

    var displayName: String {
        switch self {
        case .liked: fluent("mac_order_liked")
        case .added: Strings.label("sort_field_date_added", "Date Added")
        case .title: fluent("title")
        case .artist: fluent("artist")
        case .album: fluent("album")
        case .genre: fluent("genre")
        case .plays: fluent("plays")
        case .rating: fluent("library_column_rating")
        case .duration: fluent("time")
        case .format: fluent("library_column_format")
        case .sampleRate: Strings.label("sample_rate", "Sample Rate")
        case .depth: Strings.label("bit_depth", "Bit Depth")
        case .bitrate: fluent("bitrate")
        case .year: fluent("listening_year")
        }
    }

    var serverField: Kopuz_V1_TrackSortField? {
        switch self {
        case .title: .title
        case .artist: .artist
        case .album: .album
        case .duration: .duration
        case .added: .dateAdded
        default: nil
        }
    }

    var clientSort: Bool {
        serverField == nil && self != .plays && self != .liked
    }

    static let optionalColumns: [Self] = [.artist, .album, .genre, .plays, .rating, .format, .sampleRate, .depth, .bitrate, .duration]

    func visible(activity: Bool) -> Bool {
        self == .artist || self == .album || self == .duration || (activity && (self == .plays || self == .genre))
    }

    /// Column IDs in the order the table declares them: title, the optional ones, the heart.
    static let columnIDs = ["title"] + optionalColumns.map(\.rawValue) + ["favorite"]

    /// The optional columns a table `width` wide leaves out, the first of GPUI's shed order going
    /// first, so the rest keep a readable width instead of the table scrolling sideways.
    static func shed(_ shown: [Self], width: CGFloat) -> Set<Self> {
        let order: [Self] = [.genre, .format, .sampleRate, .depth, .bitrate, .plays, .rating, .album, .artist]
        func floor(_ field: Self) -> CGFloat { field == .artist || field == .album ? 150 : field == .genre ? 120 : 70 }
        var kept = shown
        var dropped = Set<Self>()
        for field in order {
            // Title and its lead cell, the heart, and a gap per column.
            let needed = 200 + 24 + kept.reduce(0) { $0 + floor($1) } + CGFloat(kept.count + 2) * 12
            if needed <= width { break }
            if let index = kept.firstIndex(of: field) {
                kept.remove(at: index)
                dropped.insert(field)
            }
        }
        return dropped
    }
}

/// AppKit writes the current widths back through columnCustomization as the table
/// resizes. Only visibility changes affect the query and its cell closures.
@MainActor @Observable
final class SongColumns {
    typealias Value = TableColumnCustomization<LibrarySong>
    @ObservationIgnored private var current: Value
    @ObservationIgnored private var save: Task<Void, Never>?
    private let key: String

    init(_ key: String) {
        self.key = key
        current = UserDefaults.standard.data(forKey: key)
            .flatMap { try? JSONDecoder().decode(Value.self, from: $0) } ?? Value()
    }

    var value: Value {
        get {
            access(keyPath: \.value)
            return current
        }
        set { update(newValue, fromTable: false) }
    }

    var binding: Binding<Value> {
        Binding(get: { self.value }, set: { self.update($0, fromTable: true) })
    }

    private func update(_ next: Value, fromTable: Bool) {
        guard current != next else { return }
        let visible = SongField.optionalColumns.contains {
            current[visibility: $0.rawValue] != next[visibility: $0.rawValue]
        }
        if !fromTable || visible {
            withMutation(keyPath: \.value) { current = next }
        } else {
            current = next
        }
        save?.cancel()
        save = Task { [key] in
            if fromTable && !visible {
                do { try await Task.sleep(for: .milliseconds(200)) } catch { return }
            }
            guard !Task.isCancelled, let data = try? JSONEncoder().encode(next) else { return }
            UserDefaults.standard.set(data, forKey: key)
        }
    }

    // TableColumnCustomization keeps the order a header drag leaves but has no API to read or
    // set it. Its Codable form carries it as `columnOrder`, a list of explicit column IDs.
    func order(_ standard: [String]) -> [String] {
        access(keyPath: \.value)
        guard let data = try? JSONEncoder().encode(current),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let ids = Self.columnOrder(object) else { return standard }
        return ids.filter(standard.contains) + standard.filter { !ids.contains($0) }
    }

    private static func columnOrder(_ object: [String: Any]) -> [String]? {
        guard let saved = object["columnOrder"] as? [[String: Any]] else { return nil }
        return saved.compactMap { (($0["base"] as? [String: Any])?["explicit"] as? [String: Any])?["_0"] as? String }
    }

    private static func withColumnOrder(_ ids: [String], _ value: Value) -> Value? {
        guard let data = try? JSONEncoder().encode(value),
              var object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return nil }
        object["columnOrder"] = ids.map { ["base": ["explicit": ["_0": $0]]] }
        guard let encoded = try? JSONSerialization.data(withJSONObject: object) else { return nil }
        return try? JSONDecoder().decode(Value.self, from: encoded)
    }

    /// Whether this system's TableColumnCustomization still reads and writes its column order in
    /// the form `order` and `move` rely on. Move Column Left and Right hide when it does not.
    static let reorders: Bool = {
        let probe = ["title", "artist"]
        guard let value = withColumnOrder(probe, Value()),
              let data = try? JSONEncoder().encode(value),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return false }
        return columnOrder(object) == probe
    }()

    /// Put `id` on the other side of its neighbour among the `shown` columns, as GPUI's
    /// Move Column Left and Right do.
    func move(_ id: String, left: Bool, shown: [String], standard: [String]) {
        var all = order(standard)
        let visible = all.filter(shown.contains)
        guard let at = visible.firstIndex(of: id) else { return }
        let side = left ? at - 1 : at + 1
        guard visible.indices.contains(side) else { return }
        all.removeAll { $0 == id }
        guard let neighbour = all.firstIndex(of: visible[side]) else { return }
        all.insert(id, at: left ? neighbour : neighbour + 1)
        guard let next = Self.withColumnOrder(all, current) else { return }
        value = next
    }
}


struct LibrarySong: Identifiable {
    var id: Int
    let track: Track
    var plays: UInt64 = 0
    var rating: UInt32 = 0
    var genre = ""
    var year: UInt32 = 0

    func group(_ field: SongField) -> String {
        let label = switch field {
        case .artist: track.artist
        case .year: year == 0 ? "" : String(year)
        default: track.album
        }
        return label.isEmpty ? fluent("unknown_genre") : label
    }
}

struct SongOrder: SortComparator {
    var field: SongField
    var order: SortOrder = .forward

    func compare(_ lhs: LibrarySong, _ rhs: LibrarySong) -> ComparisonResult {
        func compare<Value: Comparable>(_ a: Value, _ b: Value) -> ComparisonResult {
            if a == b { return .orderedSame }
            return (a < b) == (order == .forward) ? .orderedAscending : .orderedDescending
        }
        switch field {
        case .title: return compare(lhs.track.title, rhs.track.title)
        case .artist: return compare(lhs.track.artist, rhs.track.artist)
        case .album: return compare(lhs.track.album, rhs.track.album)
        case .duration: return compare(lhs.track.durationMs, rhs.track.durationMs)
        case .genre: return compare(lhs.genre, rhs.genre)
        case .year: return compare(lhs.year, rhs.year)
        case .rating: return compare(lhs.rating, rhs.rating)
        case .plays: return compare(lhs.plays, rhs.plays)
        case .format: return compare(lhs.track.format, rhs.track.format)
        case .sampleRate: return compare(lhs.track.khz, rhs.track.khz)
        case .depth: return compare(lhs.track.bitDepth, rhs.track.bitDepth)
        case .bitrate: return compare(lhs.track.bitrate, rhs.track.bitrate)
        case .liked, .added: return compare(lhs.id, rhs.id)
        }
    }

    func query(_ filter: LibraryFilter, favorites: Bool) -> Kopuz_V1_TrackFilter {
        var result = filter.tracks
        if favorites { result.favorite = true }
        if field == .plays {
            result.sort = .playCount
            result.reverse = order == .forward
        } else if let serverField = field.serverField {
            result.sort = .fields
            result.sortFields = [.with { $0.field = serverField; $0.descending = order == .reverse }]
        }
        return result
    }
}

struct SongRequest: Equatable {
    let source: String?
    let filter: Kopuz_V1_TrackFilter
    let sort: SongOrder
    let grouping: SongField?
    let genres: Bool
    let generation: Int
    let recents: Int
    let favorites: Int
    let retry: Int

    var whole: Bool { sort.field.clientSort || grouping != nil }

    nonisolated func page(_ api: KopuzClient, offset: Int, stats: Kopuz_V1_Stats) async throws -> (rows: [LibrarySong], total: Int) {
        var rows: [LibrarySong] = []
        var total = 0
        repeat {
            try Task.checkCancellation()
            let start = offset + rows.count
            let read = try await api.getTracks(.with {
                $0.filter = filter
                $0.page.offset = UInt32(start)
                $0.page.limit = whole ? 500 : UInt32(SongWindow.size)
            })
            total = Int(read.total)
            if read.items.isEmpty { break }
            var meta: [String: Album] = [:]
            if genres || grouping == .year || sort.field == .year || sort.field == .genre {
                let ids = Set(read.items.lazy.map(\.albumID).filter { !$0.isEmpty })
                if !ids.isEmpty {
                    let result = try await api.getAlbums(.with {
                        $0.query.ids.ids = Array(ids)
                        $0.page.limit = UInt32(ids.count)
                    })
                    for album in result.albums { meta[album.id] = album }
                }
            }
            for track in read.items {
                rows.append(LibrarySong(id: offset + rows.count, track: track, plays: stats.listenCounts[track.uid] ?? 0,
                                        rating: stats.ratings[track.key] ?? 0, genre: meta[track.albumID]?.genre ?? "",
                                        year: meta[track.albumID]?.year ?? 0))
            }
        } while whole && rows.count < total
        if sort.field.clientSort {
            rows.sort(using: sort)
            for index in rows.indices { rows[index].id = index }
        }
        return (rows, whole ? rows.count : total)
    }
}

struct SongWindow {
    static let size = 200
    let request: SongRequest
    let total: Int
    let stats: Kopuz_V1_Stats
    var pages: [Int: [LibrarySong]]
    var groups: [Group] = []
    var keys: [String]?

    struct Group: Identifiable {
        let title: String
        var rows: Range<Int>
        var id: Int { rows.lowerBound }
    }

    init(request: SongRequest, total: Int, stats: Kopuz_V1_Stats, rows: [LibrarySong]) {
        self.request = request
        self.total = total
        self.stats = stats
        pages = [0: rows]
        if request.whole { keys = rows.map(\.track.key) }
        if let field = request.grouping {
            for row in rows {
                let title = row.group(field)
                if let last = groups.last, last.title == title {
                    groups[groups.count - 1].rows = last.id..<(row.id + 1)
                } else {
                    groups.append(Group(title: title, rows: row.id..<(row.id + 1)))
                }
            }
        }
    }

    /// Select All represents the current filter, even when the visible rows are already cached.
    @MainActor func resolve(_ indexes: Set<Int>, kept: Set<String>, api: KopuzClient) async throws -> [Track] {
        if total > 0, indexes.count == total, kept.isEmpty {
            if request.whole {
                return try await request.page(api, offset: 0, stats: stats).rows.map(\.track)
            }
            return try await readAll { page in
                try Task.checkCancellation()
                let result = try await api.getTracks(.with { $0.filter = request.filter; $0.page = page })
                return (result.items, result.total)
            }
        }
        var held: [Track] = []
        if !kept.isEmpty {
            held = try await api.getTracksByKeys(.with { $0.keys = Array(kept) }).items
        }
        let sorted = indexes.sorted()
        let rows = sorted.compactMap { self[$0]?.track }
        if rows.count == indexes.count { return rows + held }
        var result: [Track] = []
        for page in Set(indexes.map { $0 / SongWindow.size }).sorted() {
            try Task.checkCancellation()
            let offset = page * SongWindow.size
            let batch: [LibrarySong]
            if let loaded = pages[page] { batch = loaded }
            else { batch = try await request.page(api, offset: offset, stats: stats).rows }
            result += batch.filter { indexes.contains($0.id) }.map(\.track)
        }
        guard result.count == indexes.count else { throw URLError(.resourceUnavailable) }
        return result + held
    }

    /// Every row of the listing is loaded.
    var complete: Bool { request.whole || pages.values.reduce(0) { $0 + $1.count } >= total }

    /// After a refetch of the same listing: the rows that stay picked, and the picked songs this
    /// listing has not loaded yet. Select-all stays select-all; a song is dropped only once every
    /// row is loaded and it is not among them.
    func carry(_ selection: Set<Int>, kept: Set<String>, from old: SongWindow) -> (rows: Set<Int>, kept: Set<String>) {
        if kept.isEmpty, !selection.isEmpty, selection.count == old.total { return (Set(0..<total), []) }
        let keys = Set(selection.compactMap { old[$0]?.track.key }).union(kept)
        return adopt(Array(pages.values.joined()), kept: keys)
    }

    /// Rows just loaded: the kept songs among them become picked rows.
    func adopt(_ rows: [LibrarySong], kept: Set<String>) -> (rows: Set<Int>, kept: Set<String>) {
        let found = rows.filter { kept.contains($0.track.key) }
        return (Set(found.map(\.id)), complete ? [] : kept.subtracting(found.map(\.track.key)))
    }

    subscript(_ index: Int) -> LibrarySong? {
        let page = request.whole ? 0 : index / Self.size
        let slot = index - page * Self.size
        guard let rows = pages[page], rows.indices.contains(slot) else { return nil }
        return rows[slot]
    }
}
