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

struct FavoritesPage: View {
    var body: some View {
        VStack(spacing: 0) {
            PageHeader("Favorites")
            SongsTable(.favorites)
        }
        .navigationTitle("Favorites")
    }
}

extension Track: Identifiable {
    public var id: String { key }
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
        return HStack(spacing: 10) {
            Button {
                playback.press(target, start: play)
            } label: {
                Group {
                    if labelled { PlayLabel(state: state) } else { PlayGlyph(state: state) }
                }
                .fontWeight(.semibold)
                .foregroundStyle(.primary)
            }
            .pageAction(prominent: true, circle: !labelled)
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
            .pageAction(circle: !labelled)
            .help("Shuffle")
            .accessibilityLabel("Shuffle")
        }
    }
}

struct SongsTable: View {
    enum Scope: String { case songs, favorites, listening }
    let scope: Scope
    private var daemon: Daemon { .shared }
    private var favorites: Bool { scope == .favorites }
    private var activity: Bool { scope == .listening }
    @State private var columns: SongColumns
    @WindowSetting private var field: SongField
    @WindowSetting private var descending: Bool
    @WindowSetting private var group: String
    @WindowSetting("library.compact") private var compact = false
    private var images: Bool { Preferences.shared.window.showRowImages }
    @State private var standaloneFilter = LibraryFilter()
    private var filterBinding: Binding<LibraryFilter> {
        scope == .songs ? Shell.shared.filter(for: .library) : $standaloneFilter
    }
    private var filter: LibraryFilter { filterBinding.wrappedValue }
    @State private var window: SongWindow?
    @State private var selection = Set<Int>()
    @State private var error: String?
    @State private var retry = 0
    @State private var loading = Set<Int>()
    @State private var narrow = false

    init(_ scope: Scope = .songs) {
        self.scope = scope
        let key = scope.rawValue
        _columns = State(initialValue: SongColumns("\(key).columns"))
        _field = WindowSetting(wrappedValue: scope == .favorites ? .liked : scope == .listening ? .plays : .added, "\(key).sort")
        _descending = WindowSetting(wrappedValue: scope != .favorites, "\(key).descending")
        _group = WindowSetting(wrappedValue: "", "\(key).group")
    }

    private var order: SongOrder { SongOrder(field: field, order: descending ? .reverse : .forward) }

    private var request: SongRequest {
        SongRequest(source: daemon.activeSource?.id, filter: order.query(filter, favorites: favorites),
                    sort: order, grouping: SongField(rawValue: group), genres: visible(.genre),
                    generation: daemon.generation(.tracks),
                    recents: field == .plays || field == .rating || visible(.plays) || visible(.rating) ? daemon.generation(.recents) : 0,
                    favorites: favorites || filter.favorites ? daemon.generation(.favorites) : 0, retry: retry)
    }

    private var sortOrder: Binding<[SongOrder]> {
        Binding(get: { [order] }, set: { orders in
            guard let first = orders.first else { return }
            if favorites, first.field == field, descending, first.order == .forward {
                arrange(.liked)
            } else {
                arrange(first.field, descending: first.order == .reverse)
            }
        })
    }

    private func arrange(_ new: SongField, descending: Bool = false) {
        if group != new.rawValue { group = "" }
        field = new
        self.descending = descending
    }

    private func visible(_ field: SongField) -> Bool {
        let visibility = columns.value[visibility: field.rawValue]
        return visibility == .automatic ? field.visible(activity: activity) : visibility == .visible
    }

