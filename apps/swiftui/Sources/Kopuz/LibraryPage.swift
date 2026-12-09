import KopuzProto
import SwiftUI

enum LibraryTab: String, CaseIterable, Identifiable {
    case songs, albums, artists, playlists

    var id: Self { self }

    var title: LocalizedStringKey {
        switch self {
        case .songs: "Songs"
        case .albums: "Albums"
        case .artists: "Artists"
        case .playlists: "Playlists"
        }
    }
}

struct LibraryPage: View {
    @SceneStorage("library.tab") private var tab: LibraryTab = .songs

    var body: some View {
        VStack(spacing: 0) {
            PageHeader(title: "Library") {
                Picker("Library", selection: $tab) {
                    ForEach(LibraryTab.allCases) { tab in
                        Text(tab.title).tag(tab)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
            }
            .padding(.bottom, 8)
            switch tab {
            case .songs: SongsTable()
            case .albums: AlbumsGrid()
            case .artists: ArtistsGrid()
            case .playlists: PlaylistsGrid()
            }
        }
        .navigationTitle("Library")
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
    @State private var order = [KeyPathComparator(\Track.album)]
    /// `tracks` in `order`, sorted once per load or click on a column rather than per redraw.
    @State private var rows: [Track] = []

    var body: some View {
        Loadable(value: tracks, error: error, isEmpty: \.isEmpty, empty: ("No Songs", "music.note")) { _ in
            Table(of: Track.self, selection: $selection, sortOrder: $order) {
                TableColumn("Title", value: \.title) { track in
                    HStack(spacing: 10) {
                        Artwork(ref: track.hasArtwork ? track.artwork : nil)
                            .cover(28, radius: 4)
                        Text(track.title)
                            .fontWeight(daemon.track?.key == track.key ? .semibold : .regular)
                            .foregroundStyle(daemon.track?.key == track.key ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                    }
                }
                .width(min: 180, ideal: 300)
                TableColumn("Artist", value: \.artist)
                    .width(min: 120, ideal: 180)
                TableColumn("Album", value: \.album)
                    .width(min: 120, ideal: 200)
                TableColumn("", value: \.durationMs) { track in
                    Text(track.durationText)
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                }
                .width(56)
                TableColumn("") { track in
                    FavoriteButton(key: track.key)
                        .opacity(daemon.isFavorite(track.key) ? 1 : 0.35)
                }
                .width(24)
            } rows: {
                ForEach(rows) { track in
                    TableRow(track).draggable(track.key)
                }
            }
            .contextMenu(forSelectionType: String.self) { keys in
                if let key = keys.first, let index = rows.firstIndex(where: { $0.key == key }) {
                    TrackMenu(track: rows[index]) { daemon.play(tracks: rows, at: index) }
                }
            } primaryAction: { keys in
                if let key = keys.first, let index = rows.firstIndex(where: { $0.key == key }) {
                    daemon.play(tracks: rows, at: index)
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
                    size: .regular,
                    play: { daemon.play(tracks: rows) },
                    shuffle: { daemon.play(tracks: rows, shuffle: true) }
                )
            }
            .padding(.horizontal, 28)
            .padding(.vertical, 8)
            .opacity(rows.isEmpty ? 0 : 1)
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
        rows = (tracks ?? []).sorted(using: order)
    }
}

extension Track: Identifiable {
    public var id: String { key }
}

struct AlbumsGrid: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var albums: [Album]?
    @State private var error: String?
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

    var body: some View {
        ScrollView {
            Loadable(value: albums, error: error, isEmpty: \.isEmpty, empty: ("No Albums", "square.stack")) { albums in
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 160, maximum: 220), spacing: 22)], spacing: 26) {
                    ForEach(albums, id: \.id) { album in
                        Tile(
                            title: album.title,
                            subtitle: album.artist,
                            artwork: album.hasArtwork ? album.artwork : nil,
                            play: { daemon.play(.album(album.id)) }
                        )
                        .onTapGesture { shell.open(.album(id: album.id, title: album.title)) }
                        .contextMenu {
                            Button("Play", systemImage: "play") { daemon.play(.album(album.id)) }
                            Button("Shuffle", systemImage: "shuffle") { daemon.play(.album(album.id), shuffle: true) }
                        }
                    }
                }
                .padding(28)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            HStack {
                Spacer()
                Picker("Sort By", selection: $sort) {
                    ForEach(AlbumSort.allCases) { sort in
                        Text(sort.label).tag(sort)
                    }
                }
                .pickerStyle(.menu)
                .fixedSize()
            }
            .padding(.horizontal, 20)
            .padding(.top, 10)
        }
        .task(id: "\(daemon.generation(.albums))-\(sort.rawValue)") {
            guard let api = daemon.api else { return }
            do {
                albums = try await readAll { page in
                    let answer = try await api.getAlbums(.with {
                        $0.query.sort = [sort.order]
                        $0.page = page
                    })
                    return (answer.albums, answer.total)
                }
                error = nil
            } catch {
                if albums == nil { self.error = String(describing: error) }
            }
        }
    }
}

struct ArtistsGrid: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var artists: [Artist]?
    @State private var error: String?

