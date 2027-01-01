import AppKit
import KopuzProto
import SwiftUI

/// Column and tile widths worked out from the page's, so tiles don't have to measure themselves.
enum GridMetrics {
    struct Layout {
        let columns: [GridItem]
        let tileWidth: CGFloat
        let count: Int
        let spacing: CGFloat

        var totalWidth: CGFloat {
            CGFloat(count) * tileWidth + CGFloat(Swift.max(0, count - 1)) * spacing
        }
    }

    static func layout(
        in containerWidth: CGFloat,
        min: CGFloat = 150,
        max: CGFloat = 210,
        spacing: CGFloat = 18,
        margin: CGFloat = 28
    ) -> Layout {
        let available = Swift.max(min, containerWidth - margin * 2)
        let count = Swift.max(1, Int((available + spacing) / (min + spacing)))
        let exact = (available - CGFloat(count - 1) * spacing) / CGFloat(count)
        let width = Swift.max(min, Swift.min(max, floor(exact)))
        let columns = Array(repeating: GridItem(.fixed(width), spacing: spacing, alignment: .top), count: count)
        return Layout(columns: columns, tileWidth: width, count: count, spacing: spacing)
    }
}

/// Measures a tile's text once for the grid, whose hover needs the row height.
struct TileTextHeightProbe: View {
    let hasSubtitle: Bool
    @Binding var height: CGFloat

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Color.clear.frame(width: 1, height: 0)
                .padding(.bottom, 6)
            Text("Ag")
                .font(.callout)
                .lineLimit(1)
            if hasSubtitle {
                Text("Ag")
                    .font(.callout)
                    .lineLimit(1)
            }
        }
        .hidden()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { measured in
            if measured > 0, abs(measured - height) > 0.25 {
                height = measured
            }
        }
    }
}

/// Songs, albums, artists and playlists, behind a segmented control.
struct LibraryPage: View {
    private var shell: Shell { .shared }

    /// As an overlay the page takes the column's size as given. Sized directly, every row the
    /// table scrolls in makes the window measure the header and its picker again.
    var body: some View {
        Color.clear
            .overlay { page }
            .navigationTitle(shell.libraryTab.title)
    }

    private var page: some View {
        @Bindable var shell = shell
        return VStack(spacing: 0) {
            PageHeader(verbatim: fluent("library")) {
                ViewThatFits(in: .horizontal) {
                    tabPicker(selection: $shell.libraryTab)
                        .pickerStyle(.segmented)
                        .fixedSize()
                    tabPicker(selection: $shell.libraryTab)
                        .pickerStyle(.menu)
                        .fixedSize()
                }
            }
            .padding(.bottom, 4)

            Group {
                switch shell.libraryTab {
                case .songs:
                    SongsTable()
                case .albums:
                    AlbumsBrowser()
                case .artists:
                    ArtistsBrowser()
                case .playlists:
                    PlaylistsBrowser(folderID: nil, embedded: true)
                }
            }
        }
    }

    private func tabPicker(selection: Binding<LibraryTab>) -> some View {
        Picker("Library", selection: selection) {
            ForEach(LibraryTab.allCases) { tab in
                Text(tab.title).tag(tab)
            }
        }
        .labelsHidden()
    }
}

private struct SongRowModel {
    let index: Int
    let track: Track
    let plays: UInt64
    let playsText: String
    let rating: UInt32
    let ratingText: String
    let durationText: String
}

private enum SongSortColumn: String {
    case title, artist, album, plays, rating, duration
}

/// The library's songs in an `NSTableView`: SwiftUI rows can't keep up with scrolling a large library.
struct SongsTable: View {
    private var daemon: Daemon { .shared }
    private nonisolated static let pageSize: UInt32 = 200

    @Environment(\.themeColors) private var themeColors
    @SceneStorage("songs.sort.field") private var storedSortField = SongSortColumn.title.rawValue
    @SceneStorage("songs.sort.reverse") private var storedSortReverse = false

    @State private var sortColumn: SongSortColumn = .title
    @State private var sortDescending = false
    @State private var initializedSort = false
    @State private var searchText = ""
    @State private var debouncedSearch = ""
    @State private var loadedTracks: [Track] = []
    @State private var loadedKeys: Set<String> = []
    @State private var rows: [SongRowModel] = []
    @State private var total: UInt32?
    @State private var loadingInitial = false
    @State private var loadingMore = false
    @State private var error: String?
    @State private var stats = Kopuz_V1_Stats()
    @State private var ratingIndex: RatingIndex?
    @State private var listing: Listing?
    @State private var queryVersion = 0
    @State private var statsVersion = 0
    @State private var attempt = 0
    @State private var loadMoreTask: Task<Void, Never>?

    private var ratingOrder: SortOrder? {
        guard daemon.capabilities.ratings, sortColumn == .rating else { return nil }
        return sortDescending ? .reverse : .forward
    }

    private var filter: Kopuz_V1_TrackFilter {
        .with { filter in
            let trimmed = debouncedSearch.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty { filter.search = trimmed }
            switch sortColumn {
            case .plays:
                filter.sort = .playCount
                filter.reverse = !sortDescending
            case .duration:
                filter.sort = .fields
                filter.sortFields = [.with { $0.field = .duration; $0.descending = sortDescending }]
            case .title:
                filter.sort = .title
                filter.reverse = sortDescending
            case .artist:
                filter.sort = .artist
                filter.reverse = sortDescending
            case .album, .rating:
                filter.sort = .album
                filter.reverse = sortDescending
            }
        }
    }

    private struct Listing {
        let request: Request
        let context: Kopuz_V1_QueueContext

        var target: PlayTarget {
            request.ratingOrder == nil ? .library(request.filter) : .songs("library-ratings")
        }
    }

    private struct Request: Equatable, Sendable {
        let sourceID: String
        let filter: Kopuz_V1_TrackFilter
        let generation: Int
        let recents: Int
        let ratingOrder: SortOrder?
        let attempt: Int
    }

    private struct RatingIndex {
        let sourceID: String
        let search: String
        let generation: Int
        let recents: Int
        let order: SortOrder
        let keys: [String]

        nonisolated init(api: KopuzClient, request: Request, order: SortOrder) async throws {
            sourceID = request.sourceID
            search = request.filter.hasSearch ? request.filter.search : ""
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
                    if request.filter.hasSearch { $0.filter.search = request.filter.search }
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

    private var hasMore: Bool {
        guard let total else { return false }
        return loadedTracks.count < Int(total)
    }

    private var activeFilterText: String {
        debouncedSearch.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    var body: some View {
        let playing = daemon.track?.key
        let starting = Playback.shared.startingTrack
        let favorites = daemon.favorites
        let showRatings = daemon.capabilities.ratings
        let request = Request(
            sourceID: daemon.activeSource?.id ?? "",
            filter: filter,
            generation: daemon.generation(.tracks),
            recents: ratingOrder != nil || filter.sort == .playCount ? daemon.generation(.recents) : 0,
            ratingOrder: ratingOrder,
            attempt: attempt
        )

        VStack(spacing: 0) {
            controlsBar
            Loadable(
                value: total == nil ? nil : rows,
                error: error,
                isEmpty: \.isEmpty,
                empty: activeFilterText.isEmpty ? ("No Songs", "music.note") : ("No Matching Songs", "magnifyingglass"),
                emptyDescription: activeFilterText.isEmpty ? nil : "Try a different filter.",
                retry: {
                    error = nil
                    attempt += 1
                }
            ) { currentRows in
                SongsTableView(
                    rows: currentRows,
                    queryVersion: queryVersion,
                    statsVersion: statsVersion,
                    playingKey: playing,
                    startingKey: starting,
                    favorites: favorites,
                    showRatings: showRatings,
                    sortColumn: sortColumn,
                    sortDescending: sortDescending,
                    hasMore: hasMore,
                    themeColors: themeColors,
                    onSortChange: { column, descending in
                        sortColumn = column
                        sortDescending = descending
                        storedSortField = column.rawValue
                        storedSortReverse = descending
                    },
                    onPlayRow: { index in playRow(index) },
                    onPlaySelection: { indices in playSelection(indices) },
                    onToggleFavorite: { key, favorite in daemon.setFavorite(key, favorite) },
                    onNeedMore: { loadMore() }
                )
                .clipped()
                .ignoresSafeArea(.container, edges: .bottom)
            }
        }
        .onAppear {
            guard !initializedSort else { return }
            initializedSort = true
            let stored = SongSortColumn(rawValue: storedSortField) ?? .title
            sortColumn = stored == .rating && !daemon.capabilities.ratings ? .title : stored
            sortDescending = storedSortReverse
        }
        .onChange(of: daemon.capabilities.ratings) { _, supported in
            if !supported, sortColumn == .rating {
                sortColumn = .title
                sortDescending = false
                storedSortField = SongSortColumn.title.rawValue
                storedSortReverse = false
            }
        }
        .onChange(of: daemon.activeSource?.id) {
            loadMoreTask?.cancel()
            searchText = ""
            debouncedSearch = ""
            loadedTracks = []
            loadedKeys = []
            rows = []
            total = nil
            listing = nil
            ratingIndex = nil
            error = nil
            queryVersion += 1
        }
        .task(id: searchText) {
            let trimmed = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed.isEmpty {
                debouncedSearch = ""
                return
            }
            try? await Task.sleep(for: .milliseconds(180))
            guard !Task.isCancelled else { return }
            debouncedSearch = trimmed
        }
        .task(id: [daemon.generation(.tracks), daemon.generation(.recents)]) {
            guard let api = daemon.api else { return }
            let updated = try? await api.getStats(.init())
            guard !Task.isCancelled else { return }
            stats = updated ?? .init()
            rebuildRows()
            statsVersion += 1
        }
        .task(id: request) {
            await loadFirstPage(request)
        }
        .onDisappear {
            loadMoreTask?.cancel()
        }
    }

    private var controlsBar: some View {
        HStack(spacing: 10) {
            if let total {
                Text(counted(total, "song"))
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
                    .lineLimit(1)
                    .fixedSize()
            }
            InlineSearchField(placeholder: "Filter songs…", text: $searchText)
                .frame(minWidth: 120, idealWidth: 200, maxWidth: 220)
            if loadingInitial || loadingMore {
                ProgressView().controlSize(.small)
            }
            Spacer(minLength: 4)
            if let listing, !rows.isEmpty {
                PlayButtons(
                    target: listing.target,
                    play: { Playback.shared.play(listing.target, listing.context) },
                    shuffle: { Playback.shared.play(listing.target, listing.context, shuffle: true) }
                )
            }
        }
        .padding(.horizontal, 28)
        .padding(.vertical, 8)
    }

    private func playRow(_ index: Int) {
        guard let listing, loadedTracks.indices.contains(index) else { return }
        Playback.shared.play(.track(loadedTracks[index].key), listing.context, at: index)
    }

    private func playSelection(_ indices: [Int]) {
        if indices.count == 1, let first = indices.first {
            playRow(first)
            return
        }
        let picked = indices.compactMap { loadedTracks.indices.contains($0) ? loadedTracks[$0] : nil }
        guard !picked.isEmpty else { return }
        Playback.shared.play(.songs("library-selection"), tracks: picked)
    }

    private func makeRowModel(index: Int, track: Track) -> SongRowModel {
        let plays = stats.listenCounts[track.key] ?? 0
        let rating = stats.ratings[track.key] ?? 0
        return SongRowModel(
            index: index,
            track: track,
            plays: plays,
            playsText: plays > 0 ? plays.formatted() : "",
            rating: rating,
            ratingText: rating > 0 ? "★ \(rating)" : "",
            durationText: track.durationText
        )
    }

    private func rebuildRows() {
        rows = loadedTracks.enumerated().map { index, track in
            makeRowModel(index: index, track: track)
        }
    }

    private func fetchChunk(request: Request, offset: UInt32, api: KopuzClient) async throws -> Kopuz_V1_TrackPage {
        if let order = request.ratingOrder {
            let index: RatingIndex
            let search = request.filter.hasSearch ? request.filter.search : ""
            if let existing = ratingIndex,
               existing.sourceID == request.sourceID,
               existing.search == search,
               existing.generation == request.generation,
               existing.recents == request.recents,
               existing.order == order {
                index = existing
            } else {
                index = try await RatingIndex(api: api, request: request, order: order)
                try Task.checkCancellation()
                ratingIndex = index
            }
            let keys = Array(index.keys.dropFirst(Int(offset)).prefix(Int(Self.pageSize)))
            if keys.isEmpty {
                return .with {
                    $0.offset = offset
                    $0.total = UInt32(index.keys.count)
                    $0.items = []
                }
            }
            let result = try await api.getTracksByKeys(.with { $0.keys = keys })
            let byKey = Dictionary(result.items.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
            return .with {
                $0.offset = offset
                $0.total = UInt32(index.keys.count)
                $0.items = keys.compactMap { byKey[$0] }
            }
        } else {
            ratingIndex = nil
            return try await api.getTracks(.with {
                $0.filter = request.filter
                $0.page.offset = offset
                $0.page.limit = Self.pageSize
            })
        }
    }

    private func loadFirstPage(_ request: Request) async {
        guard let api = daemon.api else { return }
        loadMoreTask?.cancel()
        loadingMore = false
        loadingInitial = true
        error = nil
        defer { loadingInitial = false }
        do {
            let answer = try await fetchChunk(request: request, offset: 0, api: api)
            guard !Task.isCancelled else { return }
            loadedTracks = answer.items
            loadedKeys = Set(answer.items.map(\.key))
            total = answer.total
            listing = Listing(request: request, context: .with {
                if request.ratingOrder != nil {
                    $0.tracks.keys = ratingIndex?.keys ?? []
                } else {
                    $0.filter = request.filter
                }
            })
            rebuildRows()
            queryVersion += 1
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                if total == nil {
                    self.error = Daemon.describe(error)
                } else {
                    daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
                }
            }
        }
    }

    private func loadMore() {
        guard !loadingInitial, !loadingMore, hasMore, let listing, let api = daemon.api else { return }
        let request = listing.request
        let nextOffset = UInt32(loadedTracks.count)
        loadingMore = true
        loadMoreTask = Task {
            defer { loadingMore = false }
            do {
                let answer = try await fetchChunk(request: request, offset: nextOffset, api: api)
                guard !Task.isCancelled, self.listing?.request == request else { return }
                total = answer.total
                guard !answer.items.isEmpty else {
                    total = UInt32(loadedTracks.count)
                    return
                }
                var appended: [Track] = []
                appended.reserveCapacity(answer.items.count)
                for track in answer.items where loadedKeys.insert(track.key).inserted {
                    appended.append(track)
                }
                guard !appended.isEmpty else {
                    total = UInt32(loadedTracks.count)
                    return
                }
                let startIndex = loadedTracks.count
                loadedTracks.append(contentsOf: appended)
                rows.append(contentsOf: appended.enumerated().map { offset, track in
                    makeRowModel(index: startIndex + offset, track: track)
                })
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error) {
                    daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
                }
            }
        }
    }
}

private struct SongThemePalette {
    let text: NSColor?
    let muted: NSColor?
    let accentSoft: NSColor?
    let highlight: NSColor?
    let alternateRow: NSColor?

