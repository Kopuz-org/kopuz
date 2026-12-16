import KopuzProto
import SwiftUI

/// Every song, in a table sorted by its column headers.
struct SongsPage: View {
    var body: some View {
        VStack(spacing: 0) {
            PageHeader("Songs")
            SongsTable()
        }
        .navigationTitle("Songs")
    }
}

/// Keep one page of rows. Playback uses the same daemon ordering across page boundaries.
struct SongsTable: View {
    private var daemon: Daemon { .shared }
    private static let pageSize: UInt32 = 200
    @State private var page: Kopuz_V1_TrackPage?
    @State private var offset: UInt32 = 0
    @State private var error: String?
    @State private var selection: Set<String> = []
    private struct Song: Identifiable {
        let track: Track
        let plays: UInt64
        let rating: UInt32
        var id: String { track.key }
        var title: String { track.title }
        var album: String { track.album }
        var artist: String { track.artist }
        var durationMs: UInt64 { UInt64(track.durationMs) }
    }

    @State private var stats = Kopuz_V1_Stats()
    @State private var order = [KeyPathComparator(\Song.album)]
    @State private var ratingIndex: RatingIndex?

    private var ratingOrder: SortOrder? {
        order.first?.keyPath == \Song.rating ? order.first?.order : nil
    }

    private var filter: Kopuz_V1_TrackFilter {
        .with { filter in
            guard let first = order.first else { return }
            let descending = first.order == .reverse
            if first.keyPath == \Song.plays {
                filter.sort = .playCount
                filter.reverse = !descending
            } else if first.keyPath == \Song.durationMs {
                filter.sort = .fields
                filter.sortFields = [.with { $0.field = .duration; $0.descending = descending }]
            } else {
                filter.sort = first.keyPath == \Song.title ? .title : first.keyPath == \Song.artist ? .artist : .album
                filter.reverse = descending
            }
        }
    }

    private var target: PlayTarget {
        ratingOrder == nil ? .library(filter) : .songs("library-ratings")
    }

    private var context: Kopuz_V1_QueueContext {
        .with {
            if ratingOrder != nil, let ratingIndex { $0.tracks.keys = ratingIndex.keys }
            else { $0.filter = filter }
        }
    }

    private func playRow(_ index: Int) {
        guard let page, page.items.indices.contains(index) else { return }
        Playback.shared.play(.track(page.items[index].key), context, at: Int(page.offset) + index)
    }

    private struct Request: Equatable {
        let filter: Kopuz_V1_TrackFilter
        let offset: UInt32
        let generation: Int
        let recents: Int
        let ratingOrder: SortOrder?
    }

    // Ratings are only available from Stats. Build a key index on demand for this
    // column, discarding each batch of rows before reading the next one.
    private struct RatingIndex {
        let generation: Int
        let recents: Int
        let order: SortOrder
        let keys: [String]

        nonisolated init(api: KopuzClient, request: Request, order: SortOrder) async throws {
            generation = request.generation
            recents = request.recents
            self.order = order
            let ratings = try await api.getStats(.init()).ratings
            var groups: [UInt32: [String]] = [:]
            var offset: UInt32 = 0
            while true {
                try Task.checkCancellation()
                let page = try await api.getTracks(.with {
                    $0.filter.sort = .title
                    $0.page.offset = offset
                    $0.page.limit = 500
                })
                for track in page.items {
                    groups[ratings[track.key] ?? 0, default: []].append(track.key)
                }
                offset += UInt32(page.items.count)
                if page.items.isEmpty || offset >= page.total { break }
            }
            keys = groups.keys.sorted { order == .forward ? $0 < $1 : $0 > $1 }.flatMap { groups[$0] ?? [] }
        }
    }