    var body: some View {
        let request = request
        VStack(spacing: 0) {
            if !activity {
                LibraryFilterBar(filter: filterBinding, scope: favorites ? .favorites : .songs)
            }
            controls
            if let error {
                ContentUnavailableView {
                    Label("Couldn’t Load Songs", systemImage: "exclamationmark.triangle")
                } description: { Text(error) } actions: { Button("Retry") { retry += 1 } }
            } else if let window {
                if window.total == 0 {
                    EmptyLibrary(filter: filterBinding, favorites: favorites)
                } else {
                    table(window)
                        .disabled(window.request != request)
                        .opacity(window.request == request ? 1 : 0.55)
                }
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .onGeometryChange(for: Bool.self) { $0.size.width < 520 } action: { narrow = $0 }
        .task(id: request) { await load(request) }
    }

    private var controls: some View {
        HStack {
            if let window {
                Text(activity && field == .plays ? "Most Played Songs" : counted(window.total, "song"))
                    .foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 4)
            if !activity { LibraryRefresh(favorites: favorites) }
            if favorites, daemon.capabilities.hasFavoritesPlaylist {
                Button("Start Station", systemImage: "dot.radiowaves.left.and.right") {
                    daemon.play(.playlistRadio(daemon.capabilities.favoritesPlaylist))
                }.labelStyle(.iconOnly).help("Start Station")
            }
            Menu("Sort By", systemImage: "arrow.up.arrow.down") {
                Picker("Sort By", selection: Binding(get: { field }, set: { arrange($0) })) {
                    ForEach(SongField.allCases.filter { $0 != .liked || favorites }, id: \.self) { Text($0.rawValue).tag($0) }
                }
                if field != .liked {
                    Picker("Order", selection: $descending) {
                        Text("Ascending").tag(false)
                        Text("Descending").tag(true)
                    }
                }
            }
            .fixedSize().labelStyle(.iconOnly)
            Menu("View", systemImage: "slider.horizontal.3") {
                Picker("Group By", selection: Binding(get: { group }, set: { value in
                    group = value
                    if let new = SongField(rawValue: value) { arrange(new) }
                })) {
                    Text("None").tag("")
                    ForEach([SongField.album, .artist, .year], id: \.self) { Text($0.rawValue).tag($0.rawValue) }
                }
                Picker("Density", selection: $compact) {
                    Text("Comfortable").tag(false)
                    Text("Compact").tag(true)
                }
                Divider()
                ForEach(SongField.optionalColumns, id: \.self) { item in
                    Toggle(item.rawValue, isOn: Binding(get: { visible(item) }, set: { shown in
                        columns.value[visibility: item.rawValue] = shown ? .visible : .hidden
                    }))
                }
                Button("Reset Columns") { columns.value = .init() }
            }
            .fixedSize().labelStyle(.iconOnly)
            if let window, window.total > 0 {
                PlayButtons(target: target(window), play: { play(window) }, shuffle: { play(window, shuffle: true) })
                    .disabled(window.request != request)
            }
        }
        .padding(.horizontal, 28).padding(.vertical, 6)
    }

    private func target(_ window: SongWindow) -> PlayTarget {
        window.keys == nil ? .library(window.request.filter) : .songs("\(scope.rawValue):\(field.rawValue):\(descending):\(filter)")
    }

    private func play(_ window: SongWindow, row: Int? = nil, shuffle: Bool = false) {
        let list = target(window)
        let target = row.flatMap { window[$0] }.map { PlayTarget.track($0.track.key) } ?? list
        guard row == nil || row.flatMap({ window[$0] }) != nil else { return }
        if let keys = window.keys {
            Playback.shared.play(target, tracks: keys.indices.compactMap { window[$0]?.track }, at: row, shuffle: shuffle, list: list)
        } else {
            Playback.shared.play(target, .with { $0.filter = window.request.filter }, at: row, shuffle: shuffle)
        }
    }

    private func table(_ window: SongWindow) -> some View {
        let playing = Playback.shared.isCurrent(target(window)) ? daemon.track?.key : nil
        let starting = Playback.shared.startingTrack
        let favorites = daemon.favorites
        let narrow = narrow
        let covers = images && !compact
        let selected = selection
        return Table(of: LibrarySong.self, selection: $selection, sortOrder: sortOrder, columnCustomization: columns.binding) {
            TableColumn("Title", sortUsing: SongOrder(field: .title)) { song in
                if song.track.key.isEmpty {
                    RoundedRectangle(cornerRadius: 4).fill(.quaternary)
                        .frame(height: covers ? 28 : 16)
                        .onAppear { fetch(song.id, for: window.request) }
                } else {
                    SongTitle(song: song, covers: covers, narrow: narrow, current: playing == song.track.key,
                              starting: starting == song.track.key, play: { play(window, row: song.id) })
                }
            }
            .width(min: 140, ideal: 300, max: 600)
            .customizationID("title")
            .disabledCustomizationBehavior(.visibility)
            if !narrow {
                TableColumnForEach(SongField.optionalColumns, id: \.self) { column in
                    TableColumn(Text(column.rawValue), sortUsing: SongOrder(field: column)) { song in
                        SongValue(song: song, field: column)
                    }
                    .width(min: 60, ideal: column == .artist || column == .album ? 160 : 90, max: 600)
                    .customizationID(column.rawValue)
                    .defaultVisibility(column.visible(activity: activity) ? .visible : .hidden)
                }
            }
            TableColumn("") { song in
                if !song.track.key.isEmpty {
                    FavoriteButton(key: song.track.key, favorite: favorites.contains(song.track.key))
                        .buttonStyle(.plain)
                        .opacity(favorites.contains(song.track.key) ? 1 : 0.3)
                }
            }
            .width(24)
            .customizationID("favorite")
        } rows: {
            if window.groups.isEmpty {
                rows(0..<window.total, window: window)
            } else {
                ForEach(window.groups) { group in
                    Section(group.title) { rows(group.rows, window: window) }
                }
            }
        }
        .tableColumnHeaders(narrow ? .hidden : .visible)
        .contextMenu(forSelectionType: Int.self) { indexes in
            selectionMenu(indexes, window: window)
        } primaryAction: { indexes in
            if let index = indexes.min() { play(window, row: index) }
        }
        .onKeyPress(phases: .down) { key in
            guard let shortcut = TrackShortcut(key.key, modifiers: key.modifiers) else { return .ignored }
            guard !selected.isEmpty || shortcut == .selectAll else { return .ignored }
            switch shortcut {
            case .selectAll: selection = Set(0..<window.total)
            case .clear: selection.removeAll()
            case .play:
                if let index = selected.min() { play(window, row: index) }
            case .playNext, .enqueue:
                perform(selected, window: window) { daemon.enqueue($0, next: shortcut == .playNext) }
            case .favorite:
                perform(selected, window: window) { tracks in
                    let liked = tracks.allSatisfy { favorites.contains($0.key) }
                    for track in tracks { daemon.setFavorite(track.key, !liked) }
                }
            case .delete:
                guard daemon.capabilities.deleteFromDisk else { return .ignored }
                perform(selected, window: window) { daemon.confirmDelete($0) }
            }
            return .handled
        }
        .alternatingRowBackgrounds(.disabled)
        .scrollContentBackground(.hidden)
        .reportsTableScroll()
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if !selected.isEmpty {
                SelectionBar(count: selected.count, clear: { selection.removeAll() },
                             resolve: { try await resolve(selected, window: window) }) {
                    selectionMenu(selected, window: window)
                }
            }
        }
        .onChange(of: selection) { _, selected in
            guard selected.count < window.total else { return }
            for page in Set(selected.map { $0 / SongWindow.size }) where window.pages[page] == nil && !window.request.whole {
                fetch(page * SongWindow.size, for: window.request)
            }
        }
    }

    @TableRowBuilder<LibrarySong>
    private func rows(_ range: Range<Int>, window: SongWindow) -> some TableRowContent<LibrarySong> {
        ForEach(range, id: \.self) { index in
            let row = window[index] ?? LibrarySong(id: index, track: .init())
            TableRow(row).draggable(SongDragPayload(keys: row.track.key.isEmpty ? [] : [row.track.key]))
        }
    }

    @ViewBuilder private func selectionMenu(_ indexes: Set<Int>, window: SongWindow) -> some View {
        let picked = indexes.sorted().compactMap { window[$0]?.track }
        if picked.count == 1, indexes.count == 1, let index = indexes.first {
            TrackMenu(track: picked[0], play: { play(window, row: index) }, edits: RowEdits(delete: true))
        } else if !picked.isEmpty && picked.count == indexes.count {
            TrackMenu(tracks: picked, play: { daemon.play(tracks: picked) }, edits: RowEdits(delete: true))
        } else if !indexes.isEmpty {
            Button("Play") { perform(indexes, window: window) { daemon.play(tracks: $0) } }
            Button("Play Next") { perform(indexes, window: window) { daemon.enqueue($0, next: true) } }
            Button("Add to Queue") { perform(indexes, window: window) { daemon.enqueue($0, next: false) } }
            Button("Add to Favorites") {
                perform(indexes, window: window) { songs in
                    for song in songs { daemon.setFavorite(song.key, true) }
                }
            }
        }
    }

    private func perform(_ indexes: Set<Int>, window: SongWindow, _ action: @escaping ([Track]) -> Void) {
        Task {
            do {
                let songs = try await resolve(indexes, window: window)
                if songs.isEmpty { return }
                action(songs)
                selection.removeAll()
            } catch { daemon.raise(.init(level: .error, text: Daemon.describe(error))) }
        }
    }

    private func resolve(_ indexes: Set<Int>, window: SongWindow) async throws -> [Track] {
        let sorted = indexes.sorted()
        let rows = sorted.compactMap { window[$0]?.track }
        if rows.count == indexes.count { return rows }
        guard let api = daemon.api else { throw URLError(.notConnectedToInternet) }
        var result: [Track] = []
        for page in Set(indexes.map { $0 / SongWindow.size }).sorted() {
            try Task.checkCancellation()
            let offset = page * SongWindow.size
            let batch: [LibrarySong]
            if let loaded = window.pages[page] { batch = loaded }
            else { batch = try await window.request.page(api, offset: offset, stats: window.stats).rows }
            result += batch.filter { indexes.contains($0.id) }.map(\.track)
        }
        guard result.count == indexes.count else { throw URLError(.resourceUnavailable) }
        return result
    }

    private func load(_ request: SongRequest) async {
        guard let api = daemon.api else { return }
        error = nil
        loading.removeAll()
        do {
            let stats = try await api.getStats(.init())
            let result = try await request.page(api, offset: 0, stats: stats)
            try Task.checkCancellation()
            let new = SongWindow(request: request, total: result.total, stats: stats, rows: result.rows)
            if let old = window, old.request.filter == request.filter, old.request.source == request.source, !selection.isEmpty {
                if selection.count == old.total {
                    selection = Set(0..<new.total)
                } else {
                    let keys = Set(selection.compactMap { old[$0]?.track.key })
                    selection = Set(result.rows.filter { keys.contains($0.track.key) }.map(\.id))
                }
            } else { selection.removeAll() }
            window = new
        } catch { if !Task.isCancelled { self.error = Daemon.describe(error) } }
    }

    private func fetch(_ index: Int, for request: SongRequest) {
        let page = index / SongWindow.size
        guard let api = daemon.api, let window, !request.whole, request == self.request,
              window.pages[page] == nil, loading.insert(page).inserted else { return }
        Task {
            do {
                let result = try await request.page(api, offset: page * SongWindow.size, stats: window.stats)
                guard request == self.request else { return }
                loading.remove(page)
                self.window?.pages[page] = result.rows
            } catch {
                if request == self.request { loading.remove(page); self.error = Daemon.describe(error) }
            }
        }
    }
}

private struct SongTitle: View {
    let song: LibrarySong
    let covers: Bool
    let narrow: Bool
    let current: Bool
    let starting: Bool
    let play: () -> Void
    @State private var hover = false