    var body: some View {
        ScrollView {
            Loadable(value: artists, error: error, isEmpty: \.isEmpty, empty: ("No Artists", "music.microphone")) { artists in
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 140, maximum: 190), spacing: 22)], spacing: 26) {
                    ForEach(artists, id: \.key) { artist in
                        Tile(
                            title: artist.name,
                            subtitle: counted(artist.trackCount, "song"),
                            artwork: artist.hasArtwork ? artist.artwork : nil,
                            symbol: "music.microphone",
                            round: true
                        )
                        .onTapGesture { shell.open(.artist(key: artist.key, name: artist.name)) }
                    }
                }
                .padding(28)
            }
        }
        .task(id: daemon.generation(.artists)) {
            guard let api = daemon.api else { return }
            do {
                artists = try await readAll { page in
                    let answer = try await api.getArtists(.with {
                        $0.query.sort = [.with { $0.field = .name }]
                        $0.page = page
                    })
                    return (answer.artists, answer.total)
                }
                error = nil
            } catch {
                if artists == nil { self.error = String(describing: error) }
            }
        }
    }
}

struct PlaylistsPage: View {
    var body: some View {
        VStack(spacing: 0) {
            PageHeader("Playlists")
            PlaylistsGrid()
        }
        .navigationTitle("Playlists")
    }
}

struct PlaylistsGrid: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some View {
        ScrollView {
            if daemon.playlists.isEmpty {
                ContentUnavailableView("No Playlists", systemImage: "music.note.list")
                    .frame(maxWidth: .infinity, minHeight: 320)
            } else {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 160, maximum: 220), spacing: 22)], spacing: 26) {
                    ForEach(daemon.playlists, id: \.id) { playlist in
                        Tile(
                            title: playlist.name,
                            subtitle: counted(playlist.trackKeys.count, "song"),
                            artwork: playlist.hasArtwork ? playlist.artwork : nil,
                            symbol: "music.note.list",
                            play: { daemon.play(.playlist(playlist.id)) }
                        )
                        .onTapGesture { shell.open(.playlist(playlist.id)) }
                    }
                }
                .padding(28)
            }
        }
    }
}

struct FavoritesPage: View {
    private var daemon: Daemon { .shared }
    @State private var tracks: [Track]?
    @State private var error: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                PageHeader(title: "Favorites") {
                    if let tracks, !tracks.isEmpty {
                        PlayButtons(
                            play: { daemon.play(tracks: tracks) },
                            shuffle: { daemon.play(tracks: tracks, shuffle: true) }
                        )
                    }
                }
                Loadable(value: tracks, error: error, isEmpty: \.isEmpty, empty: ("No Favorites", "heart")) { tracks in
                    TrackRows(tracks: tracks) { daemon.play(tracks: tracks, at: $0) }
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

struct PlayButtons: View {
    var size: ControlSize = .large
    var play: () -> Void
    var shuffle: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Button(action: play) {
                Label("Play", systemImage: "play.fill")
                    .padding(.horizontal, 6)
            }
            .glassButton(prominent: true)
            Button(action: shuffle) {
                Label("Shuffle", systemImage: "shuffle")
                    .padding(.horizontal, 2)
            }
            .glassButton()
        }
        .buttonBorderShape(.capsule)
        .controlSize(size)
    }
}