    private func ratedPage(_ request: Request, order: SortOrder, api: KopuzClient) async throws -> Kopuz_V1_TrackPage {
        let index: RatingIndex
        if let ratingIndex, ratingIndex.generation == request.generation,
           ratingIndex.recents == request.recents, ratingIndex.order == order {
            index = ratingIndex
        } else {
            index = try await RatingIndex(api: api, request: request, order: order)
            try Task.checkCancellation()
            ratingIndex = index
        }
        let keys = index.keys.dropFirst(Int(request.offset)).prefix(Int(Self.pageSize))
        let result = try await api.getTracksByKeys(.with { $0.keys = Array(keys) })
        let rows = Dictionary(result.items.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        return .with {
            $0.offset = request.offset
            $0.total = UInt32(index.keys.count)
            $0.items = keys.compactMap { rows[$0] }
        }
    }

    var body: some View {
        // Read here and captured by the cells: see FavoriteButton.
        let playing = daemon.track?.key
        let starting = Playback.shared.startingTrack
        let favorites = daemon.favorites
        let request = Request(filter: filter, offset: offset, generation: daemon.generation(.tracks),
                              recents: ratingOrder != nil || filter.sort == .playCount ? daemon.generation(.recents) : 0,
                              ratingOrder: ratingOrder)
        Loadable(value: page?.items, error: error, isEmpty: \.isEmpty, empty: ("No Songs", "music.note")) { items in
            let rows = items.map { Song(track: $0, plays: stats.listenCounts[$0.key] ?? 0, rating: stats.ratings[$0.key] ?? 0) }
            Table(of: Song.self, selection: $selection, sortOrder: $order) {
                TableColumn("Title", value: \.title) { song in
                    let track = song.track
                    HStack(spacing: 10) {
                        Artwork(ref: track.hasArtwork ? track.artwork : nil)
                            .overlay {
                                if starting == track.key {
                                    Color.black.opacity(0.35)
                                    PlayGlyph(state: .loading)
                                        .font(.system(size: 11, weight: .semibold))
                                        .foregroundStyle(.white)
                                }
                            }
                            .cover(28, radius: 4)
                        Text(track.title)
                            .lineLimit(1)
                            .foregroundStyle(playing == track.key ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                    }
                }
                .width(min: 96, ideal: 300)
                TableColumn("Artist", value: \.artist)
                    .width(min: 60, ideal: 180)
                TableColumn("Album", value: \.album)
                    .width(min: 60, ideal: 200)
                TableColumn("Plays", value: \.plays) { song in
                    Text(song.plays.formatted()).monospacedDigit()
                }.width(min: 44, ideal: 54)
                TableColumn("Rating", value: \.rating) { song in
                    if song.rating > 0 {
                        Label(String(song.rating), systemImage: "star.fill").monospacedDigit()
                    }
                }.width(min: 50, ideal: 62)
                TableColumn("") { song in
                    let track = song.track
                    FavoriteButton(key: track.key, favorite: favorites.contains(track.key))
                        .opacity(favorites.contains(track.key) ? 1 : 0.3)
                }
                .width(24)
                TableColumn("Time", value: \.durationMs) { song in
                    Text(song.track.durationText)
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
                .width(44)
            } rows: {
                ForEach(rows) { track in
                    TableRow(track).draggable(SongDragPayload(keys: [track.id]))
                }
            }
            .contextMenu(forSelectionType: String.self) { keys in
                if keys.count == 1, let key = keys.first, let index = rows.firstIndex(where: { $0.id == key }) {
                    TrackMenu(track: rows[index].track, play: { playRow(index) }, edits: RowEdits(delete: true))
                } else if keys.count > 1 {
                    let picked = rows.filter { keys.contains($0.id) }.map(\.track)
                    TrackMenu(tracks: picked, play: {
                        Playback.shared.play(.songs("library-selection"), tracks: picked)
                    }, edits: RowEdits(delete: true))
                }
            } primaryAction: { keys in
                if let key = keys.first, let index = rows.firstIndex(where: { $0.id == key }) {
                    playRow(index)
                }
            }
            .alternatingRowBackgrounds()
            .scrollContentBackground(.hidden)
        }
        .onChange(of: order) { offset = 0 }
        .safeAreaInset(edge: .top, spacing: 0) {
            if let page, !page.items.isEmpty {
                HStack {
                    Text(counted(page.total, "song")).foregroundStyle(.secondary)
                    if page.total > Self.pageSize {
                        let end = page.offset + UInt32(page.items.count)
                        Button("Previous Page", systemImage: "chevron.left") {
                            offset = page.offset - min(Self.pageSize, page.offset)
                        }.labelStyle(.iconOnly).disabled(page.offset == 0)
                        Text("\(page.offset + 1)–\(end)").monospacedDigit()
                        Button("Next Page", systemImage: "chevron.right") {
                            offset = end
                        }.labelStyle(.iconOnly).disabled(end >= page.total)
                    }
                    Spacer()
                    PlayButtons(
                        target: target,
                        play: { Playback.shared.play(target, context) },
                        shuffle: { Playback.shared.play(target, context, shuffle: true) }
                    )
                }
                .padding(.horizontal, 28)
                .padding(.vertical, 8)
            }
        }
        .task(id: [daemon.generation(.tracks), daemon.generation(.recents)]) {
            guard let api = daemon.api else { return }
            let updated = try? await api.getStats(.init())
            guard !Task.isCancelled else { return }
            stats = updated ?? .init()
        }
        .task(id: request) {
            guard let api = daemon.api else { return }
            selection = []
            page = nil
            error = nil
            do {
                let answer: Kopuz_V1_TrackPage
                if let order = request.ratingOrder {
                    answer = try await ratedPage(request, order: order, api: api)
                } else {
                    ratingIndex = nil
                    answer = try await api.getTracks(.with {
                        $0.filter = request.filter
                        $0.page.offset = request.offset
                        $0.page.limit = Self.pageSize
                    })
                }
                guard !Task.isCancelled else { return }
                if request.offset > 0, request.offset >= answer.total {
                    offset = answer.total == 0 ? 0 : (answer.total - 1) / Self.pageSize * Self.pageSize
                } else {
                    page = answer
                }
            } catch {
                if !Task.isCancelled { self.error = Daemon.describe(error) }
            }
        }
    }
}

extension Track: Identifiable {
    public var id: String { key }
}

struct FavoritesPage: View {
    private var daemon: Daemon { .shared }
    @State private var tracks: [Track]?
    @State private var error: String?
    private static let list = PlayTarget.songs("favorites")

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                PageHeader(title: "Favorites") {
                    if let tracks, !tracks.isEmpty {
                        PlayButtons(
                            target: Self.list,
                            play: { Playback.shared.play(Self.list, tracks: tracks) },
                            shuffle: { Playback.shared.play(Self.list, tracks: tracks, shuffle: true) }
                        )
                    }
                }
                Loadable(value: tracks, error: error, isEmpty: \.isEmpty, empty: ("No Favorites", "heart")) { tracks in
                    TrackRows(tracks: tracks, separators: true) { Playback.shared.play(row: $0, of: tracks, in: Self.list) }
                        .padding(.horizontal, 18)
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle("Favorites")
        .task(id: daemon.generation(.favorites)) {
            guard let api = daemon.api else { return }
            do {
                tracks = try await readAll { page in
                    let answer = try await api.getTracks(.with {
                        $0.filter.favorite = true
                        $0.page = page
                    })
                    return (answer.items, answer.total)
                }
                error = nil
            } catch {
                if tracks == nil { self.error = String(describing: error) }
            }
        }
    }
}

/// Play and Shuffle for a page's action row. Play becomes Pause while `target` plays, resumes it
/// while it is paused, and both show a spinner from the click until the music starts.
struct PlayButtons: View {
    let target: PlayTarget
    var play: () -> Void
    var shuffle: () -> Void
    private var playback: Playback { .shared }

    var body: some View {
        // Icons alone when the labels do not fit, so the pair never holds a narrow column (the
        // inspector open on a small window) wider than the window.
        ViewThatFits(in: .horizontal) {
            buttons(labelled: true)
            buttons(labelled: false)
        }
    }

    private func buttons(labelled: Bool) -> some View {
        let state = playback.state(of: target)
        let shuffling = playback.state(of: target, shuffle: true) == .loading
        return HStack(spacing: ActionButtonStyle.spacing) {
            Button {
                playback.press(target, start: play)
            } label: {
                if labelled { PlayLabel(state: state) } else { PlayGlyph(state: state) }
            }
            .buttonStyle(ActionButtonStyle(prominent: true, circle: !labelled))
            .help(state.help)
            .accessibilityLabel(state.help)
            Button(action: shuffle) {
                if labelled {
                    Label {
                        Text("Shuffle")
                    } icon: {
                        if shuffling { PlayGlyph(state: .loading) } else { Image(systemName: "shuffle") }
                    }
                } else if shuffling {
                    PlayGlyph(state: .loading)
                } else {
                    Image(systemName: "shuffle")
                }
            }
            .buttonStyle(ActionButtonStyle(circle: !labelled))
            .help("Shuffle")
            .accessibilityLabel("Shuffle")
        }
    }
}
