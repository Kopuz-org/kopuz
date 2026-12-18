import KopuzProto
import SwiftUI

enum GridFacet: String {
    case albums, artists, playlists

    var sorting: [GridOrder] {
        switch self {
        case .albums: [.title, .artist, .year, .genre, .played, .added]
        case .artists: [.title, .songs, .albums]
        case .playlists: [.title, .songs]
        }
    }

    var noun: CountNoun {
        switch self {
        case .albums: .album
        case .artists: .artist
        case .playlists: .playlist
        }
    }
}

enum GridOrder: String {
    case title = "Name", artist = "Artist", year = "Year", genre = "Genre", played = "Last Played"
    case added = "Recently Added", songs = "Song Count", albums = "Album Count"

    var displayName: String {
        switch self {
        case .title: fluent("sort_field_name")
        case .artist: fluent("artist")
        case .year: fluent("sort_field_year")
        case .genre: fluent("sort_field_genre")
        case .played: Strings.label("sort_field_last_played", "Last Played")
        case .added: fluent("recently_added")
        case .songs: fluent("mac_song_count")
        case .albums: fluent("mac_album_count")
        }
    }

    var albumField: Kopuz_V1_AlbumOrderField {
        switch self {
        case .artist: .artist
        case .year: .year
        case .genre: .genre
        case .played: .lastPlayed
        case .added: .recentlyAdded
        default: .title
        }
    }

    var artistField: Kopuz_V1_ArtistOrderField {
        switch self {
        case .songs: .trackCount
        case .albums: .albumCount
        default: .name
        }
    }
}

struct LibraryCard: Identifiable {
    let title: String
    let subtitle: String
    let artwork: Kopuz_V1_ArtworkRef?
    let route: Route
    let target: PlayTarget?
    var playlist: Playlist?
    var folder: Kopuz_V1_PlaylistFolderInfo?
    var downloaded = 0

    var id: Route { route }

    var symbol: String {
        if folder != nil { return "folder" }
        if playlist != nil { return "music.note.list" }
        if case .artist = route { return "music.microphone" }
        return "square.stack"
    }