    init(_ colors: [String: Color]) {
        text = colors["text"].map(NSColor.init)
        muted = colors["text-muted"].map(NSColor.init)
        accentSoft = (colors["accent-soft"] ?? colors["accent"]).map(NSColor.init)
        highlight = colors["highlight"].map(NSColor.init)
        alternateRow = colors["raised"].map { NSColor($0).withAlphaComponent(0.45) }
    }
}

private struct SongsTableView: NSViewRepresentable {
    let rows: [SongRowModel]
    let queryVersion: Int
    let statsVersion: Int
    let playingKey: String?
    let startingKey: String?
    let favorites: Set<String>
    let showRatings: Bool
    let sortColumn: SongSortColumn
    let sortDescending: Bool
    let hasMore: Bool
    let themeColors: [String: Color]
    let onSortChange: (SongSortColumn, Bool) -> Void
    let onPlayRow: (Int) -> Void
    let onPlaySelection: ([Int]) -> Void
    let onToggleFavorite: (String, Bool) -> Void
    let onNeedMore: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = SongsScrollView()
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.drawsBackground = false
        scrollView.contentView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.automaticallyAdjustsContentInsets = false
        scrollView.contentInsets = NSEdgeInsets(top: 0, left: 0, bottom: PlayerBar.clearance, right: 0)

        let table = SongsNSTableView()
        table.style = .inset
        table.usesAlternatingRowBackgroundColors = false
        table.backgroundColor = .clear
        table.rowHeight = 40
        table.intercellSpacing = NSSize(width: 8, height: 0)
        table.allowsMultipleSelection = true
        table.allowsEmptySelection = true
        table.allowsColumnReordering = false
        table.allowsColumnResizing = true
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.setDraggingSourceOperationMask(.copy, forLocal: true)

        let coordinator = context.coordinator
        coordinator.tableView = table
        coordinator.scrollView = scrollView

        table.delegate = coordinator
        table.dataSource = coordinator
        table.target = coordinator
        table.doubleAction = #selector(Coordinator.handleDoubleClick)
        table.onReturnKey = { [weak coordinator] in coordinator?.handleReturnKey() }
        table.menuProvider = { [weak coordinator] indices in coordinator?.buildContextMenu(for: indices) }

        Self.addColumns(to: table)
        scrollView.documentView = table
        scrollView.onLayoutChange = { [weak coordinator] width in
            coordinator?.handleViewportResize(width)
        }

        scrollView.contentView.postsBoundsChangedNotifications = true
        coordinator.observeScroll(scrollView.contentView)
        coordinator.apply(self, initial: true)
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        context.coordinator.apply(self, initial: false)
    }

    static func dismantleNSView(_ nsView: NSScrollView, coordinator: Coordinator) {
        coordinator.stopObserving()
    }

    private static func addColumns(to table: NSTableView) {
        let title = NSTableColumn(identifier: .songTitle)
        title.title = String(localized: "Title")
        title.width = 260
        title.minWidth = 130
        title.resizingMask = [.userResizingMask, .autoresizingMask]
        title.sortDescriptorPrototype = NSSortDescriptor(key: SongSortColumn.title.rawValue, ascending: true)
        table.addTableColumn(title)

        let artist = NSTableColumn(identifier: .songArtist)
        artist.title = String(localized: "Artist")
        artist.width = 160
        artist.minWidth = 80
        artist.resizingMask = [.userResizingMask, .autoresizingMask]
        artist.sortDescriptorPrototype = NSSortDescriptor(key: SongSortColumn.artist.rawValue, ascending: true)
        table.addTableColumn(artist)

        let album = NSTableColumn(identifier: .songAlbum)
        album.title = String(localized: "Album")
        album.width = 170
        album.minWidth = 80
        album.resizingMask = [.userResizingMask, .autoresizingMask]
        album.sortDescriptorPrototype = NSSortDescriptor(key: SongSortColumn.album.rawValue, ascending: true)
        table.addTableColumn(album)

        let plays = NSTableColumn(identifier: .songPlays)
        plays.title = String(localized: "Plays")
        plays.width = 56
        plays.minWidth = 44
        plays.maxWidth = 84
        plays.headerCell.alignment = .right
        plays.resizingMask = .userResizingMask
        plays.sortDescriptorPrototype = NSSortDescriptor(key: SongSortColumn.plays.rawValue, ascending: true)
        table.addTableColumn(plays)

        let rating = NSTableColumn(identifier: .songRating)
        rating.title = String(localized: "Rating")
        rating.width = 60
        rating.minWidth = 48
        rating.maxWidth = 86
        rating.resizingMask = .userResizingMask
        rating.sortDescriptorPrototype = NSSortDescriptor(key: SongSortColumn.rating.rawValue, ascending: true)
        table.addTableColumn(rating)

        let favorite = NSTableColumn(identifier: .songFavorite)
        favorite.title = ""
        favorite.width = 28
        favorite.minWidth = 28
        favorite.maxWidth = 28
        favorite.resizingMask = []
        table.addTableColumn(favorite)

        let duration = NSTableColumn(identifier: .songDuration)
        duration.title = String(localized: "Time")
        duration.width = 58
        duration.minWidth = 48
        duration.maxWidth = 84
        duration.headerCell.alignment = .right
        duration.resizingMask = .userResizingMask
        duration.sortDescriptorPrototype = NSSortDescriptor(key: SongSortColumn.duration.rawValue, ascending: true)
        table.addTableColumn(duration)
    }

    @MainActor
    final class Coordinator: NSObject, NSTableViewDelegate, NSTableViewDataSource {
        weak var tableView: NSTableView?
        weak var scrollView: SongsScrollView?

        private var rows: [SongRowModel] = []
        private var lastQueryVersion = -1
        private var lastStatsVersion = -1
        private var playingKey: String?
        private var startingKey: String?
        private var favorites: Set<String> = []
        private var showRatings = false
        private var hasMore = false
        private var lastThemeColors: [String: Color] = [:]
        private var palette = SongThemePalette([:])
        private var syncingSort = false
        private var adjustingColumns = false
        private var userResizedColumns = false
        private var lastViewportWidth: CGFloat = 0
        private nonisolated(unsafe) var boundsObserver: NSObjectProtocol?

        private var onSortChange: ((SongSortColumn, Bool) -> Void)?
        private var onPlayRow: ((Int) -> Void)?
        private var onPlaySelection: (([Int]) -> Void)?
        private var onToggleFavorite: ((String, Bool) -> Void)?
        private var onNeedMore: (() -> Void)?

        deinit {
            if let boundsObserver { NotificationCenter.default.removeObserver(boundsObserver) }
        }

        func stopObserving() {
            if let boundsObserver {
                NotificationCenter.default.removeObserver(boundsObserver)
                self.boundsObserver = nil
            }
        }

        func observeScroll(_ clipView: NSClipView) {
            boundsObserver = NotificationCenter.default.addObserver(
                forName: NSView.boundsDidChangeNotification,
                object: clipView,
                queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.checkLoadMore() }
            }
        }

