import KopuzProto
import SwiftUI

/// Every song, in a table sorted by its column headers.
struct SongsPage: View {
    var body: some View {
        VStack(spacing: 0) {
            PageHeader(verbatim: fluent("search_filter_songs"))
            SongsTable()
        }
        .navigationTitle(fluent("search_filter_songs"))
    }
}

/// Keep one page of rows. Playback uses the same daemon ordering across page boundaries.
struct SongsTable: View {
    private var daemon: Daemon { .shared }
    private static let pageSize: UInt32 = 200
    @State private var page: Kopuz_V1_TrackPage?
    @State private var offset: UInt32 = 0
    @State private var loading = false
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
    /// The sort outlives the page, which goes away with every visit to another one.
    private static var lastOrder = [KeyPathComparator(\Song.album)]
    @State private var order = Self.lastOrder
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

    /// The order `page` was read in. A new sort can take a while to load, and until it has, the
    /// rows on screen and the Play button still mean this one.
    private struct Listing {
        let request: Request
        let context: Kopuz_V1_QueueContext

        var target: PlayTarget {
            request.ratingOrder == nil ? .library(request.filter) : .songs("library-ratings")
        }

        func sameRows(as other: Request) -> Bool {
            request.filter == other.filter && request.ratingOrder == other.ratingOrder && request.offset == other.offset
        }
    }

    @State private var listing: Listing?

    private func playRow(_ index: Int) {
        guard let page, let listing, page.items.indices.contains(index) else { return }
        Playback.shared.play(.track(page.items[index].key), listing.context, at: Int(page.offset) + index)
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
        VStack(spacing: 0) {
            if let page, let listing, !page.items.isEmpty {
                HStack(spacing: 8) {
                    Text(counted(page.total, "song"))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .fixedSize()
                    if page.total > Self.pageSize {
                        let end = page.offset + UInt32(page.items.count)
                        Button("Previous Page", systemImage: "chevron.backward") {
                            offset = page.offset - min(Self.pageSize, page.offset)
                        }.labelStyle(.iconOnly).disabled(page.offset == 0 || loading)
                        Text("\(page.offset + 1)–\(end)")
                            .monospacedDigit()
                            .lineLimit(1)
                            .fixedSize()
                        Button("Next Page", systemImage: "chevron.forward") {
                            offset = end
                        }.labelStyle(.iconOnly).disabled(end >= page.total || loading)
                    }
                    if loading {
                        ProgressView().controlSize(.small)
                    }
                    Spacer(minLength: 4)
                    PlayButtons(
                        target: listing.target,
                        play: { Playback.shared.play(listing.target, listing.context) },
                        shuffle: { Playback.shared.play(listing.target, listing.context, shuffle: true) }
                    )
                }
                .padding(.horizontal, 28)
                .padding(.vertical, 8)
            }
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
                    .width(min: 80, ideal: 300)
                    TableColumn("Artist", value: \.artist)
                        .width(min: 56, ideal: 180)
                    TableColumn("Album", value: \.album)
                        .width(min: 56, ideal: 200)
                    TableColumn("Plays", value: \.plays) { song in
                        Text(song.plays.formatted()).monospacedDigit()
                    }.width(min: 40, ideal: 54)
                    TableColumn("Rating", value: \.rating) { song in
                        if song.rating > 0 {
                            Label(String(song.rating), systemImage: "star.fill").monospacedDigit()
                        }
                    }.width(min: 44, ideal: 62)
                    TableColumn("") { song in
                        let track = song.track
                        FavoriteButton(key: track.key, favorite: favorites.contains(track.key), tooltip: false)
                            .opacity(favorites.contains(track.key) ? 1 : 0.3)
                    }
                    .width(28)
                    TableColumn("Time", value: \.durationMs) { song in
                        Text(song.track.durationText)
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .trailing)
                    }
                    .width(min: 54, ideal: 60)
                } rows: {
                    ForEach(rows) { track in
                        TableRow(track).draggable(track.id)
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
                    if let index = rows.firstIndex(where: { keys.contains($0.id) }) {
                        playRow(index)
                    }
                }
                .alternatingRowBackgrounds()
                .scrollContentBackground(.hidden)
            }
        }
        .onChange(of: order) {
            Self.lastOrder = order
            offset = 0
        }
        .task(id: [daemon.generation(.tracks), daemon.generation(.recents)]) {
            guard let api = daemon.api else { return }
            let updated = try? await api.getStats(.init())
            guard !Task.isCancelled else { return }
            stats = updated ?? .init()
        }
        .task(id: request) {
            guard let api = daemon.api else { return }
            if listing?.sameRows(as: request) != true { selection = [] }
            loading = true
            error = nil
            defer { loading = false }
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
                    listing = Listing(request: request, context: .with {
                        if request.ratingOrder != nil { $0.tracks.keys = ratingIndex?.keys ?? [] }
                        else { $0.filter = request.filter }
                    })
                    selection.formIntersection(answer.items.map(\.key))
                }
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error) {
                    if page == nil { self.error = Daemon.describe(error) }
                    else { daemon.raise(Notice(level: .error, text: Daemon.describe(error))) }
                }
            }
        }
    }
}

