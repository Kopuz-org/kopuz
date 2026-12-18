import AppKit
import KopuzProto
import SwiftUI

/// Every song, in a table sorted by its column headers.
struct SongsPage: View {
    var body: some View {
        VStack(spacing: 0) {
            PageHeader(fluent("search_filter_songs"))
            SongsTable()
        }
        .uncappedPage()
        .navigationTitle(fluent("search_filter_songs"))
    }
}

struct FavoritesPage: View {
    var body: some View {
        VStack(spacing: 0) {
            PageHeader(fluent("favorites"))
            SongsTable(.favorites)
        }
        .uncappedPage()
        .navigationTitle(fluent("favorites"))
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
    @Environment(\.pageContentWidth) private var content
    @Environment(\.actionRoom) private var room

    var body: some View {
        // Icons alone when the labels do not fit, so the pair never holds a narrow column (the
        // inspector open on a small window) wider than the window. The room comes down from the
        // page: measuring the pair in place laid out both versions again on every width change.
        Pair(
            state: playback.state(of: target),
            shuffling: playback.state(of: target, shuffle: true) == .loading,
            labelled: (room ?? content - 56) >= Self.labelledWidth + Self.siblings,
            play: { playback.press(target, start: play) },
            shuffle: shuffle
        )
    }

    /// Room left in a row for the circle buttons that sit beside the pair (Select All, More).
    static let siblings: CGFloat = 100

    @MainActor private static var widths: [String: CGFloat] = [:]

    /// The labelled pair's width in the current language, Pause being the longer title in some.
    static var labelledWidth: CGFloat {
        let key = [fluent("play"), fluent("pause"), fluent("shuffle")].joined(separator: "\u{1F}")
        if let width = widths[key] { return width }
        let width = [Playback.State.idle, .playing].map { state in
            NSHostingView(rootView: Pair(state: state, shuffling: false, labelled: true, play: {}, shuffle: {}))
                .fittingSize.width
        }.max() ?? 0
        widths[key] = width
        return width
    }

    private struct Pair: View {
        let state: Playback.State
        let shuffling: Bool
        let labelled: Bool
        let play: () -> Void
        let shuffle: () -> Void

        var body: some View {
            HStack(spacing: 10) {
                Button(action: play) {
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
                            Text(fluent("shuffle"))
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
                .help(fluent("shuffle"))
                .accessibilityLabel(fluent("shuffle"))
            }
        }
    }
}

extension EnvironmentValues {
    /// The width an action row has, where a header knows it better than the page's width does.
    @Entry var actionRoom: CGFloat?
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
    @WindowSetting private var compact: Bool
    private var images: Bool { Preferences.shared.window.showRowImages }
    @State private var standaloneFilter = LibraryFilter()
    private var filterBinding: Binding<LibraryFilter> {
        scope == .songs ? Shell.shared.filter(for: .library) : $standaloneFilter
    }
    private var filter: LibraryFilter { filterBinding.wrappedValue }
    @State private var window: SongWindow?
    @State private var selection = Set<Int>()
    /// Songs picked before a refetch that the new listing has not loaded yet. They stay picked
    /// until their page loads, or are dropped once every page is in and they are not there.
    @State private var kept = Set<String>()
    @State private var error: String?
    @State private var retry = 0
    @State private var loading = Set<Int>()
    @State private var narrow = false
    @State private var shed = Set<SongField>()

    init(_ scope: Scope = .songs) {
        self.scope = scope
        let key = scope.rawValue
        _columns = State(initialValue: SongColumns("\(key).columns"))
        _field = WindowSetting(wrappedValue: scope == .favorites ? .liked : scope == .listening ? .plays : .added, "\(key).sort")
        _descending = WindowSetting(wrappedValue: scope != .favorites, "\(key).descending")
        _group = WindowSetting(wrappedValue: "", "\(key).group")
        _compact = WindowSetting(wrappedValue: false, "\(key).compact")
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
                    Label(fluent("library_read_failed"), systemImage: "exclamationmark.triangle")
                } description: { Text(error) } actions: { Button(fluent("retry")) { retry += 1 } }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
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
        .onGeometryChange(for: Set<SongField>.self) { [shown = SongField.optionalColumns.filter(visible)] proxy in
            SongField.shed(shown, width: proxy.size.width)
        } action: { shed = $0 }
        .task(id: request) { await load(request) }
    }

    private var controls: some View {
        HStack {
            if let window {
                Text(activity && field == .plays ? fluent("mac_most_played_songs") : counted(window.total, .song))
                    .foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 4)
            if !activity { LibraryRefresh(favorites: favorites, total: window?.total ?? 0) }
            if favorites, daemon.capabilities.hasFavoritesPlaylist {
                Button(fluent("mac_start_station"), systemImage: "dot.radiowaves.left.and.right") {
                    daemon.play(.playlistRadio(daemon.capabilities.favoritesPlaylist))
                }.labelStyle(.iconOnly).help(fluent("mac_start_station"))
            }
            Menu(Strings.label("sort_by", "Sort By"), systemImage: "arrow.up.arrow.down") {
                Picker(Strings.label("sort_by", "Sort By"), selection: Binding(get: { field }, set: { arrange($0) })) {
                    ForEach(SongField.allCases.filter { $0 != .liked || favorites }, id: \.self) { Text($0.displayName).tag($0) }
                }
                if field != .liked {
                    Picker(fluent("mac_order"), selection: $descending) {
                        Text(fluent("sort_ascending")).tag(false)
                        Text(fluent("sort_descending")).tag(true)
                    }
                }
            }
            .fixedSize().labelStyle(.iconOnly)
            Menu(fluent("view"), systemImage: "slider.horizontal.3") {
                Picker(Strings.label("library_group_by", "Group By"), selection: Binding(get: { group }, set: { value in
                    group = value
                    if let new = SongField(rawValue: value) { arrange(new) }
                })) {
                    Text(fluent("library_group_none")).tag("")
                    ForEach([SongField.album, .artist, .year], id: \.self) { Text($0.displayName).tag($0.rawValue) }
                }
                Picker(fluent("mac_density"), selection: $compact) {
                    Text(fluent("library_density_comfortable")).tag(false)
                    Text(fluent("library_density_compact")).tag(true)
                }
                Divider()
                ForEach(SongField.optionalColumns, id: \.self) { item in
                    Toggle(item.displayName, isOn: Binding(get: { visible(item) }, set: { shown in
                        columns.value[visibility: item.rawValue] = shown ? .visible : .hidden
                    }))
                }
                Button(fluent("mac_reset_columns")) { columns.value = .init() }
                if !narrow, SongColumns.reorders { moveEntries }
            }
            .fixedSize().labelStyle(.iconOnly)
            if let window, window.total > 0 {
                PlayButtons(target: target(window), play: { play(window) }, shuffle: { play(window, shuffle: true) })
                    .environment(\.actionRoom, narrow ? 0 : nil)
                    .disabled(window.request != request)
            }
        }
        .padding(.horizontal, 28).padding(.vertical, 6)
    }

    /// The header's Move Column Left and Right, for every shown column with a neighbour that way.
    @ViewBuilder private var moveEntries: some View {
        let shown = ["title"] + SongField.optionalColumns.filter { visible($0) && !shed.contains($0) }.map(\.rawValue)
        let ordered = columns.order(SongField.columnIDs).filter(shown.contains)
        if ordered.count > 1 {
            Divider()
            ForEach(Array(ordered.enumerated()), id: \.element) { index, id in
                let name = id == "title" ? fluent("title") : SongField(rawValue: id)?.displayName ?? id
                if index > 0 {
                    Button(fluent("column_move_left", ["column": name])) {
                        columns.move(id, left: true, shown: shown, standard: SongField.columnIDs)
                    }
                }
                if index < ordered.count - 1 {
                    Button(fluent("column_move_right", ["column": name])) {
                        columns.move(id, left: false, shown: shown, standard: SongField.columnIDs)
                    }
                }
            }
        }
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
        let kept = kept
        let picking = Binding(get: { selection }, set: { new in
            if !selection.isSubset(of: new) { self.kept = [] }
            selection = new
        })
        let fitted = SongField.optionalColumns.filter { !shed.contains($0) }
        return Table(of: LibrarySong.self, selection: picking, sortOrder: sortOrder, columnCustomization: columns.binding) {
            TableColumn(fluent("title"), sortUsing: SongOrder(field: .title)) { song in
                if song.track.key.isEmpty {
                    RoundedRectangle(cornerRadius: 4).fill(.quaternary)
                        .frame(height: covers ? 28 : 16)
                        .onAppear { fetch(song.id, for: window.request) }
                } else {
                    SongTitle(song: song, covers: covers, narrow: narrow, current: playing == song.track.key,
                              starting: starting == song.track.key, play: { play(window, row: song.id) }) {
                        let picked = selected.contains(song.id)
                        selectionMenu(picked ? selected : [song.id], window: window, kept: picked ? kept : [])
                    }
                }
            }
            .width(min: 140, ideal: 300, max: 600)
            .customizationID("title")
            .disabledCustomizationBehavior(.visibility)
            if !narrow {
                TableColumnForEach(fitted, id: \.self) { column in
                    TableColumn(Text(column.displayName), sortUsing: SongOrder(field: column)) { song in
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
            guard !selected.isEmpty || !kept.isEmpty || shortcut == .selectAll else { return .ignored }
            switch shortcut {
            case .selectAll: selectAll(window)
            case .clear: clearSelection()
            case .play:
                guard let index = selected.min() else { return .ignored }
                play(window, row: index)
            case .playNext, .enqueue:
                perform(selected, window: window, kept: kept) { daemon.enqueue($0, next: shortcut == .playNext) }
            case .favorite:
                perform(selected, window: window, kept: kept) { tracks in
                    let liked = tracks.allSatisfy { favorites.contains($0.key) }
                    for track in tracks { daemon.setFavorite(track.key, !liked) }
                }
            case .delete:
                perform(selected, window: window, kept: kept) { daemon.confirmDelete($0) }
            }
            return .handled
        }
        .alternatingRowBackgrounds(.disabled)
        .scrollContentBackground(.hidden)
        .reportsTableScroll()
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if !selected.isEmpty || !kept.isEmpty {
                SelectionBar(count: selected.count + kept.count, clear: clearSelection,
                             resolve: { try await resolve(selected, window: window, kept: kept) }) {
                    selectionMenu(selected, window: window, kept: kept)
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

    /// Command-A, from the keyboard or Edit > Select All: the whole listing, nothing fetched.
    private func selectAll(_ window: SongWindow) {
        kept = []
        selection = Set(0..<window.total)
    }

    private func clearSelection() {
        kept = []
        selection.removeAll()
    }

    @ViewBuilder private func selectionMenu(_ indexes: Set<Int>, window: SongWindow, kept: Set<String> = []) -> some View {
        let picked = indexes.sorted().compactMap { window[$0]?.track }
        if kept.isEmpty, picked.count == 1, indexes.count == 1, let index = indexes.first {
            TrackMenu(track: picked[0], play: { play(window, row: index) }, edits: RowEdits(delete: true))
        } else if kept.isEmpty, !picked.isEmpty && picked.count == indexes.count {
            TrackMenu(tracks: picked, play: { daemon.play(tracks: picked) }, edits: RowEdits(delete: true))
        } else if !indexes.isEmpty || !kept.isEmpty {
            // Rows not loaded yet are read when an item is chosen.
            Button(fluent("play"), systemImage: "play") {
                perform(indexes, window: window, kept: kept) { daemon.play(tracks: $0) }
            }
            Button(fluent("play_next"), systemImage: "text.line.first.and.arrowtriangle.forward") {
                perform(indexes, window: window, kept: kept) { daemon.enqueue($0, next: true) }
            }
            Button(fluent("add_to_queue"), systemImage: "text.line.last.and.arrowtriangle.forward") {
                perform(indexes, window: window, kept: kept) { daemon.enqueue($0, next: false) }
            }
            if daemon.capabilities.playlists != .none {
                AddToPlaylistMenu {
                    do {
                        let songs = try await resolve(indexes, window: window, kept: kept)
                        clearSelection()
                        return songs
                    } catch {
                        daemon.raise(.failure(error))
                        return []
                    }
                }
            }
            Button(fluent("add_to_favorites"), systemImage: "heart") {
                perform(indexes, window: window, kept: kept) { songs in
                    for song in songs { daemon.setFavorite(song.key, true) }
                }
            }
        }
    }

    private func perform(_ indexes: Set<Int>, window: SongWindow, kept: Set<String> = [], _ action: @escaping ([Track]) -> Void) {
        Task {
            do {
                let songs = try await resolve(indexes, window: window, kept: kept)
                if songs.isEmpty { return }
                action(songs)
                clearSelection()
            } catch { daemon.raise(.failure(error)) }
        }
    }

    private func resolve(_ indexes: Set<Int>, window: SongWindow, kept: Set<String> = []) async throws -> [Track] {
        var held: [Track] = []
        if !kept.isEmpty {
            guard let api = daemon.api else { throw URLError(.notConnectedToInternet) }
            held = try await api.getTracksByKeys(.with { $0.keys = Array(kept) }).items
        }
        let sorted = indexes.sorted()
        let rows = sorted.compactMap { window[$0]?.track }
        if rows.count == indexes.count { return rows + held }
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
        return result + held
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
            if let old = window, old.request.filter == request.filter, old.request.source == request.source,
               !selection.isEmpty || !kept.isEmpty {
                (selection, kept) = new.carry(selection, kept: kept, from: old)
            } else { clearSelection() }
            window = new
        } catch { if !Task.isCancelled { self.error = Daemon.describe(error) } }
    }

    private func adoptKept(_ rows: [LibrarySong]) {
        guard !kept.isEmpty, let window else { return }
        let adopted = window.adopt(rows, kept: kept)
        selection.formUnion(adopted.rows)
        kept = adopted.kept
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
                adoptKept(result.rows)
            } catch {
                if request == self.request { loading.remove(page); self.error = Daemon.describe(error) }
            }
        }
    }
}

private struct SongTitle<Actions: View>: View {
    let song: LibrarySong
    let covers: Bool
    let narrow: Bool
    let current: Bool
    let starting: Bool
    let play: () -> Void
    @ViewBuilder var actions: () -> Actions
    @State private var hover = false

    var body: some View {
        let track = song.track
        HStack(spacing: 8) {
            Group {
                if starting {
                    PlayGlyph(state: .loading)
                } else if hover {
                    Button(fluent("play"), systemImage: "play.fill", action: play).labelStyle(.iconOnly).buttonStyle(.plain)
                } else if current {
                    Image(systemName: "speaker.wave.2.fill").accessibilityLabel(fluent("mac_playing"))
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
                                .help(track.offline ? fluent("library_chip_downloaded") : fluent("cached_mark"))
                        }
                    }
            }
            VStack(alignment: .leading) {
                HStack(spacing: 4) {
                    Text(track.title).foregroundStyle(current ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                    if track.explicit { Image(systemName: "e.square.fill").accessibilityLabel(fluent("explicit")) }
                }
                if narrow {
                    Text("\(track.artist) · \(track.album) · \(track.durationText)").font(.caption).foregroundStyle(.secondary)
                }
            }.lineLimit(1)
            if hover {
                Spacer(minLength: 0)
                Menu(fluent("mac_more"), systemImage: "ellipsis", content: actions)
                    .labelStyle(.iconOnly)
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .help(fluent("mac_more"))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(.rect)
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
                        Button(track.artist) { Shell.shared.openArtist(of: track) }.buttonStyle(.plain).help(Strings.label("go_to_artist", "Go to Artist"))
                    } else { Text(track.artist) }
                case .album:
                    if track.albumID.isEmpty { Text(track.album) }
                    else { Button(track.album) { Shell.shared.openAlbum(of: track) }.buttonStyle(.plain).help(Strings.label("go_to_album", "Go to Album")) }
                case .genre: Text(song.genre.isEmpty ? "-" : song.genre)
                case .plays:
                    // One Text with the glyph inline: a Label per row costs every visible row a
                    // second view when the column relayouts.
                    Text(song.plays > 0 ? "\(Image(systemName: "flame")) \(song.plays.formatted())" : "0")
                        .monospacedDigit()
                case .rating:
                    if song.rating > 0 { Label(String(song.rating), systemImage: "star.fill").monospacedDigit() }
                case .duration: Text(track.durationText).monospacedDigit()
                case .format: Text(track.format)
                case .sampleRate: if track.khz > 0 { Text(sampleRateText(track.khz)) }
                case .depth: if track.bitDepth > 0 { Text(fluent("mac_arg1_bit", ["v1": "\(track.bitDepth)"])) }
                case .bitrate: if track.bitrate > 0 { Text("\(track.bitrate) kbps") }
                default: EmptyView()
                }
            }
        }.lineLimit(1)
    }
}