        func handleViewportResize(_ width: CGFloat) {
            guard width > 0 else { return }
            lastViewportWidth = width
            rebalanceColumns(for: width, force: !userResizedColumns)
            checkLoadMore()
        }

        private func rebalanceColumns(for clipWidth: CGFloat, force: Bool) {
            guard let tableView, clipWidth > 0 else { return }
            let albumCol = tableView.tableColumn(withIdentifier: .songAlbum)
            let playsCol = tableView.tableColumn(withIdentifier: .songPlays)
            let hideAlbum = clipWidth < 520
            let hidePlays = clipWidth < 460
            var visibilityChanged = false
            if let albumCol, albumCol.isHidden != hideAlbum {
                albumCol.isHidden = hideAlbum
                visibilityChanged = true
            }
            if let playsCol, playsCol.isHidden != hidePlays {
                playsCol.isHidden = hidePlays
                visibilityChanged = true
            }
            guard force || visibilityChanged else { return }

            guard let titleCol = tableView.tableColumn(withIdentifier: .songTitle),
                  let artistCol = tableView.tableColumn(withIdentifier: .songArtist) else { return }

            adjustingColumns = true
            defer { adjustingColumns = false }

            let visibleColumns = tableView.tableColumns.filter { !$0.isHidden }
            let fixedIDs: Set<NSUserInterfaceItemIdentifier> = [.songPlays, .songRating, .songFavorite, .songDuration]
            let fixedSum = visibleColumns
                .filter { fixedIDs.contains($0.identifier) }
                .reduce(CGFloat(0)) { $0 + $1.width }
            let intercell = tableView.intercellSpacing.width
            let firstColX = tableView.numberOfColumns > 0 ? tableView.rect(ofColumn: 0).minX : 0
            let horizontalPadding = firstColX > 0 ? (firstColX * 2) : 28
            let gaps = CGFloat(max(0, visibleColumns.count - 1)) * intercell
            let available = max(0, clipWidth - horizontalPadding - fixedSum - gaps)

            if let albumCol, !albumCol.isHidden {
                let minTotal = titleCol.minWidth + artistCol.minWidth + albumCol.minWidth
                let usable = max(minTotal, available)
                let titleW = max(titleCol.minWidth, floor(usable * 0.45))
                let artistW = max(artistCol.minWidth, floor(usable * 0.27))
                let albumW = max(albumCol.minWidth, usable - titleW - artistW)
                titleCol.width = titleW
                artistCol.width = artistW
                albumCol.width = albumW
            } else {
                let minTotal = titleCol.minWidth + artistCol.minWidth
                let usable = max(minTotal, available)
                let titleW = max(titleCol.minWidth, floor(usable * 0.62))
                let artistW = max(artistCol.minWidth, usable - titleW)
                titleCol.width = titleW
                artistCol.width = artistW
            }
        }

        func apply(_ view: SongsTableView, initial: Bool) {
            guard let tableView else { return }
            let previousCount = rows.count
            let previousPlaying = playingKey
            let previousStarting = startingKey
            let previousFavorites = favorites
            let themeChanged = initial || lastThemeColors != view.themeColors

            onSortChange = view.onSortChange
            onPlayRow = view.onPlayRow
            onPlaySelection = view.onPlaySelection
            onToggleFavorite = view.onToggleFavorite
            onNeedMore = view.onNeedMore

            rows = view.rows
            playingKey = view.playingKey
            startingKey = view.startingKey
            favorites = view.favorites
            hasMore = view.hasMore

            if themeChanged {
                lastThemeColors = view.themeColors
                palette = SongThemePalette(view.themeColors)
            }

            var ratingsChanged = false
            if initial || showRatings != view.showRatings {
                showRatings = view.showRatings
                tableView.tableColumn(withIdentifier: .songRating)?.isHidden = !view.showRatings
                ratingsChanged = !initial
            }

            let desiredDescriptor = NSSortDescriptor(key: view.sortColumn.rawValue, ascending: !view.sortDescending)
            if tableView.sortDescriptors.first?.key != desiredDescriptor.key
                || tableView.sortDescriptors.first?.ascending != desiredDescriptor.ascending {
                syncingSort = true
                tableView.sortDescriptors = [desiredDescriptor]
                syncingSort = false
            }

            if ratingsChanged, lastViewportWidth > 0 {
                rebalanceColumns(for: lastViewportWidth, force: true)
            }

            if initial || view.queryVersion != lastQueryVersion {
                lastQueryVersion = view.queryVersion
                lastStatsVersion = view.statsVersion
                tableView.deselectAll(nil)
                tableView.reloadData()
                scrollToTop()
                checkLoadMore()
                return
            }

            if rows.count != previousCount {
                tableView.noteNumberOfRowsChanged()
                checkLoadMore()
            }

            let visible = tableView.rows(in: tableView.visibleRect)
            guard visible.length > 0 else {
                lastStatsVersion = view.statsVersion
                return
            }

            let upper = min(rows.count, visible.location + visible.length)

            if themeChanged {
                let titleCol = tableView.column(withIdentifier: .songTitle)
                let favCol = tableView.column(withIdentifier: .songFavorite)
                let textCols = [
                    tableView.column(withIdentifier: .songArtist),
                    tableView.column(withIdentifier: .songAlbum),
                    tableView.column(withIdentifier: .songPlays),
                    tableView.column(withIdentifier: .songRating),
                    tableView.column(withIdentifier: .songDuration),
                ].filter { $0 >= 0 }

                tableView.enumerateAvailableRowViews { rowView, row in
                    if let songRow = rowView as? SongsTableRowView {
                        songRow.isAlternateRow = (row % 2 == 1)
                        songRow.alternateFill = self.palette.alternateRow
                        songRow.needsDisplay = true
                    }
                }
                for row in visible.location..<upper {
                    if titleCol >= 0, let cell = tableView.view(atColumn: titleCol, row: row, makeIfNecessary: false) as? SongTitleTableCell {
                        cell.updatePalette(palette)
                    }
                    if favCol >= 0, let cell = tableView.view(atColumn: favCol, row: row, makeIfNecessary: false) as? SongFavoriteTableCell {
                        cell.updatePalette(palette)
                    }
                    for col in textCols {
                        if let cell = tableView.view(atColumn: col, row: row, makeIfNecessary: false) as? SongTextTableCell {
                            cell.updatePalette(palette)
                        }
                    }
                }
            }

            if view.statsVersion != lastStatsVersion {
                lastStatsVersion = view.statsVersion
                let playsCol = tableView.column(withIdentifier: .songPlays)
                let ratingCol = tableView.column(withIdentifier: .songRating)
                for row in visible.location..<upper {
                    let model = rows[row]
                    if playsCol >= 0, let cell = tableView.view(atColumn: playsCol, row: row, makeIfNecessary: false) as? SongTextTableCell {
                        cell.configure(text: model.playsText, palette: palette)
                    }
                    if ratingCol >= 0, let cell = tableView.view(atColumn: ratingCol, row: row, makeIfNecessary: false) as? SongTextTableCell {
                        cell.configure(
                            text: model.ratingText,
                            accessibilityLabel: model.rating > 0 ? counted(model.rating, "star") : "",
                            palette: palette
                        )
                    }
                }
            }

            if previousPlaying != playingKey || previousStarting != startingKey {
                let titleCol = tableView.column(withIdentifier: .songTitle)
                if titleCol >= 0 {
                    for row in visible.location..<upper {
                        let model = rows[row]
                        let key = model.track.key
                        if key == previousPlaying || key == playingKey || key == previousStarting || key == startingKey,
                           let cell = tableView.view(atColumn: titleCol, row: row, makeIfNecessary: false) as? SongTitleTableCell {
                            cell.configure(
                                track: model.track,
                                isPlaying: playingKey == key,
                                isStarting: startingKey == key,
                                palette: palette
                            )
                        }
                    }
                }
            }

            if previousFavorites != favorites {
                let favCol = tableView.column(withIdentifier: .songFavorite)
                if favCol >= 0 {
                    for row in visible.location..<upper {
                        let key = rows[row].track.key
                        if previousFavorites.contains(key) != favorites.contains(key),
                           let cell = tableView.view(atColumn: favCol, row: row, makeIfNecessary: false) as? SongFavoriteTableCell {
                            cell.configure(
                                key: key,
                                favorite: favorites.contains(key),
                                palette: palette,
                                onToggle: { [weak self] key, next in self?.onToggleFavorite?(key, next) }
                            )
                        }
                    }
                }
            }
        }

        private func scrollToTop() {
            guard let scrollView else { return }
            scrollView.scrollToTop()
        }

        private func checkLoadMore() {
            guard hasMore, let tableView, !rows.isEmpty else { return }
            let visible = tableView.rows(in: tableView.visibleRect)
            guard visible.length > 0 else { return }
            let bottomRow = visible.location + visible.length
            if bottomRow >= max(0, rows.count - 25) {
                onNeedMore?()
            }
        }

        func numberOfRows(in tableView: NSTableView) -> Int {
            rows.count
        }

        func tableView(_ tableView: NSTableView, sortDescriptorsDidChange oldDescriptors: [NSSortDescriptor]) {
            guard !syncingSort, let first = tableView.sortDescriptors.first,
                  let key = first.key, let column = SongSortColumn(rawValue: key) else { return }
            onSortChange?(column, !first.ascending)
        }

        func tableView(_ tableView: NSTableView, pasteboardWriterForRow row: Int) -> (any NSPasteboardWriting)? {
            guard rows.indices.contains(row) else { return nil }
            return DraggedSongs.shared.begin(rows[row].track.key) as NSString
        }

        func tableViewColumnDidResize(_ notification: Notification) {
            guard !adjustingColumns else { return }
            if let header = tableView?.headerView, header.resizedColumn >= 0 {
                userResizedColumns = true
            }
        }

        func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
            let id = NSUserInterfaceItemIdentifier("song.row")
            let rowView = (tableView.makeView(withIdentifier: id, owner: nil) as? SongsTableRowView)
                ?? SongsTableRowView()
            rowView.identifier = id
            rowView.isAlternateRow = (row % 2 == 1)
            rowView.alternateFill = palette.alternateRow
            rowView.needsDisplay = true
            return rowView
        }