extension Track: Identifiable {
    public var id: String { key }
}

struct AlbumsPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var albums: [Album]?
    @State private var error: String?
    @State private var letters: [Kopuz_V1_LetterOffset] = []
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

    static let columns = [GridItem(.adaptive(minimum: 150, maximum: 210), spacing: 18, alignment: .top)]

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    PageHeader(verbatim: fluent("albums"))
                    if let albums, !albums.isEmpty {
                        GridStrip(count: counted(albums.count, "album")) {
                            LetterMenu(letters: letters) { index in
                                if albums.indices.contains(index) {
                                    proxy.scrollTo(albums[index].id, anchor: .top)
                                }
                            }
                            Picker("Sort By", selection: $sort) {
                                ForEach(AlbumSort.allCases) { sort in
                                    Text(sort.label).tag(sort)
                                }
                            }
                            .labelsHidden()
                            .pickerStyle(.menu)
                            .fixedSize()
                            .help("Sort By")
                        }
                    }
                    Loadable(value: albums, error: error, isEmpty: \.isEmpty, empty: ("No Albums", "square.stack")) { albums in
                        LazyVGrid(columns: Self.columns, spacing: 24) {
                            ForEach(albums, id: \.id) { album in
                                Tile(
                                    title: album.title,
                                    subtitle: album.artist,
                                    artwork: album.hasArtwork ? album.artwork : nil,
                                    target: .album(album.id),
                                    play: { Playback.shared.play(.album(album.id), .album(album.id), at: 0) },
                                    open: { shell.open(.album(id: album.id, title: album.title)) },
                                    menu: AnyView(AlbumMenu(id: album.id, title: album.title))
                                )
                            }
                        }
                        .padding(.horizontal, 28)
                        .padding(.top, 4)
                    }
                }
                .padding(.bottom, 24)
            }
        }
        .navigationTitle(fluent("albums"))
        .task(id: "\(daemon.generation(.albums))-\(sort.rawValue)") {
            guard let api = daemon.api else { return }
            letters = []
            do {
                let loaded = try await readAll { page in
                    let answer = try await api.getAlbums(.with {
                        $0.query.sort = [sort.order]
                        $0.page = page
                    })
                    return (answer.albums, answer.total)
                }
                guard !Task.isCancelled else { return }
                albums = loaded
                error = nil
                let index = try? await api.getAlbumLetters(.with { $0.sort = [sort.order] })
                guard !Task.isCancelled else { return }
                letters = index?.letters ?? []
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error), albums == nil {
                    self.error = Daemon.describe(error)
                }
            }
        }
    }
}

struct ArtistsPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var artists: [Artist]?
    @State private var error: String?
    @State private var letters: [Kopuz_V1_LetterOffset] = []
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

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    PageHeader(verbatim: fluent("artists"))
                    if let artists, !artists.isEmpty {
                        GridStrip(count: counted(artists.count, "artist")) {
                            LetterMenu(letters: letters) { index in
                                if artists.indices.contains(index) {
                                    proxy.scrollTo(artists[index].key, anchor: .top)
                                }
                            }
                            Picker("Sort By", selection: $sort) {
                                ForEach(ArtistSort.allCases) { sort in
                                    Text(sort.label).tag(sort)
                                }
                            }
                            .labelsHidden()
                            .pickerStyle(.menu)
                            .fixedSize()
                            .help("Sort By")
                        }
                    }
                    Loadable(value: artists, error: error, isEmpty: \.isEmpty, empty: ("No Artists", "music.microphone")) { artists in
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 130, maximum: 180), spacing: 18, alignment: .top)], spacing: 24) {
                            ForEach(artists, id: \.key) { artist in
                                Tile(
                                    title: artist.name,
                                    subtitle: counted(artist.trackCount, "song"),
                                    artwork: artist.hasArtwork ? artist.artwork : nil,
                                    symbol: "music.microphone",
                                    round: true,
                                    open: { shell.open(.artist(key: artist.key, name: artist.name)) },
                                    menu: AnyView(ArtistMenu(key: artist.key, name: artist.name))
                                )
                            }
                        }
                        .padding(.horizontal, 28)
                        .padding(.top, 4)
                    }
                }
                .padding(.bottom, 24)
            }
        }
        .navigationTitle(fluent("artists"))
        .task(id: "\(daemon.generation(.artists))-\(sort.rawValue)") {
            guard let api = daemon.api else { return }
            letters = []
            do {
                let loaded = try await readAll { page in
                    let answer = try await api.getArtists(.with {
                        $0.query.sort = [sort.order]
                        $0.page = page
                    })
                    return (answer.artists, answer.total)
                }
                guard !Task.isCancelled else { return }
                artists = loaded
                error = nil
                let index = try? await api.getArtistLetters(.with { $0.sort = [sort.order] })
                guard !Task.isCancelled else { return }
                letters = index?.letters ?? []
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error), artists == nil {
                    self.error = Daemon.describe(error)
                }
            }
        }
    }
}