    var body: some View {
        let track = song.track
        HStack(spacing: 8) {
            Group {
                if starting {
                    PlayGlyph(state: .loading)
                } else if hover {
                    Button("Play", systemImage: "play.fill", action: play).labelStyle(.iconOnly).buttonStyle(.plain)
                } else if current {
                    Image(systemName: "speaker.wave.2.fill").accessibilityLabel("Playing")
                } else {
                    Text(String(song.id + 1)).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                }
            }.frame(minWidth: 24)
            if covers {
                Artwork(ref: track.hasArtwork ? track.artwork : nil).cover(28, radius: 4)
                    .overlay(alignment: .bottomTrailing) {
                        if track.offline || track.cached {
                            Image(systemName: track.offline ? "checkmark.circle.fill" : "internaldrive.fill")
                                .font(.caption).background(.background, in: .circle)
                                .help(track.offline ? "Downloaded" : "Cached")
                        }
                    }
            }
            VStack(alignment: .leading) {
                HStack(spacing: 4) {
                    Text(track.title).foregroundStyle(current ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                    if track.explicit { Image(systemName: "e.square.fill").accessibilityLabel("Explicit") }
                }
                if narrow {
                    Text("\(track.artist) · \(track.album) · \(track.durationText)").font(.caption).foregroundStyle(.secondary)
                }
            }.lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(current ? Color.accentColor.opacity(0.1) : .clear)
        .scrollQuietHover($hover)
    }
}

private struct SongValue: View {
    let song: LibrarySong
    let field: SongField

    var body: some View {
        let track = song.track
        Group {
            if !track.key.isEmpty {
                switch field {
                case .artist:
                    if track.credits.contains(where: { !$0.key.isEmpty }) {
                        Button(track.artist) { Shell.shared.openArtist(of: track) }.buttonStyle(.plain).help("Go to Artist")
                    } else { Text(track.artist) }
                case .album:
                    if track.albumID.isEmpty { Text(track.album) }
                    else { Button(track.album) { Shell.shared.openAlbum(of: track) }.buttonStyle(.plain).help("Go to Album") }
                case .genre: Text(song.genre.isEmpty ? "-" : song.genre)
                case .plays: Text(song.plays.formatted()).monospacedDigit()
                case .rating:
                    if song.rating > 0 { Label(String(song.rating), systemImage: "star.fill").monospacedDigit() }
                case .duration: Text(track.durationText).monospacedDigit()
                case .format: Text(track.format)
                case .sampleRate: if track.khz > 0 { Text(String(format: "%.1f kHz", Double(track.khz) / 1000)) }
                case .depth: if track.bitDepth > 0 { Text("\(track.bitDepth)-bit") }
                case .bitrate: if track.bitrate > 0 { Text("\(track.bitrate) kbps") }
                default: EmptyView()
                }
            }
        }.lineLimit(1)
    }
}