        func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
            guard let id = tableColumn?.identifier, rows.indices.contains(row) else { return nil }
            let model = rows[row]
            switch id {
            case .songTitle:
                let cell = (tableView.makeView(withIdentifier: id, owner: nil) as? SongTitleTableCell)
                    ?? SongTitleTableCell(identifier: id)
                cell.configure(
                    track: model.track,
                    isPlaying: playingKey == model.track.key,
                    isStarting: startingKey == model.track.key,
                    palette: palette
                )
                return cell

            case .songArtist:
                let cell = (tableView.makeView(withIdentifier: id, owner: nil) as? SongTextTableCell)
                    ?? SongTextTableCell(identifier: id, alignment: .left, monospaced: false)
                cell.configure(text: model.track.artist, palette: palette)
                return cell

            case .songAlbum:
                let cell = (tableView.makeView(withIdentifier: id, owner: nil) as? SongTextTableCell)
                    ?? SongTextTableCell(identifier: id, alignment: .left, monospaced: false)
                cell.configure(text: model.track.album, palette: palette)
                return cell

            case .songPlays:
                let cell = (tableView.makeView(withIdentifier: id, owner: nil) as? SongTextTableCell)
                    ?? SongTextTableCell(identifier: id, alignment: .right, monospaced: true)
                cell.configure(text: model.playsText, palette: palette)
                return cell

            case .songRating:
                let cell = (tableView.makeView(withIdentifier: id, owner: nil) as? SongTextTableCell)
                    ?? SongTextTableCell(identifier: id, alignment: .left, monospaced: true)
                cell.configure(
                    text: model.ratingText,
                    accessibilityLabel: model.rating > 0 ? counted(model.rating, "star") : "",
                    palette: palette
                )
                return cell

            case .songFavorite:
                let cell = (tableView.makeView(withIdentifier: id, owner: nil) as? SongFavoriteTableCell)
                    ?? SongFavoriteTableCell(identifier: id)
                cell.configure(
                    key: model.track.key,
                    favorite: favorites.contains(model.track.key),
                    palette: palette,
                    onToggle: { [weak self] key, next in self?.onToggleFavorite?(key, next) }
                )
                return cell

            case .songDuration:
                let cell = (tableView.makeView(withIdentifier: id, owner: nil) as? SongTextTableCell)
                    ?? SongTextTableCell(identifier: id, alignment: .right, monospaced: true)
                cell.configure(text: model.durationText, palette: palette)
                return cell

            default:
                return nil
            }
        }

        @objc func handleDoubleClick() {
            guard let tableView else { return }
            let clicked = tableView.clickedRow
            guard clicked >= 0, rows.indices.contains(clicked) else { return }
            onPlayRow?(clicked)
        }

        func handleReturnKey() {
            guard let tableView else { return }
            let selected = tableView.selectedRowIndexes.filter { rows.indices.contains($0) }
            guard !selected.isEmpty else { return }
            onPlaySelection?(Array(selected))
        }

        func buildContextMenu(for indices: IndexSet) -> NSMenu? {
            let valid = indices.filter { rows.indices.contains($0) }
            guard !valid.isEmpty else { return nil }
            let picked = valid.map { rows[$0].track }
            let keys = picked.map(\.key)
            let one = picked.count == 1 ? picked[0] : nil
            let singleIndex = valid.count == 1 ? valid.first : nil

            let daemon = Daemon.shared
            let shell = Shell.shared
            let capabilities = daemon.capabilities
            let menu = NSMenu()

            func addItem(_ title: String, symbol: String? = nil, to target: NSMenu? = nil, action: @escaping @MainActor () -> Void) {
                let item = NSMenuItem(title: title, action: #selector(MenuActionBox.invoke), keyEquivalent: "")
                if let symbol { item.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil) }
                let box = MenuActionBox(action)
                item.target = box
                item.representedObject = box
                (target ?? menu).addItem(item)
            }

            addItem(String(localized: "Play"), symbol: "play") { [weak self] in
                if let singleIndex {
                    self?.onPlayRow?(singleIndex)
                } else {
                    self?.onPlaySelection?(Array(valid))
                }
            }
            addItem(String(localized: "Play Next"), symbol: "text.line.first.and.arrowtriangle.forward") {
                daemon.enqueue(picked, next: true)
            }
            addItem(String(localized: "Add to Queue"), symbol: "text.line.last.and.arrowtriangle.forward") {
                daemon.enqueue(picked, next: false)
            }
            if let one, capabilities.trackRadio {
                addItem(String(localized: "Start Station"), symbol: "dot.radiowaves.left.and.right") {
                    daemon.play(.trackRadio(one.key))
                }
            }
            if let one, capabilities.sonicPath {
                addItem(String(localized: "Start Sonic Path Here"), symbol: "point.bottomleft.filled.forward.to.point.topright.scurvepath") {
                    SonicPathStart.shared.mark(one.key)
                }
                if SonicPathStart.shared.from != nil && SonicPathStart.shared.from != one.key {
                    addItem(String(localized: "Sonic Path to Here"), symbol: "point.bottomleft.forward.to.point.topright.filled.scurvepath") {
                        SonicPathStart.shared.finish(at: one.key)
                    }
                }
            }

            menu.addItem(.separator())

            if capabilities.playlists != .none {
                let playlistMenu = NSMenu()
                let newItem = NSMenuItem(title: String(localized: "New Playlist…"), action: #selector(MenuActionBox.invoke), keyEquivalent: "")
                newItem.image = NSImage(systemSymbolName: "plus", accessibilityDescription: nil)
                let newBox = MenuActionBox { shell.prompt = .newPlaylist(picked) }
                newItem.target = newBox
                newItem.representedObject = newBox
                playlistMenu.addItem(newItem)
                if !daemon.playlists.isEmpty { playlistMenu.addItem(.separator()) }
                for playlist in daemon.playlists {
                    let plItem = NSMenuItem(title: playlist.name, action: #selector(MenuActionBox.invoke), keyEquivalent: "")
                    let plBox = MenuActionBox { daemon.add(picked, to: playlist) }
                    plItem.target = plBox
                    plItem.representedObject = plBox
                    playlistMenu.addItem(plItem)
                }
                let parent = NSMenuItem(title: String(localized: "Add to Playlist"), action: nil, keyEquivalent: "")
                parent.image = NSImage(systemSymbolName: "text.badge.plus", accessibilityDescription: nil)
                parent.submenu = playlistMenu
                menu.addItem(parent)
            }

            let allFavorite = keys.allSatisfy(daemon.isFavorite)
            addItem(
                allFavorite ? String(localized: "Remove from Favorites") : String(localized: "Add to Favorites"),
                symbol: allFavorite ? "heart.slash" : "heart"
            ) {
                daemon.setFavorites(keys, !allFavorite)
            }

            if capabilities.ratings {
                let ratingMenu = NSMenu()
                for stars in 1...5 {
                    let rItem = NSMenuItem(title: String(repeating: "\u{2605}", count: stars), action: #selector(MenuActionBox.invoke), keyEquivalent: "")
                    let box = MenuActionBox { Self.rate(keys: keys, stars: UInt32(stars)) }
                    rItem.target = box
                    rItem.representedObject = box
                    ratingMenu.addItem(rItem)
                }
                ratingMenu.addItem(.separator())
                let clearItem = NSMenuItem(title: String(localized: "Clear Rating"), action: #selector(MenuActionBox.invoke), keyEquivalent: "")
                let clearBox = MenuActionBox { Self.rate(keys: keys, stars: 0) }
                clearItem.target = clearBox
                clearItem.representedObject = clearBox
                ratingMenu.addItem(clearItem)

                let parent = NSMenuItem(title: String(localized: "Rating"), action: nil, keyEquivalent: "")
                parent.image = NSImage(systemSymbolName: "star", accessibilityDescription: nil)
                parent.submenu = ratingMenu
                menu.addItem(parent)
            }

            if capabilities.downloads || capabilities.ripAudio || Hub.shared.room != nil {
                menu.addItem(.separator())
            }
            if capabilities.downloads {
                if picked.allSatisfy(\.offline) {
                    addItem(String(localized: "Remove Download"), symbol: "arrow.down.circle.dotted") {
                        daemon.removeDownloads(keys)
                    }
                } else {
                    addItem(String(localized: "Download"), symbol: "arrow.down.circle") {
                        daemon.download(picked.filter { !$0.offline }.map(\.key))
                    }
                }
            }
            if capabilities.ripAudio {
                addItem(String(localized: "Save Audio To…"), symbol: "square.and.arrow.down") {
                    daemon.ripAudio(keys)
                }
            }
            if Hub.shared.room != nil {
                addItem(String(localized: "Add to Jam"), symbol: "person.2.wave.2") {
                    Hub.shared.enqueue(keys)
                }
            }

            if let one {
                menu.addItem(.separator())
                let artists = ArtistLinks.routes(of: one)
                if artists.count > 1 {
                    let item = NSMenuItem(title: String(localized: "Go to Artist"), action: nil, keyEquivalent: "")
                    item.image = NSImage(systemSymbolName: "music.microphone", accessibilityDescription: nil)
                    let submenu = NSMenu()
                    for artist in artists {
                        addItem(artist.name, to: submenu) { shell.open(artist.route) }
                    }
                    item.submenu = submenu
                    menu.addItem(item)
                } else if let artist = artists.first {
                    addItem(String(localized: "Go to Artist"), symbol: "music.microphone") {
                        shell.open(artist.route)
                    }
                }
                if !one.albumID.isEmpty {
                    addItem(String(localized: "Go to Album"), symbol: "square.stack") {
                        shell.openAlbum(of: one)
                    }
                }
                addItem(String(localized: "Copy Link"), symbol: "link") {
                    daemon.copyTrackLink(one.key)
                }
                if capabilities.editTags {
                    addItem(String(localized: "Edit Info…"), symbol: "info.circle") {
                        shell.editing = one
                    }
                } else {
                    addItem(String(localized: "Get Info"), symbol: "info.circle") {
                        TagSheets.shared.sheet = .info(one)
                    }
                }
            } else if capabilities.editTags {
                menu.addItem(.separator())
                addItem(String(localized: "Edit Info…"), symbol: "info.circle") {
                    TagSheets.shared.sheet = .batch(picked)
                }
            }

            if capabilities.deleteFromDisk {
                menu.addItem(.separator())
                addItem(String(localized: "Delete from Disk…"), symbol: "trash") {
                    daemon.confirmDelete(picked)
                }
            }

            return menu
        }

        private static func rate(keys: [String], stars: UInt32) {
            let daemon = Daemon.shared
            Task {
                for key in keys {
                    guard await daemon.perform({ try await $0.setStarRating(.with {
                        $0.key = key
                        $0.stars = stars
                    }) }) != nil else { return }
                }
            }
        }
    }
}

private final class MenuActionBox: NSObject {
    private let handler: @MainActor () -> Void
    init(_ handler: @escaping @MainActor () -> Void) { self.handler = handler }
    @objc @MainActor func invoke() { handler() }
}

private final class SongsScrollView: NSScrollView {
    var onLayoutChange: ((CGFloat) -> Void)?
    private var lastWidth: CGFloat = 0
    private var didInitialTopAlign = false

    /// The content's top inset already includes the header.
    func scrollToTop() {
        let headerHeight = (documentView as? NSTableView)?.headerView?.frame.height ?? 0
        let topInset = max(contentView.contentInsets.top, headerHeight)
        contentView.scroll(to: NSPoint(x: 0, y: -topInset))
        reflectScrolledClipView(contentView)
    }

    /// The top inset stays 0: AppKit then keeps the header at the top and insets the rows by its height.
    override func layout() {
        let desired = NSEdgeInsets(top: 0, left: 0, bottom: PlayerBar.clearance, right: 0)
        if contentInsets.top != desired.top || contentInsets.bottom != desired.bottom {
            contentInsets = desired
        }
        super.layout()
        if !didInitialTopAlign, contentView.contentInsets.top > 0 {
            didInitialTopAlign = true
            if contentView.bounds.origin.y > -contentView.contentInsets.top + 0.5,
               contentView.bounds.origin.y <= 0.5 {
                scrollToTop()
            }
        }
        let width = contentView.bounds.width
        if width > 0, abs(width - lastWidth) > 0.5 {
            lastWidth = width
            onLayoutChange?(width)
        }
    }
}

private final class SongsTableRowView: NSTableRowView {
    var isAlternateRow = false
    var alternateFill: NSColor?

    override func drawBackground(in dirtyRect: NSRect) {
        guard isAlternateRow, !isSelected else { return }
        let color = alternateFill ?? NSColor.labelColor.withAlphaComponent(0.03)
        color.setFill()
        let rect = bounds.insetBy(dx: 10, dy: 0)
        NSBezierPath(roundedRect: rect, xRadius: 6, yRadius: 6).fill()
    }
}

private final class SongsNSTableView: NSTableView {
    var onReturnKey: (() -> Void)?
    var menuProvider: ((IndexSet) -> NSMenu?)?

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 36 || event.keyCode == 76 {
            onReturnKey?()
            return
        }
        super.keyDown(with: event)
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        let point = convert(event.locationInWindow, from: nil)
        let row = self.row(at: point)
        guard row >= 0 else { return nil }
        let targetRows: IndexSet
        if selectedRowIndexes.contains(row) {
            targetRows = selectedRowIndexes
        } else {
            selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
            targetRows = IndexSet(integer: row)
        }
        return menuProvider?(targetRows)
    }
}

private extension NSUserInterfaceItemIdentifier {
    static let songTitle = NSUserInterfaceItemIdentifier("song.title")
    static let songArtist = NSUserInterfaceItemIdentifier("song.artist")
    static let songAlbum = NSUserInterfaceItemIdentifier("song.album")
    static let songPlays = NSUserInterfaceItemIdentifier("song.plays")
    static let songRating = NSUserInterfaceItemIdentifier("song.rating")
    static let songFavorite = NSUserInterfaceItemIdentifier("song.favorite")
    static let songDuration = NSUserInterfaceItemIdentifier("song.duration")
}

private final class SongTitleTableCell: NSTableCellView {
    private static let thumbPoints: CGFloat = 28
    private static let thumbRadius: CGFloat = 4
    private static let placeholderImage: NSImage? = {
        let config = NSImage.SymbolConfiguration(pointSize: 12, weight: .medium)
        return NSImage(systemSymbolName: "music.note", accessibilityDescription: nil)?
            .withSymbolConfiguration(config)
    }()
    private static let playingImage: NSImage? = {
        let config = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
        return NSImage(systemSymbolName: "waveform", accessibilityDescription: nil)?
            .withSymbolConfiguration(config)
    }()

    private let thumbContainer = NSView()
    private let thumbView = NSImageView()
    private let placeholderView = NSImageView()
    private let scrimView = NSView()
    private let playingIcon = NSImageView()
    private let spinner = NSProgressIndicator()
    private let titleField = NSTextField(labelWithString: "")

    private var loadGeneration: UInt64 = 0
    private var loadTask: Task<Void, Never>?
    private var currentTrackKey = ""
    private var currentScale: CGFloat = 0
    private var isPlaying = false
    private var isStarting = false
    private var palette = SongThemePalette([:])

    override var backgroundStyle: NSView.BackgroundStyle {
        didSet { updateAppearance() }
    }

    init(identifier: NSUserInterfaceItemIdentifier) {
        super.init(frame: .zero)
        self.identifier = identifier

        thumbContainer.wantsLayer = true
        thumbContainer.layer?.cornerRadius = Self.thumbRadius
        thumbContainer.layer?.masksToBounds = true
        thumbContainer.translatesAutoresizingMaskIntoConstraints = false

        placeholderView.image = Self.placeholderImage
        placeholderView.imageScaling = .scaleNone
        placeholderView.translatesAutoresizingMaskIntoConstraints = false

        thumbView.imageScaling = .scaleAxesIndependently
        thumbView.translatesAutoresizingMaskIntoConstraints = false

        scrimView.wantsLayer = true
        scrimView.layer?.backgroundColor = NSColor.black.withAlphaComponent(0.45).cgColor
        scrimView.layer?.cornerRadius = Self.thumbRadius
        scrimView.isHidden = true
        scrimView.translatesAutoresizingMaskIntoConstraints = false

        playingIcon.image = Self.playingImage
        playingIcon.contentTintColor = .white
        playingIcon.imageScaling = .scaleNone
        playingIcon.isHidden = true
        playingIcon.translatesAutoresizingMaskIntoConstraints = false

        spinner.style = .spinning
        spinner.controlSize = .small
        spinner.appearance = NSAppearance(named: .darkAqua)
        spinner.isDisplayedWhenStopped = false
        spinner.translatesAutoresizingMaskIntoConstraints = false

        titleField.font = .systemFont(ofSize: 13)
        titleField.lineBreakMode = .byTruncatingTail
        titleField.cell?.truncatesLastVisibleLine = true
        titleField.translatesAutoresizingMaskIntoConstraints = false
        titleField.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        thumbContainer.addSubview(placeholderView)
        thumbContainer.addSubview(thumbView)
        scrimView.addSubview(playingIcon)
        scrimView.addSubview(spinner)
        thumbContainer.addSubview(scrimView)
        addSubview(thumbContainer)
        addSubview(titleField)

        NSLayoutConstraint.activate([
            thumbContainer.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 2),
            thumbContainer.centerYAnchor.constraint(equalTo: centerYAnchor),
            thumbContainer.widthAnchor.constraint(equalToConstant: Self.thumbPoints),
            thumbContainer.heightAnchor.constraint(equalToConstant: Self.thumbPoints),

            placeholderView.centerXAnchor.constraint(equalTo: thumbContainer.centerXAnchor),
            placeholderView.centerYAnchor.constraint(equalTo: thumbContainer.centerYAnchor),

            thumbView.leadingAnchor.constraint(equalTo: thumbContainer.leadingAnchor),
            thumbView.trailingAnchor.constraint(equalTo: thumbContainer.trailingAnchor),
            thumbView.topAnchor.constraint(equalTo: thumbContainer.topAnchor),
            thumbView.bottomAnchor.constraint(equalTo: thumbContainer.bottomAnchor),

            scrimView.leadingAnchor.constraint(equalTo: thumbContainer.leadingAnchor),
            scrimView.trailingAnchor.constraint(equalTo: thumbContainer.trailingAnchor),
            scrimView.topAnchor.constraint(equalTo: thumbContainer.topAnchor),
            scrimView.bottomAnchor.constraint(equalTo: thumbContainer.bottomAnchor),

            playingIcon.centerXAnchor.constraint(equalTo: scrimView.centerXAnchor),
            playingIcon.centerYAnchor.constraint(equalTo: scrimView.centerYAnchor),

            spinner.centerXAnchor.constraint(equalTo: scrimView.centerXAnchor),
            spinner.centerYAnchor.constraint(equalTo: scrimView.centerYAnchor),

            titleField.leadingAnchor.constraint(equalTo: thumbContainer.trailingAnchor, constant: 10),
            titleField.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -4),
            titleField.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])

        updateAppearance()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        updateAppearance()
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        loadGeneration &+= 1
        loadTask?.cancel()
        loadTask = nil
        currentTrackKey = ""
        currentScale = 0
        isPlaying = false
        isStarting = false
        thumbView.image = nil
        placeholderView.isHidden = false
        scrimView.isHidden = true
        playingIcon.isHidden = true
        spinner.stopAnimation(nil)
    }

    func updatePalette(_ palette: SongThemePalette) {
        self.palette = palette
        updateAppearance()
    }

    private func updateAppearance() {
        let emphasized = backgroundStyle == .emphasized
        titleField.font = .systemFont(ofSize: 13, weight: isPlaying ? .semibold : .regular)
        if emphasized {
            titleField.textColor = .alternateSelectedControlTextColor
            placeholderView.contentTintColor = NSColor.alternateSelectedControlTextColor.withAlphaComponent(0.85)
        } else {
            titleField.textColor = isPlaying
                ? (palette.accentSoft ?? .controlAccentColor)
                : (palette.text ?? .labelColor)
            placeholderView.contentTintColor = palette.muted ?? .secondaryLabelColor
        }

        let hasImage = thumbView.image != nil
        effectiveAppearance.performAsCurrentDrawingAppearance {
            if hasImage {
                thumbContainer.layer?.backgroundColor = NSColor.clear.cgColor
            } else if emphasized {
                thumbContainer.layer?.backgroundColor = NSColor.alternateSelectedControlTextColor.withAlphaComponent(0.18).cgColor
            } else {
                thumbContainer.layer?.backgroundColor = NSColor.quaternaryLabelColor.cgColor
            }
        }
    }

    func configure(track: Track, isPlaying: Bool, isStarting: Bool, palette: SongThemePalette) {
        self.isPlaying = isPlaying
        self.isStarting = isStarting
        self.palette = palette

        titleField.stringValue = track.title
        if isStarting {
            scrimView.isHidden = false
            playingIcon.isHidden = true
            spinner.startAnimation(nil)
        } else if isPlaying {
            scrimView.isHidden = false
            playingIcon.isHidden = false
            spinner.stopAnimation(nil)
        } else {
            scrimView.isHidden = true
            playingIcon.isHidden = true
            spinner.stopAnimation(nil)
        }
        updateAppearance()

        let scale = max(1, window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2)
        if currentTrackKey == track.key, currentScale == scale, (thumbView.image != nil || !track.hasArtwork) {
            return
        }
        currentTrackKey = track.key
        currentScale = scale
        loadGeneration &+= 1
        let gen = loadGeneration
        loadTask?.cancel()
        loadTask = nil

        guard track.hasArtwork else {
            thumbView.image = nil
            placeholderView.isHidden = false
            updateAppearance()
            return
        }
        let ref = track.artwork
        let targetPixels = Self.thumbPoints * scale
        if let cached = ArtworkStore.shared.cached(
            for: ref, hq: false, pixels: targetPixels, scale: scale,
            bakedRadius: Self.thumbRadius, bakedCircle: false
        ) {
            thumbView.image = cached
            placeholderView.isHidden = true
            updateAppearance()
            return
        }
        thumbView.image = nil
        placeholderView.isHidden = false
        updateAppearance()
        loadTask = Task { @MainActor [weak self] in
            let image = await ArtworkStore.shared.image(
                for: ref, hq: false, pixels: targetPixels, scale: scale, api: Daemon.shared.api,
                bakedRadius: Self.thumbRadius, bakedCircle: false
            )
            guard let self, !Task.isCancelled, self.loadGeneration == gen else { return }
            if let image {
                self.thumbView.image = image
                self.placeholderView.isHidden = true
                self.updateAppearance()
            }
        }
    }
}