struct PlaylistsPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var folderID: String? = nil

    var body: some View {
        let folder = daemon.folders.first { $0.id == folderID }
        let members = Set(folder?.playlistIds ?? [])
        let playlists = daemon.playlists.filter { folderID == nil || members.contains($0.id) }
        let title = folderID == nil ? fluent("playlists") : (folder?.name ?? String(localized: "Folder"))
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageHeader(verbatim: title) {
                    if let folder {
                        MoreActionsMenu { FolderMenu(folder: folder) }
                    } else if folderID == nil {
                        ViewThatFits(in: .horizontal) {
                            headerActions(iconOnly: false)
                            headerActions(iconOnly: true)
                        }
                    }
                }
                if folderID == nil, !daemon.folders.isEmpty {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 200), spacing: 12)], alignment: .leading, spacing: 12) {
                        ForEach(daemon.folders, id: \.id) { folder in
                            Button {
                                shell.open(.playlistFolder(folder.id))
                            } label: {
                                Label {
                                    Text(folder.name)
                                } icon: {
                                    Image(systemName: "folder.fill").foregroundStyle(.tint)
                                }
                                .lineLimit(1)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(12)
                                .contentShape(.rect(cornerRadius: 12))
                                .glassCard(radius: 12)
                            }
                            .buttonStyle(.plain)
                            .help(folder.name)
                            .contextMenu { FolderMenu(folder: folder) }
                        }
                    }
                    .padding(.horizontal, 28)
                    .padding(.vertical, 16)
                }
                if !playlists.isEmpty {
                    GridStrip(count: counted(playlists.count, "playlist")) { EmptyView() }
                }
                Loadable(value: playlists, error: nil, isEmpty: \.isEmpty, empty: ("No Playlists", "music.note.list")) { playlists in
                    LazyVGrid(columns: AlbumsPage.columns, spacing: 24) {
                        ForEach(playlists, id: \.id) { playlist in
                            Tile(
                                title: playlist.name,
                                subtitle: counted(playlist.trackKeys.count, "song"),
                                artwork: playlist.hasArtwork ? playlist.artwork : nil,
                                symbol: "music.note.list",
                                target: .playlist(playlist.id),
                                play: { Playback.shared.play(.playlist(playlist.id), .playlist(playlist.id), at: 0) },
                                open: { shell.open(.playlist(playlist.id)) },
                                menu: AnyView(PlaylistActions(playlist: playlist))
                            )
                        }
                    }
                    .padding(.horizontal, 28)
                    .padding(.top, 4)
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(title)
    }

    @ViewBuilder
    private func headerActions(iconOnly: Bool) -> some View {
        HStack(spacing: 8) {
            if daemon.capabilities.folders {
                Button("New Folder…", systemImage: "folder.badge.plus") { daemon.newFolder() }
                    .help("New Folder…")
            }
            if daemon.capabilities.playlists != .none {
                Button("New Playlist…", systemImage: "plus") { shell.prompt = .newPlaylist([]) }
                    .help("New Playlist…")
                Button("Import Playlist…", systemImage: "square.and.arrow.down") { shell.importingPlaylist = true }
                    .help("Import Playlist…")
            }
        }
        .labelStyle(iconOnly ? AnyLabelStyle(.iconOnly) : AnyLabelStyle(.titleAndIcon))
    }
}

private struct AnyLabelStyle: LabelStyle {
    private let render: (Configuration) -> AnyView

    init<S: LabelStyle>(_ style: S) {
        render = { AnyView(style.makeBody(configuration: $0)) }
    }

    func makeBody(configuration: Configuration) -> some View {
        render(configuration)
    }
}

struct FavoritesPage: View {
    private var daemon: Daemon { .shared }
    @State private var tracks: [Track]?
    @State private var error: String?
    private static let list = PlayTarget.songs("favorites")

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                PageHeader(verbatim: fluent("favorites")) {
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
        .navigationTitle(fluent("favorites"))
        .task(id: [daemon.generation(.favorites), daemon.generation(.tracks)]) {
            guard let api = daemon.api else { return }
            do {
                let loaded = try await readAll { page in
                    let answer = try await api.getTracks(.with {
                        $0.filter.favorite = true
                        $0.page = page
                    })
                    return (answer.items, answer.total)
                }
                guard !Task.isCancelled else { return }
                tracks = loaded
                error = nil
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error), tracks == nil {
                    self.error = Daemon.describe(error)
                }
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

/// The count and controls above a library grid, aligned with the grid's own margin.
private struct GridStrip<Controls: View>: View {
    let count: String?
    @ViewBuilder var controls: Controls

    var body: some View {
        HStack(spacing: 8) {
            Text(count ?? " ")
                .foregroundStyle(.secondary)
                .lineLimit(1)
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