    static func playlists(_ all: [Playlist], folders: [Kopuz_V1_PlaylistFolderInfo],
                          inside: Kopuz_V1_PlaylistFolderInfo?, filter: LibraryFilter,
                          sort: GridOrder, descending: Bool, server: Bool, downloads: Set<String>) -> [Self] {
        let catalog = Dictionary(all.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        // Folders lead whichever way the order runs; a source without folders lists none.
        func precedes(_ a: (name: String, count: Int), _ b: (name: String, count: Int)) -> Bool {
            if sort == .songs, a.count != b.count { return descending ? a.count > b.count : a.count < b.count }
            return a.name.localizedStandardCompare(b.name) == (descending ? .orderedDescending : .orderedAscending)
        }
        var cards: [Self] = []
        let entries: [Playlist]
        if let inside {
            entries = inside.playlistIds.compactMap { catalog[$0] }.filter { filter.matches($0.name) }
        } else {
            let shown = server ? [] : folders
            for folder in shown.filter({ filter.matches($0.name) })
                .sorted(by: { precedes(($0.name, $0.playlistIds.count), ($1.name, $1.playlistIds.count)) }) {
                let first = folder.playlistIds.first.flatMap { catalog[$0] }
                cards.append(Self(title: folder.name, subtitle: counted(folder.playlistIds.count, .playlist),
                                  artwork: first?.hasArtwork == true ? first?.artwork : nil,
                                  route: .playlistFolder(folder.id), target: nil, folder: folder))
            }
            let filed = Set(shown.flatMap(\.playlistIds))
            entries = all.filter { filter.matches($0.name) && (!filter.search.isEmpty || !filed.contains($0.id)) }
                .sorted { precedes(($0.name, $0.trackKeys.count), ($1.name, $1.trackKeys.count)) }
        }
        for playlist in entries {
            let count = counted(playlist.trackKeys.count, .song)
            cards.append(Self(title: playlist.name, subtitle: server ? fluent("server_playlist_detail", ["detail": count]) : count,
                              artwork: playlist.hasArtwork ? playlist.artwork : nil,
                              route: .playlist(playlist.id), target: .playlist(playlist.id), playlist: playlist,
                              downloaded: playlist.trackKeys.count(where: { downloads.contains($0) })))
        }
        return cards
    }

    @MainActor @ViewBuilder var menu: some View {
        switch route {
        case .album(let id, let title): AlbumMenu(id: id, title: title)
        case .artist(let key, let name): ArtistMenu(key: key, name: name)
        case .playlist: if let playlist { PlaylistActions(playlist: playlist) }
        case .playlistFolder: if let folder { FolderMenu(folder: folder) }
        default: EmptyView()
        }
    }

    @MainActor static func songs(for selected: [Self], api: KopuzClient, playlists: [Playlist]) async throws -> [Track] {
        var tracks: [Track] = []
        for card in selected {
            try Task.checkCancellation()
            tracks += try await card.songs(api, playlists: playlists)
        }
        return tracks
    }

    @MainActor func songs(_ api: KopuzClient, playlists: [Playlist]) async throws -> [Track] {
        switch route {
        case .album(let id, _):
            return try await readAll { page in
                let result = try await api.getAlbumTracks(.with { $0.id = id; $0.page = page })
                return (result.items, result.total)
            }
        case .artist(let key, _):
            return try await readAll { page in
                let result = try await api.getArtistTracks(.with { $0.key = key; $0.page = page })
                return (result.items, result.total)
            }
        default:
            let keys = playlist?.trackKeys ?? folder?.playlistIds.flatMap { id in
                playlists.first { $0.id == id }?.trackKeys ?? []
            } ?? []
            let songs = try await api.getTracksByKeys(.with { $0.keys = keys }).items
            let lookup = Dictionary(songs.map { ($0.key, $0) }, uniquingKeysWith: { a, _ in a })
            return keys.compactMap { lookup[$0] }
        }
    }
}

struct LibraryGridPage: View {
    private var daemon: Daemon { .shared }
    let facet: GridFacet
    let folderID: String?
    @WindowSetting private var sort: GridOrder
    @WindowSetting private var descending: Bool
    @WindowSetting private var list: Bool
    @WindowSetting private var size: Int
    private var images: Bool { Preferences.shared.window.showRowImages }
    @State private var cards: [LibraryCard]?
    @State private var letters: [Kopuz_V1_LetterOffset] = []
    @State private var downloads = Set<String>()
    @State private var folderFilter = LibraryFilter()
    private var filterBinding: Binding<LibraryFilter> {
        if folderID != nil { return $folderFilter }
        return Shell.shared.filter(for: facet == .albums ? .albums : facet == .artists ? .artists : .playlists)
    }
    private var filter: LibraryFilter { filterBinding.wrappedValue }
    @State private var error: String?
    @State private var retry = 0
    @State private var selection = RowSelection()
    @State private var gridWidth = GridWidth()
    @State private var compactControls = true
    @State private var hasGenres = false
    @State private var typeAhead = GridCursor()
    @FocusState private var focused: Bool

    init(_ facet: GridFacet, folderID: String? = nil) {
        self.facet = facet
        self.folderID = folderID
        let key = facet.rawValue
        _sort = WindowSetting(wrappedValue: .title, "\(key).order")
        _descending = WindowSetting(wrappedValue: false, "\(key).descending")
        _list = WindowSetting(wrappedValue: false, "\(key).list")
        _size = WindowSetting(wrappedValue: 180, "\(key).tile")
    }

    private var folder: Kopuz_V1_PlaylistFolderInfo? { daemon.folders.first { $0.id == folderID } }
    private var folderMissing: Bool { folderID != nil && folder == nil }
    private var title: String { folderID == nil ? fluent(facet.rawValue) : (folder?.name ?? fluent("pinned_folder")) }
    /// What the arrow keys step by. Only the key handler reads it: the grid lays its own
    /// columns out, so a width change does not evaluate this page again.
    private var columns: Int { list ? 1 : max(1, Int((gridWidth.value + 18) / CGFloat(size + 18))) }