private final class SongTextTableCell: NSTableCellView {
    private let label = NSTextField(labelWithString: "")
    private var palette = SongThemePalette([:])

    override var backgroundStyle: NSView.BackgroundStyle {
        didSet { updateAppearance() }
    }

    init(identifier: NSUserInterfaceItemIdentifier, alignment: NSTextAlignment, monospaced: Bool) {
        super.init(frame: .zero)
        self.identifier = identifier
        label.alignment = alignment
        label.font = monospaced
            ? .monospacedDigitSystemFont(ofSize: 12, weight: .regular)
            : .systemFont(ofSize: 13)
        label.lineBreakMode = .byTruncatingTail
        label.cell?.truncatesLastVisibleLine = true
        label.translatesAutoresizingMaskIntoConstraints = false
        addSubview(label)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 4),
            label.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -4),
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        updateAppearance()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func updatePalette(_ palette: SongThemePalette) {
        self.palette = palette
        updateAppearance()
    }

    private func updateAppearance() {
        if backgroundStyle == .emphasized {
            label.textColor = NSColor.alternateSelectedControlTextColor.withAlphaComponent(0.88)
        } else {
            label.textColor = palette.muted ?? .secondaryLabelColor
        }
    }

    func configure(text: String, accessibilityLabel: String? = nil, palette: SongThemePalette) {
        self.palette = palette
        label.stringValue = text
        label.setAccessibilityLabel(accessibilityLabel ?? text)
        updateAppearance()
    }
}

