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

/// Every track in a sortable table. Sorting happens here, since the whole library is loaded, and
/// playing a row queues the table in the order it shows.
struct SongsTable: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var tracks: [Track]?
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
    /// `tracks` in `order`, sorted once per load or click on a column rather than per redraw.
    @State private var rows: [Song] = []
    private static let list = PlayTarget.songs("library")

    private func playRow(_ index: Int) {
        Playback.shared.play(row: index, of: rows.map(\.track), in: Self.list)
    }

    var body: some View {
        // Read here and captured by the cells: see FavoriteButton.
        let playing = daemon.track?.key
        let starting = Playback.shared.startingTrack
        let favorites = daemon.favorites
        Loadable(value: tracks, error: error, isEmpty: \.isEmpty, empty: ("No Songs", "music.note")) { _ in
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
                    TableRow(track).draggable(track.id)
                }
            }
            .contextMenu(forSelectionType: String.self) { keys in
                if keys.count == 1, let key = keys.first, let index = rows.firstIndex(where: { $0.id == key }) {
                    TrackMenu(track: rows[index].track) { playRow(index) }
                } else if keys.count > 1 {
                    let picked = rows.filter { keys.contains($0.id) }.map(\.track)
                    TrackMenu(tracks: picked) { Playback.shared.play(.songs("library-selection"), tracks: picked) }
                }
            } primaryAction: { keys in
                if let key = keys.first, let index = rows.firstIndex(where: { $0.id == key }) {
                    playRow(index)
                }
            }
            .alternatingRowBackgrounds()
        }
        .onChange(of: order) { resort() }
        .safeAreaInset(edge: .top, spacing: 0) {
            HStack {
                Text(counted(rows.count, "song"))
                    .foregroundStyle(.secondary)
                Spacer()
                PlayButtons(
                    target: Self.list,
                    play: { Playback.shared.play(Self.list, tracks: rows.map(\.track)) },
                    shuffle: { Playback.shared.play(Self.list, tracks: rows.map(\.track), shuffle: true) }
                )
            }
            .padding(.horizontal, 28)
            .padding(.vertical, 8)
            .opacity(rows.isEmpty ? 0 : 1)
        }
        .task(id: [daemon.generation(.tracks), daemon.generation(.recents)]) {
            guard let api = daemon.api else { return }
            let updated = try? await api.getStats(.init())
            guard !Task.isCancelled else { return }
            stats = updated ?? .init()
            resort()
        }
        .task(id: daemon.generation(.tracks)) {
            guard let api = daemon.api else { return }
            do {
                tracks = try await readAll { page in
                    let answer = try await api.getTracks(.with { $0.page = page })
                    return (answer.items, answer.total)
                }
                error = nil
                resort()
            } catch {
                if tracks == nil { self.error = String(describing: error) }
            }
        }
    }

    private func resort() {
        rows = (tracks ?? []).map { track in
            Song(track: track, plays: stats.listenCounts[track.key] ?? 0, rating: stats.ratings[track.key] ?? 0)
        }.sorted(using: order)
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
    @State private var position = ScrollPosition(idType: String.self)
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
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageHeader("Albums")
                GridStrip(count: albums.map { counted($0.count, "album") }) {
                    LetterMenu(letters: letters) { index in
                        if let albums, albums.indices.contains(index) {
                            position.scrollTo(id: albums[index].id, anchor: .top)
                        }
                    }
                    Picker("Sort By", selection: $sort) {
                        ForEach(AlbumSort.allCases) { sort in
                            Text(sort.label).tag(sort)
                        }
                    }
                    .pickerStyle(.menu)
                    .fixedSize()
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
                            .id(album.id)
                        }
                    }
                    .scrollTargetLayout()
                    .padding(.horizontal, 28)
                    .padding(.top, 4)
                }
            }
            .padding(.bottom, 24)
        }
        .scrollPosition($position)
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
                if albums == nil { self.error = String(describing: error) }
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
    @State private var position = ScrollPosition(idType: String.self)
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
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageHeader("Artists")
                GridStrip(count: artists.map { counted($0.count, "artist") }) {
                    LetterMenu(letters: letters) { index in
                        if let artists, artists.indices.contains(index) {
                            position.scrollTo(id: artists[index].key, anchor: .top)
                        }
                    }
                    Picker("Sort By", selection: $sort) {
                        ForEach(ArtistSort.allCases) { sort in
                            Text(sort.label).tag(sort)
                        }
                    }
                    .pickerStyle(.menu)
                    .fixedSize()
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
                            .id(artist.key)
                        }
                    }
                    .scrollTargetLayout()
                    .padding(.horizontal, 28)
                    .padding(.top, 4)
                }
            }
            .padding(.bottom, 24)
        }
        .scrollPosition($position)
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
                if artists == nil { self.error = String(describing: error) }
            }
        }
    }
}

struct PlaylistsPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageHeader(title: "Playlists") {
                    if daemon.capabilities.playlists != .none {
                        Button("New Playlist…", systemImage: "plus") { shell.prompt = .newPlaylist([]) }
                        Button("Import Playlist…", systemImage: "square.and.arrow.down") { shell.importingPlaylist = true }
                    }
                }
                GridStrip(count: daemon.playlists.isEmpty ? nil : counted(daemon.playlists.count, "playlist")) { EmptyView() }
                Loadable(value: daemon.playlists, error: nil, isEmpty: \.isEmpty, empty: ("No Playlists", "music.note.list")) { playlists in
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
        .navigationTitle("Playlists")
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

/// The count and controls above a library grid, aligned with the grid's own margin.
private struct GridStrip<Controls: View>: View {
    let count: String?
    @ViewBuilder var controls: Controls

    var body: some View {
        HStack {
            Text(count ?? " ")
                .foregroundStyle(.secondary)
            Spacer()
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
            Menu("Jump to Letter", systemImage: "textformat.abc") {
                ForEach(letters, id: \.letter) { item in
                    Button(item.letter) { jump(Int(item.offset)) }
                }
            }.fixedSize()
        }
    }
}