    private struct Request: Equatable {
        let filter: LibraryFilter
        let sort: GridOrder
        let descending: Bool
        let generation: Int
        let retry: Int
        let folder: String?
        let source: String?
        let language = Strings.selected
    }

    var body: some View {
        let request = Request(filter: filter, sort: sort, descending: descending,
                              generation: daemon.generation(facet == .albums ? .albums : facet == .artists ? .artists : .playlists),
                              retry: retry, folder: folderID, source: daemon.activeSource?.id)
        ScrollViewReader { proxy in
            VStack(spacing: 0) {
                header.pageInset()
                if !folderMissing {
                    LibraryFilterBar(filter: filterBinding, scope: facet == .albums ? .albums : .names)
                        .pageInset()
                    controls(proxy)
                        .frame(minWidth: 0, maxWidth: .infinity)
                        .onGeometryChange(for: Bool.self) { $0.size.width < 560 } action: { compactControls = $0 }
                        .pageInset()
                }
                if folderMissing {
                    PlaylistCatalogGap(missing: fluent("playlist_folder_missing"), symbol: "folder",
                                       action: (fluent("playlists"), { Shell.shared.select(.playlists) }))
                } else if let error {
                    ContentUnavailableView {
                        Label(fluent("library_read_failed"), systemImage: "exclamationmark.triangle")
                    } description: { Text(error) } actions: { Button(fluent("retry")) { retry += 1 } }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let cards {
                    if cards.isEmpty {
                        if folder != nil, !filter.narrowed {
                            ContentUnavailableView(fluent("mac_empty_folder"), systemImage: "folder", description: Text(fluent("mac_use_move_to_folder_in_a_playlist_s_menu")))
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                        } else {
                            EmptyLibrary(filter: filterBinding, playlists: facet == .playlists)
                        }
                    } else {
                        grid(cards, proxy: proxy)
                    }
                } else {
                    ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
        }
        .navigationTitle(title)
        .task(id: request) { await load(request) }
        .onChange(of: daemon.playlists) { if facet == .playlists { updatePlaylists() } }
        .onChange(of: daemon.folders) { if facet == .playlists { updatePlaylists() } }
        .task(id: [daemon.jobs.count, daemon.generation(.tracks)]) {
            guard facet == .playlists, daemon.capabilities.downloads, let api = daemon.api else { return }
            if let read = try? await api.getDownloads(.init()), !Task.isCancelled {
                downloads = Set(read.keys)
                updatePlaylists()
            }
        }
    }

    private var header: some View {
        PageHeader(title: title) {
            if let folder {
                MoreActionsMenu { FolderMenu(folder: folder) }
            } else if facet == .playlists, folderID == nil {
                if compactControls {
                    playlistActions.labelStyle(.iconOnly)
                } else {
                    playlistActions
                }
            }
        }
    }

    @ViewBuilder private var playlistActions: some View {
        if daemon.capabilities.folders {
            Button(fluent("new_folder") + "…", systemImage: "folder.badge.plus") { daemon.newFolder() }
                .help(fluent("new_folder") + "…")
        }
        if daemon.capabilities.playlists != .none {
            Button(fluent("mac_new_playlist") + "…", systemImage: "plus") { Shell.shared.prompt = .newPlaylist([]) }
                .help(fluent("mac_new_playlist") + "…")
            Button(fluent("mac_import_playlist") + "…", systemImage: "square.and.arrow.down") { Shell.shared.importingPlaylist = true }
                .help(fluent("mac_import_playlist") + "…")
        }
    }

    private func controls(_ proxy: ScrollViewProxy) -> some View {
        HStack {
            if let cards { Text(counted(cards.count, facet.noun)).foregroundStyle(.secondary).lineLimit(1) }
            Spacer()
            if !letters.isEmpty {
                let jumpMenu = Menu(fluent("mac_jump_to_letter"), systemImage: "textformat.abc") {
                    ForEach(letters, id: \.letter) { item in
                        Button(item.letter) { jump(Int(item.offset), proxy: proxy, anchor: .top) }
                    }
                }.fixedSize()
                if compactControls {
                    jumpMenu.labelStyle(.iconOnly).help(fluent("mac_jump_to_letter"))
                } else {
                    jumpMenu
                }
            }
            if folderID == nil {
                LibraryRefresh(playlists: facet == .playlists, total: cards?.count ?? 0)
                if !compactControls {
                    sortPicker.labelsHidden().fixedSize()
                    Button(descending ? fluent("sort_descending") : fluent("sort_ascending"), systemImage: descending ? "arrow.down" : "arrow.up") {
                        descending.toggle()
                    }.labelStyle(.iconOnly)
                }
            }
            Menu(fluent("view"), systemImage: "slider.horizontal.3") {
                if compactControls, folderID == nil {
                    sortPicker
                    Toggle(fluent("sort_descending"), isOn: $descending)
                    Divider()
                }
                GridOptions(list: $list, size: $size)
            }.labelStyle(.iconOnly).fixedSize().help(fluent("mac_view_options"))
        }
        .padding(.horizontal, 28).padding(.vertical, 8)
    }

    private var sortPicker: some View {
        Picker(Strings.label("sort_by", "Sort By"), selection: $sort) {
            ForEach(facet.sorting.filter { $0 != .genre || hasGenres || sort == .genre }, id: \.self) {
                Text($0.displayName).tag($0)
            }
        }
    }

    private func grid(_ cards: [LibraryCard], proxy: ScrollViewProxy) -> some View {
        let items = [list ? GridItem(.flexible(), alignment: .top)
                          : GridItem(.adaptive(minimum: CGFloat(size)), spacing: 18, alignment: .top)]
        let selected = selection.picked.compactMap { cards.indices.contains($0) ? cards[$0] : nil }
        return ScrollView {
            LazyVGrid(columns: items, spacing: list ? 4 : 24) {
                ForEach(Array(cards.enumerated()), id: \.element.id) { index, card in
                    let picked = selection.picked.contains(index)
                    entry(card, index: index)
                        .overlay(alignment: .topLeading) {
                            if picked {
                                Image(systemName: "checkmark.circle.fill").symbolRenderingMode(.palette)
                                    .foregroundStyle(.white, Color.accentColor).font(.title2).padding(6)
                            }
                        }
                        .overlay {
                            if picked || (focused && selection.cursor == index) {
                                RoundedRectangle(cornerRadius: 8).strokeBorder(.tint, lineWidth: 2)
                                    .allowsHitTesting(false)
                            }
                        }
                        .accessibilityAddTraits(picked ? .isSelected : [])
                        .id(card.id)
                }
            }
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { [gridWidth] in gridWidth.value = $0 }
            .padding(.horizontal, 28).padding(.vertical, 6)
        }
        .belowPinnedControls()
        .focusable().focusEffectDisabled().focused($focused)
        .onCommand(#selector(NSText.selectAll(_:))) { selection.selectAll(cards.count) }
        .onKeyPress(phases: [.down, .repeat]) { key in handle(key, cards: cards, proxy: proxy) }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if !selected.isEmpty {
                SelectionBar(count: selected.count, clear: { selection.clear() }, resolve: { try await resolve(selected) }) {
                    if selected.count == 1 {
                        selected[0].menu
                    } else {
                        Button(fluent("play"), systemImage: "play") { run(selected) { daemon.play(tracks: $0) } }
                        Button(fluent("add_to_favorites"), systemImage: "heart") {
                            run(selected) { songs in
                                for song in songs { daemon.setFavorite(song.key, true) }
                            }
                        }
                    }
                }
            }
        }
    }

    @ViewBuilder private func entry(_ card: LibraryCard, index: Int) -> some View {
        let open = { activate(card, index: index, flags: NSEvent.modifierFlags) }
        Group {
            if list {
                Button(action: open) {
                    HStack(spacing: 12) {
                        if images {
                            Artwork(ref: card.artwork, symbol: card.symbol).cover(36, radius: facet == .artists ? 18 : 5)
                        }
                        Text(card.title).lineLimit(1)
                        Spacer()
                        Text(card.subtitle).foregroundStyle(.secondary).lineLimit(1)
                    }
                    .padding(6).contentShape(.rect)
                }
                .buttonStyle(.plain)
                .contextMenu { card.menu }
            } else {
                Tile(title: card.title, subtitle: card.subtitle, artwork: card.artwork,
                     symbol: card.symbol, round: facet == .artists, target: card.target,
                     play: card.target.map { target in { Playback.shared.play(target) } },
                     open: open, menu: AnyView(card.menu))
            }
        }
        .overlay(alignment: .topTrailing) {
            if !list, let playlist = card.playlist, !playlist.trackKeys.isEmpty, daemon.capabilities.downloads {
                let complete = card.downloaded == playlist.trackKeys.count
                Button(complete ? fluent("mac_remove_downloads") : fluent("downloader_download"), systemImage: complete ? "checkmark.circle.fill" : "arrow.down.circle.fill") {
                    if complete { daemon.removeDownloads(playlist.trackKeys) }
                    else { daemon.download(playlist.trackKeys.filter { !downloads.contains($0) }) }
                }
                .labelStyle(.iconOnly).buttonStyle(.plain).font(.title2).padding(6)
                .help(fluent("mac_arg1_of_arg2_downloaded", ["v1": "\(card.downloaded)", "v2": "\(playlist.trackKeys.count)"]))
            }
        }
    }

    private func activate(_ card: LibraryCard, index: Int, flags: NSEvent.ModifierFlags) {
        focused = true
        if selection.click(index, command: flags.contains(.command), shift: flags.contains(.shift)) {
            Shell.shared.open(card.route)
        }
    }

    private func jump(_ index: Int, proxy: ScrollViewProxy, anchor: UnitPoint? = nil) {
        guard let cards, cards.indices.contains(index) else { return }
        selection.cursor = index
        proxy.scrollTo(cards[index].id, anchor: anchor)
    }

    private func handle(_ key: KeyPress, cards: [LibraryCard], proxy: ScrollViewProxy) -> KeyPress.Result {
        let cursor = selection.cursor ?? 0
        if !key.modifiers.intersection([.command, .control]).isEmpty {
            guard TrackShortcut(key.key, modifiers: key.modifiers) == .selectAll else { return .ignored }
            selection.selectAll(cards.count)
            return .handled
        }
        switch key.key {
        case .escape where !selection.picked.isEmpty: selection.clear()
        case .return where cards.indices.contains(cursor): activate(cards[cursor], index: cursor, flags: [])
        case .upArrow, .downArrow, .leftArrow, .rightArrow:
            let index = GridCursor.move(selection.cursor, key: key.key, columns: columns, count: cards.count)
            if key.modifiers.contains(.shift) {
                if selection.picked.isEmpty { selection.pick(cursor, extending: false) }
                selection.pick(index, extending: true)
            }
            jump(index, proxy: proxy)
        default:
            guard key.characters.count == 1, key.characters.first?.isLetter == true else { return .ignored }
            if let index = typeAhead.type(key.characters, in: cards.map(\.title)) { jump(index, proxy: proxy) }
        }
        return .handled
    }

    private func resolve(_ selected: [LibraryCard]) async throws -> [Track] {
        guard let api = daemon.api else { throw URLError(.notConnectedToInternet) }
        return try await LibraryCard.songs(for: selected, api: api, playlists: daemon.playlists)
    }

    private func run(_ selected: [LibraryCard], action: @escaping ([Track]) -> Void) {
        Task {
            do {
                let songs = try await resolve(selected)
                guard !songs.isEmpty else { return }
                action(songs)
                selection.clear()
            } catch { daemon.raise(.failure(error)) }
        }
    }

    private func show(_ new: [LibraryCard]) {
        if !selection.picked.isEmpty {
            selection.reconcile(old: cards?.map(\.id) ?? [], new: new.map(\.id))
        }
        cards = new
        error = nil
    }

    private func updatePlaylists() {
        show(LibraryCard.playlists(daemon.playlists, folders: daemon.folders, inside: folder,
                                   filter: filter, sort: sort, descending: descending,
                                   server: !daemon.capabilities.folders, downloads: downloads))
    }

    private func load(_ request: Request) async {
        guard let api = daemon.api else { return }
        letters = []
        do {
            switch facet {
            case .albums:
                var query = request.filter.albums
                query.sort = [.with { $0.field = request.sort.albumField; $0.descending = request.descending }]
                let albums = try await readAll { page in
                    let result = try await api.getAlbums(.with { $0.query = query; $0.page = page })
                    return (result.albums, result.total)
                }
                try Task.checkCancellation()
                hasGenres = albums.contains { !$0.genre.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
                show(albums.map { album in
                    LibraryCard(title: album.title, subtitle: album.artist, artwork: album.hasArtwork ? album.artwork : nil,
                                route: .album(id: album.id, title: album.title), target: .album(album.id))
                })
                let index = try? await api.getAlbumLetters(query)
                if !Task.isCancelled { letters = index?.letters ?? [] }
            case .artists:
                let query = Kopuz_V1_ArtistQuery.with {
                    if !request.filter.search.isEmpty { $0.search = request.filter.search }
                    $0.sort = [.with { $0.field = request.sort.artistField; $0.descending = request.descending }]
                }
                let artists = try await readAll { page in
                    let result = try await api.getArtists(.with { $0.query = query; $0.page = page })
                    return (result.artists, result.total)
                }
                try Task.checkCancellation()
                show(artists.map { artist in
                    LibraryCard(title: artist.name, subtitle: counted(artist.trackCount, .song),
                                artwork: artist.hasArtwork ? artist.artwork : nil,
                                route: .artist(key: artist.key, name: artist.name), target: .artist(artist.key))
                })
                let index = try? await api.getArtistLetters(query)
                if !Task.isCancelled { letters = index?.letters ?? [] }
            case .playlists:
                if folderID == nil { daemon.syncOnce(.playlistSync) }
                updatePlaylists()
            }
        } catch { if !Task.isCancelled { self.error = Daemon.describe(error) } }
    }
}

/// A grid's keyboard cursor: arrows move a tile or a row, and letters typed within 900 ms of
/// each other jump to the first title starting with them.
struct GridCursor {
    private var typed = ""
    private var last = ContinuousClock.now

    static func move(_ cursor: Int?, key: KeyEquivalent, columns: Int, count: Int) -> Int {
        guard let cursor else { return 0 }
        let step = key == .upArrow ? -columns : key == .downArrow ? columns : key == .leftArrow ? -1 : 1
        return min(max(0, cursor + step), count - 1)
    }

    mutating func type(_ characters: String, in titles: [String], now: ContinuousClock.Instant = .now) -> Int? {
        if last.duration(to: now) > .milliseconds(900) { typed = "" }
        last = now
        typed += characters.lowercased()
        return titles.firstIndex { $0.lowercased().hasPrefix(typed) }
    }
}

struct GridOptions: View {
    @Binding var list: Bool
    @Binding var size: Int
    var body: some View {
        Picker(fluent("view"), selection: $list) {
            Text(fluent("mac_grid")).tag(false)
            Text(fluent("layout_list")).tag(true)
        }
        if !list {
            Picker(Strings.label("library_tile_size", "Tile Size"), selection: $size) {
                Text(fluent("library_tile_small")).tag(140)
                Text(fluent("library_tile_medium")).tag(180)
                Text(fluent("library_tile_large")).tag(240)
            }
        }
    }
}

/// The grid's width for keyboard steps, kept out of observation so a resize does not redraw the page.
@MainActor
private final class GridWidth {
    var value: CGFloat = 0
}