private final class SongFavoriteTableCell: NSTableCellView {
    private static let filledHeart: NSImage? = {
        let config = NSImage.SymbolConfiguration(pointSize: 12, weight: .medium)
        return NSImage(systemSymbolName: "heart.fill", accessibilityDescription: nil)?
            .withSymbolConfiguration(config)
    }()
    private static let emptyHeart: NSImage? = {
        let config = NSImage.SymbolConfiguration(pointSize: 12, weight: .medium)
        return NSImage(systemSymbolName: "heart", accessibilityDescription: nil)?
            .withSymbolConfiguration(config)
    }()

    private let button = NSButton()
    private var trackKey = ""
    private var isFavorite = false
    private var palette = SongThemePalette([:])
    private var onToggle: ((String, Bool) -> Void)?

    override var backgroundStyle: NSView.BackgroundStyle {
        didSet { updateAppearance() }
    }

    init(identifier: NSUserInterfaceItemIdentifier) {
        super.init(frame: .zero)
        self.identifier = identifier
        button.isBordered = false
        button.bezelStyle = .inline
        button.imagePosition = .imageOnly
        button.target = self
        button.action = #selector(pressed)
        button.translatesAutoresizingMaskIntoConstraints = false
        addSubview(button)
        NSLayoutConstraint.activate([
            button.centerXAnchor.constraint(equalTo: centerXAnchor),
            button.centerYAnchor.constraint(equalTo: centerYAnchor),
            button.widthAnchor.constraint(equalToConstant: 24),
            button.heightAnchor.constraint(equalToConstant: 24),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    func updatePalette(_ palette: SongThemePalette) {
        self.palette = palette
        updateAppearance()
    }

    private func updateAppearance() {
        if backgroundStyle == .emphasized {
            button.contentTintColor = isFavorite
                ? .alternateSelectedControlTextColor
                : NSColor.alternateSelectedControlTextColor.withAlphaComponent(0.55)
        } else {
            button.contentTintColor = isFavorite
                ? (palette.highlight ?? .systemPink)
                : (palette.muted ?? .secondaryLabelColor).withAlphaComponent(0.35)
        }
    }

    func configure(key: String, favorite: Bool, palette: SongThemePalette, onToggle: @escaping (String, Bool) -> Void) {
        self.trackKey = key
        self.isFavorite = favorite
        self.palette = palette
        self.onToggle = onToggle
        button.image = favorite ? Self.filledHeart : Self.emptyHeart
        button.setAccessibilityLabel(favorite ? String(localized: "Remove from Favorites") : String(localized: "Add to Favorites"))
        updateAppearance()
    }

    @objc private func pressed() {
        guard !trackKey.isEmpty else { return }
        onToggle?(trackKey, !isFavorite)
    }
}

extension Track: Identifiable {
    public var id: String { key }
}

/// A search field for a page's header. Escape clears it.
struct InlineSearchField: View {
    let placeholder: LocalizedStringKey
    @Binding var text: String

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "magnifyingglass")
                .font(.caption)
                .foregroundStyle(.secondary)
            TextField(placeholder, text: $text)
                .textFieldStyle(.plain)
                .onExitCommand {
                    if !text.isEmpty { text = "" }
                }
            if !text.isEmpty {
                Button {
                    text = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Clear")
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 5)
        .background(.quaternary.opacity(0.5), in: .rect(cornerRadius: 7, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .strokeBorder(.primary.opacity(0.08), lineWidth: 0.5)
        }
    }
}

private struct AlbumsBrowser: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private nonisolated static let pageSize: UInt32 = 120

    @State private var albums: [Album]?
    @State private var total: UInt32 = 0
    @State private var loadingInitial = false
    @State private var loadingMore = false
    /// Counts first pages, so a later page read for an earlier listing is dropped.
    @State private var loads = 0
    @State private var error: String?
    @State private var letters: [Kopuz_V1_LetterOffset] = []
    @State private var jumping: Task<Void, Never>?
    @State private var gridWidth: CGFloat = 760
    @State private var tileTextHeight: CGFloat = 40
    @State private var gridHover = ShelfHover()
    @State private var attempt = 0
    @SceneStorage("albums.sort") private var sort: AlbumSort = .artist

    enum AlbumSort: String, CaseIterable, Identifiable {
        case title, artist, year, added

        var id: Self { self }

        var label: LocalizedStringKey {
            switch self {
            case .title: "Title"
            case .artist: "Artist"
            case .year: "Year"
            case .added: "Recently Added"
            }
        }

        var supportsLetters: Bool {
            self == .artist || self == .title
        }

        var order: Kopuz_V1_AlbumOrder {
            .with {
                switch self {
                case .title: $0.field = .title
                case .artist: $0.field = .artist
                case .year:
                    $0.field = .year
                    $0.descending = true
                case .added:
                    $0.field = .recentlyAdded
                    $0.descending = true
                }
            }
        }
    }

    private var hasMore: Bool {
        guard let albums else { return false }
        return albums.count < Int(total)
    }

    var body: some View {
        let layout = GridMetrics.layout(in: gridWidth, min: 150, max: 210, spacing: 18)
        Color.clear
            .overlay {
                ScrollViewReader { proxy in
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            Color.clear.frame(height: 0).id("albums-top")
                            if let albums, !albums.isEmpty {
                                GridStrip(count: counted(max(total, UInt32(albums.count)), "album"), loading: loadingInitial || loadingMore) {
                                    LetterMenu(letters: letters) { index in
                                        jumping?.cancel()
                                        jumping = Task { await jump(to: index, proxy: proxy) }
                                    }
                                    Picker("Sort By", selection: $sort) {
                                        ForEach(AlbumSort.allCases) { option in
                                            Text(option.label).tag(option)
                                        }
                                    }
                                    .labelsHidden()
                                    .pickerStyle(.menu)
                                    .fixedSize()
                                    .help("Sort By")
                                }
                            }
                            Loadable(
                                value: albums,
                                error: error,
                                isEmpty: \.isEmpty,
                                empty: ("No Albums", "square.stack"),
                                retry: {
                                    error = nil
                                    attempt += 1
                                }
                            ) { albums in
                                LazyVGrid(columns: layout.columns, alignment: .leading, spacing: 24) {
                                    ForEach(Array(albums.enumerated()), id: \.element.id) { index, album in
                                        Tile(
                                            title: album.title,
                                            subtitle: album.artist.isEmpty ? " " : album.artist,
                                            artwork: album.hasArtwork ? album.artwork : nil,
                                            target: .album(album.id),
                                            play: { Playback.shared.play(.album(album.id), .album(album.id), at: 0) },
                                            open: { shell.open(.album(id: album.id, title: album.title)) },
                                            width: layout.tileWidth,
                                            shelfHover: gridHover,
                                            shelfIndex: index,
                                            lazyMenu: { AnyView(AlbumMenu(id: album.id, title: album.title)) }
                                        )
                                    }
                                }
                                .frame(width: layout.totalWidth, alignment: .leading)
                                .background(alignment: .topLeading) {
                                    TileTextHeightProbe(hasSubtitle: true, height: $tileTextHeight)
                                }
                                .gridHover(
                                    gridHover,
                                    columns: layout.count,
                                    itemWidth: layout.tileWidth,
                                    itemHeight: layout.tileWidth + tileTextHeight,
                                    spacing: layout.spacing,
                                    rowSpacing: 24,
                                    count: albums.count,
                                    onTap: { index in
                                        guard albums.indices.contains(index) else { return }
                                        let album = albums[index]
                                        shell.open(.album(id: album.id, title: album.title))
                                    },
                                    menu: { index in
                                        guard albums.indices.contains(index) else { return AnyView(EmptyView()) }
                                        let album = albums[index]
                                        return AnyView(Group {
                                            AlbumMenu(id: album.id, title: album.title)
                                            if album.hasArtwork {
                                                PictureItems(ref: album.artwork, name: album.title)
                                            }
                                        })
                                    }
                                )
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(.horizontal, 28)
                                .padding(.top, 4)

                                if hasMore {
                                    ProgressView()
                                        .controlSize(.small)
                                        .frame(maxWidth: .infinity)
                                        .padding(.vertical, 16)
                                        .whileVisible("albums-\(sort.rawValue)-\(albums.count)-\(loads)") {
                                            await loadMore()
                                        }
                                }
                            }
                        }
                        .padding(.bottom, 24)
                    }
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { if $0 > 0 { gridWidth = $0 } }
                    .onChange(of: sort) {
                        proxy.scrollTo("albums-top", anchor: .top)
                    }
                }
            }
            .onChange(of: daemon.activeSource?.id) {
                albums = nil
                total = 0
                letters = []
                error = nil
            }
            .task(id: "\(daemon.activeSource?.id ?? "")|\(daemon.generation(.albums))|\(sort.rawValue)|\(attempt)") {
                await loadInitial()
            }
    }

    private func loadInitial() async {
        guard let api = daemon.api else { return }
        let currentSort = sort
        loadingInitial = true
        defer { loadingInitial = false }
        if !currentSort.supportsLetters { letters = [] }
        do {
            async let firstPage = api.getAlbums(.with {
                $0.query.sort = [currentSort.order]
                $0.page.offset = 0
                $0.page.limit = Self.pageSize
            })
            async let letterIndex: Kopuz_V1_LetterIndex? = currentSort.supportsLetters
                ? (try? await api.getAlbumLetters(.with { $0.sort = [currentSort.order] }))
                : nil
            let page = try await firstPage
            let resolvedLetters = await letterIndex
            guard !Task.isCancelled, sort == currentSort else { return }
            loads += 1
            loadingMore = false
            albums = page.albums
            total = page.total
            letters = resolvedLetters?.letters ?? []
            error = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                if albums == nil { self.error = Daemon.describe(error) }
                else { daemon.raise(Notice(level: .error, text: Daemon.describe(error))) }
            }
        }
    }

    private func loadMore() async {
        guard !loadingInitial, !loadingMore, hasMore, let current = albums, let api = daemon.api else { return }
        let currentSort = sort
        loadingMore = true
        let load = loads
        defer { if load == loads { loadingMore = false } }
        do {
            let answer = try await api.getAlbums(.with {
                $0.query.sort = [currentSort.order]
                $0.page.offset = UInt32(current.count)
                $0.page.limit = Self.pageSize
            })
            guard !Task.isCancelled, sort == currentSort, load == loads else { return }
            total = answer.total
            if answer.albums.isEmpty {
                total = UInt32(current.count)
                return
            }
            let seen = Set(current.map(\.id))
            let fresh = answer.albums.filter { !seen.contains($0.id) }
            if fresh.isEmpty {
                total = UInt32(current.count)
            } else {
                albums = current + fresh
            }
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
            }
        }
    }

    private func jump(to index: Int, proxy: ScrollViewProxy) async {
        guard let api = daemon.api else { return }
        let currentSort = sort
        let load = loads
        while let current = albums, current.count <= index, current.count < Int(total) {
            let needed = min(Self.pageSize * 3, UInt32(index - current.count) + Self.pageSize)
            do {
                let answer = try await api.getAlbums(.with {
                    $0.query.sort = [currentSort.order]
                    $0.page.offset = UInt32(current.count)
                    $0.page.limit = needed
                })
                guard !Task.isCancelled, sort == currentSort, load == loads else { return }
                total = answer.total
                guard !answer.albums.isEmpty else { break }
                let seen = Set(current.map(\.id))
                let fresh = answer.albums.filter { !seen.contains($0.id) }
                guard !fresh.isEmpty else { break }
                albums = current + fresh
            } catch {
                break
            }
        }
        guard !Task.isCancelled, let loaded = albums, loaded.indices.contains(index) else { return }
        proxy.scrollTo(loaded[index].id, anchor: .top)
    }
}

private struct ArtistsBrowser: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private nonisolated static let pageSize: UInt32 = 120

    @State private var artists: [Artist]?
    @State private var total: UInt32 = 0
    @State private var loadingInitial = false
    @State private var loadingMore = false
    /// Counts first pages, so a later page read for an earlier listing is dropped.
    @State private var loads = 0
    @State private var error: String?
    @State private var letters: [Kopuz_V1_LetterOffset] = []
    @State private var jumping: Task<Void, Never>?
    @State private var gridWidth: CGFloat = 760
    @State private var tileTextHeight: CGFloat = 40
    @State private var gridHover = ShelfHover()
    @State private var attempt = 0
    @SceneStorage("artists.sort") private var sort: ArtistSort = .name

    enum ArtistSort: String, CaseIterable, Identifiable {
        case name, songs, albums

        var id: Self { self }

        var label: LocalizedStringKey {
            switch self {
            case .name: "Name"
            case .songs: "Most Songs"
            case .albums: "Most Albums"
            }
        }

        var supportsLetters: Bool { self == .name }

        var order: Kopuz_V1_ArtistOrder {
            .with {
                switch self {
                case .name: $0.field = .name
                case .songs:
                    $0.field = .trackCount
                    $0.descending = true
                case .albums:
                    $0.field = .albumCount
                    $0.descending = true
                }
            }
        }
    }

    private var hasMore: Bool {
        guard let artists else { return false }
        return artists.count < Int(total)
    }

    var body: some View {
        let layout = GridMetrics.layout(in: gridWidth, min: 130, max: 180, spacing: 18)
        Color.clear
            .overlay {
                ScrollViewReader { proxy in
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            Color.clear.frame(height: 0).id("artists-top")
                            if let artists, !artists.isEmpty {
                                GridStrip(count: counted(max(total, UInt32(artists.count)), "artist"), loading: loadingInitial || loadingMore) {
                                    LetterMenu(letters: letters) { index in
                                        jumping?.cancel()
                                        jumping = Task { await jump(to: index, proxy: proxy) }
                                    }
                                    Picker("Sort By", selection: $sort) {
                                        ForEach(ArtistSort.allCases) { option in
                                            Text(option.label).tag(option)
                                        }
                                    }
                                    .labelsHidden()
                                    .pickerStyle(.menu)
                                    .fixedSize()
                                    .help("Sort By")
                                }
                            }
                            Loadable(
                                value: artists,
                                error: error,
                                isEmpty: \.isEmpty,
                                empty: ("No Artists", "music.microphone"),
                                retry: {
                                    error = nil
                                    attempt += 1
                                }
                            ) { artists in
                                LazyVGrid(columns: layout.columns, alignment: .leading, spacing: 24) {
                                    ForEach(Array(artists.enumerated()), id: \.element.key) { index, artist in
                                        Tile(
                                            title: artist.name,
                                            subtitle: counted(artist.trackCount, "song"),
                                            artwork: artist.hasArtwork ? artist.artwork : nil,
                                            symbol: "music.microphone",
                                            round: true,
                                            target: .artist(artist.key),
                                            play: { Playback.shared.play(.artist(artist.key)) },
                                            open: { shell.open(.artist(key: artist.key, name: artist.name)) },
                                            width: layout.tileWidth,
                                            shelfHover: gridHover,
                                            shelfIndex: index,
                                            lazyMenu: { AnyView(ArtistMenu(key: artist.key, name: artist.name)) }
                                        )
                                    }
                                }
                                .frame(width: layout.totalWidth, alignment: .leading)
                                .background(alignment: .topLeading) {
                                    TileTextHeightProbe(hasSubtitle: true, height: $tileTextHeight)
                                }
                                .gridHover(
                                    gridHover,
                                    columns: layout.count,
                                    itemWidth: layout.tileWidth,
                                    itemHeight: layout.tileWidth + tileTextHeight,
                                    spacing: layout.spacing,
                                    rowSpacing: 24,
                                    count: artists.count,
                                    onTap: { index in
                                        guard artists.indices.contains(index) else { return }
                                        let artist = artists[index]
                                        shell.open(.artist(key: artist.key, name: artist.name))
                                    },
                                    menu: { index in
                                        guard artists.indices.contains(index) else { return AnyView(EmptyView()) }
                                        let artist = artists[index]
                                        return AnyView(Group {
                                            ArtistMenu(key: artist.key, name: artist.name)
                                            if artist.hasArtwork {
                                                PictureItems(ref: artist.artwork, name: artist.name)
                                            }
                                        })
                                    }
                                )
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(.horizontal, 28)
                                .padding(.top, 4)

                                if hasMore {
                                    ProgressView()
                                        .controlSize(.small)
                                        .frame(maxWidth: .infinity)
                                        .padding(.vertical, 16)
                                        .whileVisible("artists-\(sort.rawValue)-\(artists.count)-\(loads)") {
                                            await loadMore()
                                        }
                                }
                            }
                        }
                        .padding(.bottom, 24)
                    }
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { if $0 > 0 { gridWidth = $0 } }
                    .onChange(of: sort) {
                        proxy.scrollTo("artists-top", anchor: .top)
                    }
                }
            }
            .onChange(of: daemon.activeSource?.id) {
                artists = nil
                total = 0
                letters = []
                error = nil
            }
            .task(id: "\(daemon.activeSource?.id ?? "")|\(daemon.generation(.artists))|\(sort.rawValue)|\(attempt)") {
                await loadInitial()
            }
    }

    private func loadInitial() async {
        guard let api = daemon.api else { return }
        let currentSort = sort
        loadingInitial = true
        defer { loadingInitial = false }
        if !currentSort.supportsLetters { letters = [] }
        do {
            async let firstPage = api.getArtists(.with {
                $0.query.sort = [currentSort.order]
                $0.page.offset = 0
                $0.page.limit = Self.pageSize
            })
            async let letterIndex: Kopuz_V1_LetterIndex? = currentSort.supportsLetters
                ? (try? await api.getArtistLetters(.with { $0.sort = [currentSort.order] }))
                : nil
            let page = try await firstPage
            let resolvedLetters = await letterIndex
            guard !Task.isCancelled, sort == currentSort else { return }
            loads += 1
            loadingMore = false
            artists = page.artists
            total = page.total
            letters = resolvedLetters?.letters ?? []
            error = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                if artists == nil { self.error = Daemon.describe(error) }
                else { daemon.raise(Notice(level: .error, text: Daemon.describe(error))) }
            }
        }
    }

    private func loadMore() async {
        guard !loadingInitial, !loadingMore, hasMore, let current = artists, let api = daemon.api else { return }
        let currentSort = sort
        loadingMore = true
        let load = loads
        defer { if load == loads { loadingMore = false } }
        do {
            let answer = try await api.getArtists(.with {
                $0.query.sort = [currentSort.order]
                $0.page.offset = UInt32(current.count)
                $0.page.limit = Self.pageSize
            })
            guard !Task.isCancelled, sort == currentSort, load == loads else { return }
            total = answer.total
            if answer.artists.isEmpty {
                total = UInt32(current.count)
                return
            }
            let seen = Set(current.map(\.key))
            let fresh = answer.artists.filter { !seen.contains($0.key) }
            if fresh.isEmpty {
                total = UInt32(current.count)
            } else {
                artists = current + fresh
            }
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
            }
        }
    }

    private func jump(to index: Int, proxy: ScrollViewProxy) async {
        guard let api = daemon.api else { return }
        let currentSort = sort
        let load = loads
        while let current = artists, current.count <= index, current.count < Int(total) {
            let needed = min(Self.pageSize * 3, UInt32(index - current.count) + Self.pageSize)
            do {
                let answer = try await api.getArtists(.with {
                    $0.query.sort = [currentSort.order]
                    $0.page.offset = UInt32(current.count)
                    $0.page.limit = needed
                })
                guard !Task.isCancelled, sort == currentSort, load == loads else { return }
                total = answer.total
                guard !answer.artists.isEmpty else { break }
                let seen = Set(current.map(\.key))
                let fresh = answer.artists.filter { !seen.contains($0.key) }
                guard !fresh.isEmpty else { break }
                artists = current + fresh
            } catch {
                break
            }
        }
        guard !Task.isCancelled, let loaded = artists, loaded.indices.contains(index) else { return }
        proxy.scrollTo(loaded[index].key, anchor: .top)
    }
}

struct PlaylistsPage: View {
    private var daemon: Daemon { .shared }
    var folderID: String? = nil

    var body: some View {
        let folder = daemon.folders.first { $0.id == folderID }
        let title = folderID == nil ? fluent("playlists") : (folder?.name ?? String(localized: "Folder"))
        PlaylistsBrowser(folderID: folderID, embedded: false)
            .navigationTitle(title)
    }
}

private struct PlaylistsBrowser: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let folderID: String?
    let embedded: Bool
    @State private var gridWidth: CGFloat = 760
    @State private var tileTextHeight: CGFloat = 40
    @State private var gridHover = ShelfHover()

    var body: some View {
        let folder = daemon.folders.first { $0.id == folderID }
        let filed = Set(daemon.folders.flatMap(\.playlistIds))
        let members = Set(folder?.playlistIds ?? [])
        let playlists = daemon.playlists.filter { playlist in
            if folderID != nil { return members.contains(playlist.id) }
            return !filed.contains(playlist.id)
        }
        let showFolders = folderID == nil && !daemon.folders.isEmpty
        let title = folderID == nil ? fluent("playlists") : (folder?.name ?? String(localized: "Folder"))
        let layout = GridMetrics.layout(in: gridWidth, min: 150, max: 210, spacing: 18)

        Color.clear
            .overlay {
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        if !embedded {
                            PageHeader(verbatim: title) {
                                headerControls(folder: folder)
                            }
                        } else if folderID == nil, hasCreationActions {
                            GridStrip(count: playlists.isEmpty ? nil : counted(playlists.count, "playlist")) {
                                creationMenu
                            }
                        } else if !playlists.isEmpty {
                            GridStrip(count: counted(playlists.count, "playlist")) { EmptyView() }
                        }

                        if showFolders {
                            LazyVGrid(columns: [GridItem(.adaptive(minimum: 200), spacing: 12)], alignment: .leading, spacing: 12) {
                                ForEach(daemon.folders, id: \.id) { folder in
                                    FolderGridCard(title: folder.name, tooltip: folder.name) {
                                        shell.open(.playlistFolder(folder.id))
                                    }
                                    .contextMenu { FolderMenu(folder: folder) }
                                }
                            }
                            .padding(.horizontal, 28)
                            .padding(.vertical, 14)
                        }

                        if !embedded, !playlists.isEmpty {
                            GridStrip(count: counted(playlists.count, "playlist")) { EmptyView() }
                        }

                        if !playlists.isEmpty {
                            LazyVGrid(columns: layout.columns, alignment: .leading, spacing: 24) {
                                ForEach(Array(playlists.enumerated()), id: \.element.id) { index, playlist in
                                    Tile(
                                        title: playlist.name,
                                        subtitle: counted(playlist.trackKeys.count, "song"),
                                        artwork: playlist.hasArtwork ? playlist.artwork : nil,
                                        symbol: "music.note.list",
                                        target: .playlist(playlist.id),
                                        play: { Playback.shared.play(.playlist(playlist.id), .playlist(playlist.id), at: 0) },
                                        open: { shell.open(.playlist(playlist.id)) },
                                        width: layout.tileWidth,
                                        shelfHover: gridHover,
                                        shelfIndex: index,
                                        lazyMenu: { AnyView(PlaylistActions(playlist: playlist)) }
                                    )
                                }
                            }
                            .frame(width: layout.totalWidth, alignment: .leading)
                            .background(alignment: .topLeading) {
                                TileTextHeightProbe(hasSubtitle: true, height: $tileTextHeight)
                            }
                            .gridHover(
                                gridHover,
                                columns: layout.count,
                                itemWidth: layout.tileWidth,
                                itemHeight: layout.tileWidth + tileTextHeight,
                                spacing: layout.spacing,
                                rowSpacing: 24,
                                count: playlists.count,
                                onTap: { index in
                                    guard playlists.indices.contains(index) else { return }
                                    shell.open(.playlist(playlists[index].id))
                                },
                                menu: { index in
                                    guard playlists.indices.contains(index) else { return AnyView(EmptyView()) }
                                    let playlist = playlists[index]
                                    return AnyView(Group {
                                        PlaylistActions(playlist: playlist)
                                        if playlist.hasArtwork {
                                            PictureItems(ref: playlist.artwork, name: playlist.name)
                                        }
                                    })
                                }
                            )
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 28)
                            .padding(.top, 4)
                        } else if !showFolders {
                            Loadable(
                                value: playlists,
                                error: nil,
                                isEmpty: \.isEmpty,
                                empty: (folderID == nil ? "No Playlists" : "Empty Folder", "music.note.list"),
                                emptyDescription: folderID == nil
                                    ? "Playlists you create or import show up here."
                                    : "Move playlists here from their menu."
                            ) { _ in EmptyView() }
                        }
                    }
                    .padding(.bottom, 24)
                }
                .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { if $0 > 0 { gridWidth = $0 } }
            }
    }

    private var hasCreationActions: Bool {
        daemon.capabilities.folders || daemon.capabilities.playlists != .none
    }

    @ViewBuilder
    private func headerControls(folder: Kopuz_V1_PlaylistFolderInfo?) -> some View {
        if let folder {
            MoreActionsMenu { FolderMenu(folder: folder) }
        } else if folderID == nil, hasCreationActions {
            creationMenu
        }
    }

    private var creationMenu: some View {
        Menu {
            if daemon.capabilities.playlists != .none {
                Button("New Playlist…", systemImage: "plus") { shell.prompt = .newPlaylist([]) }
                Button("Import Playlist…", systemImage: "square.and.arrow.down") { shell.importingPlaylist = true }
            }
            if daemon.capabilities.folders {
                if daemon.capabilities.playlists != .none { Divider() }
                Button("New Folder…", systemImage: "folder.badge.plus") {
                    shell.folderPrompt = .new(moving: nil)
                }
            }
        } label: {
            Label("New", systemImage: "plus")
        }
        .menuStyle(.button)
        .chromeButton()
        .fixedSize()
        .help("Create or Import Playlist")
    }
}

struct FolderGridCard: View {
    let title: String
    var tooltip: String
    let action: () -> Void

    var body: some View {
        let card = Button(action: action) {
            Label {
                Text(title)
            } icon: {
                Image(systemName: "folder.fill").foregroundStyle(.tint)
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
            .contentCard(radius: 12)
        }
        .buttonStyle(TilePressStyle())
        if tooltip != title && !tooltip.isEmpty {
            card.help(tooltip)
        } else {
            card
        }
    }
}

struct FavoritesPage: View {
    private var daemon: Daemon { .shared }
    private static let filter = Kopuz_V1_TrackFilter.with { $0.favorite = true }
    private nonisolated static let pageSize: UInt32 = 150

    @State private var tracks: [Track]?
    @State private var total: UInt32 = 0
    @State private var loadingMore = false
    /// Counts first pages, so a later page read for an earlier listing is dropped.
    @State private var loads = 0
    @State private var error: String?
    @State private var attempt = 0

    private var hasMore: Bool {
        guard let tracks else { return false }
        return tracks.count < Int(total)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageHeader(verbatim: fluent("favorites")) {
                    if let tracks, !tracks.isEmpty {
                        PlayButtons(
                            target: .library(Self.filter),
                            play: { Playback.shared.play(.library(Self.filter)) },
                            shuffle: { Playback.shared.play(.library(Self.filter), shuffle: true) }
                        )
                    }
                }
                if let tracks, !tracks.isEmpty {
                    GridStrip(count: counted(max(total, UInt32(tracks.count)), "song"), loading: loadingMore) { EmptyView() }
                }
                Loadable(
                    value: tracks,
                    error: error,
                    isEmpty: \.isEmpty,
                    empty: ("No Favorites", "heart"),
                    emptyDescription: "Songs you mark with the heart show up here.",
                    retry: {
                        error = nil
                        attempt += 1
                    }
                ) { tracks in
                    TrackRows(
                        tracks: tracks,
                        separators: true,
                        deletable: daemon.capabilities.deleteFromDisk
                    ) {
                        Playback.shared.play(row: $0, of: tracks, from: .with { $0.filter = Self.filter })
                    }
                    .padding(.horizontal, 18)
                    .padding(.top, 4)

                    if hasMore {
                        ProgressView()
                            .controlSize(.small)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 14)
                            .whileVisible("favorites-\(tracks.count)-\(loads)") {
                                await loadMore()
                            }
                    }
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(fluent("favorites"))
        .onChange(of: daemon.activeSource?.id) {
            tracks = nil
            total = 0
            error = nil
        }
        .task(id: "\(daemon.activeSource?.id ?? "")|\(daemon.generation(.favorites))|\(daemon.generation(.tracks))|\(attempt)") {
            await loadInitial()
        }
    }

    private func loadInitial() async {
        guard let api = daemon.api else { return }
        do {
            let answer = try await api.getTracks(.with {
                $0.filter = Self.filter
                $0.page.offset = 0
                $0.page.limit = Self.pageSize
            })
            guard !Task.isCancelled else { return }
            loads += 1
            loadingMore = false
            tracks = answer.items
            total = answer.total
            error = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error), tracks == nil {
                self.error = Daemon.describe(error)
            }
        }
    }

    private func loadMore() async {
        guard !loadingMore, hasMore, let current = tracks, let api = daemon.api else { return }
        loadingMore = true
        let load = loads
        defer { if load == loads { loadingMore = false } }
        do {
            let answer = try await api.getTracks(.with {
                $0.filter = Self.filter
                $0.page.offset = UInt32(current.count)
                $0.page.limit = Self.pageSize
            })
            guard !Task.isCancelled, load == loads else { return }
            total = answer.total
            let seen = Set(current.map(\.key))
            let fresh = answer.items.filter { !seen.contains($0.key) }
            if fresh.isEmpty {
                total = UInt32(current.count)
            } else {
                tracks = current + fresh
            }
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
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
        ViewThatFits(in: .horizontal) {
            buttons(labelled: true)
            buttons(labelled: false)
        }
    }

    private func buttons(labelled: Bool) -> some View {
        let state = playback.state(of: target)
        let shuffling = playback.state(of: target, shuffle: true) == .loading
        return HStack(spacing: ActionMetrics.spacing) {
            Button {
                playback.press(target, start: play)
            } label: {
                if labelled { PlayLabel(state: state) } else { PlayGlyph(state: state) }
            }
            .chromeButton(prominent: true, circle: !labelled)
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
            .chromeButton(circle: !labelled)
            .help("Shuffle")
            .accessibilityLabel("Shuffle")
        }
    }
}

/// The count and controls above a library grid, aligned with the grid's own margin.
private struct GridStrip<Controls: View>: View {
    let count: String?
    var loading = false
    @ViewBuilder var controls: Controls

    var body: some View {
        HStack(spacing: 8) {
            if let count {
                Text(count)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            if loading {
                ProgressView().controlSize(.small)
            }
            Spacer(minLength: 4)
            controls
        }
        .padding(.horizontal, 28)
        .padding(.vertical, 8)
    }
}

private struct LetterMenu: View {
    let letters: [Kopuz_V1_LetterOffset]
    let jump: (Int) -> Void

    var body: some View {
        if !letters.isEmpty {
            ViewThatFits(in: .horizontal) {
                menu(iconOnly: false)
                menu(iconOnly: true)
            }
        }
    }

    private func menu(iconOnly: Bool) -> some View {
        Menu {
            ForEach(letters, id: \.letter) { item in
                Button(item.letter) { jump(Int(item.offset)) }
            }
        } label: {
            if iconOnly {
                Image(systemName: "textformat.abc")
            } else {
                Label("Jump to Letter", systemImage: "textformat.abc")
            }
        }
        .fixedSize()
        .help("Jump to Letter")
        .accessibilityLabel("Jump to Letter")
    }
}
