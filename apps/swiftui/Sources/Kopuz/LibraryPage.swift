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
        .softTopEdge()
    }
}

extension View {
    /// Under a table the window toolbar keeps its background and a hairline under it that runs on
    /// across the sidebar and inspector, and stays after leaving the page. Hiding it gives the
    /// table the soft edge every other page has.
    @ViewBuilder
    func softTopEdge() -> some View {
        if #available(macOS 26.0, *) {
            scrollEdgeEffectStyle(.soft, for: .top)
                .toolbarBackgroundVisibility(.hidden, for: .windowToolbar)
        } else {
            self
        }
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
        // Read here and captured by the cells: see FavoriteButton.
        let playing = daemon.track?.key
        let favorites = daemon.favorites
        Loadable(value: tracks, error: error, isEmpty: \.isEmpty, empty: ("No Songs", "music.note")) { _ in
            Table(of: Track.self, selection: $selection, sortOrder: $order) {
                TableColumn("Title", value: \.title) { track in
                    HStack(spacing: 10) {
                        Artwork(ref: track.hasArtwork ? track.artwork : nil)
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
                TableColumn("") { track in
                    FavoriteButton(key: track.key, favorite: favorites.contains(track.key))
                        .opacity(favorites.contains(track.key) ? 1 : 0.3)
                }
                .width(24)
                TableColumn("Time", value: \.durationMs) { track in
                    Text(track.durationText)
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
                .width(44)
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

struct AlbumsPage: View {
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

    static let columns = [GridItem(.adaptive(minimum: 150, maximum: 210), spacing: 18, alignment: .top)]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageHeader("Albums")
                GridStrip(count: albums.map { counted($0.count, "album") }) {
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
                                play: { daemon.play(.album(album.id)) },
                                open: { shell.open(.album(id: album.id, title: album.title)) },
                                menu: AnyView(PlayShuffleMenu(
                                    play: { daemon.play(.album(album.id)) },
                                    shuffle: { daemon.play(.album(album.id), shuffle: true) }
                                ))
                            )
                        }
                    }
                    .padding(.horizontal, 28)
                    .padding(.top, 4)
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle("Albums")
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

struct ArtistsPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var artists: [Artist]?
    @State private var error: String?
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
                                open: { shell.open(.artist(key: artist.key, name: artist.name)) }
                            )
                        }
                    }
                    .padding(.horizontal, 28)
                    .padding(.top, 4)
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle("Artists")
        .task(id: "\(daemon.generation(.artists))-\(sort.rawValue)") {
            guard let api = daemon.api else { return }
            do {
                artists = try await readAll { page in
                    let answer = try await api.getArtists(.with {
                        $0.query.sort = [sort.order]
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
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageHeader("Playlists")
                GridStrip(count: daemon.playlists.isEmpty ? nil : counted(daemon.playlists.count, "playlist")) { EmptyView() }
                Loadable(value: daemon.playlists, error: nil, isEmpty: \.isEmpty, empty: ("No Playlists", "music.note.list")) { playlists in
                    LazyVGrid(columns: AlbumsPage.columns, spacing: 24) {
                        ForEach(playlists, id: \.id) { playlist in
                            Tile(
                                title: playlist.name,
                                subtitle: counted(playlist.trackKeys.count, "song"),
                                artwork: playlist.hasArtwork ? playlist.artwork : nil,
                                symbol: "music.note.list",
                                play: { daemon.play(.playlist(playlist.id)) },
                                open: { shell.open(.playlist(playlist.id)) },
                                menu: AnyView(PlayShuffleMenu(
                                    play: { daemon.play(.playlist(playlist.id)) },
                                    shuffle: { daemon.play(.playlist(playlist.id), shuffle: true) }
                                ))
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
                    TrackRows(tracks: tracks, separators: true) { daemon.play(tracks: tracks, at: $0) }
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
        // Icons alone when the labels do not fit, so the pair never holds a narrow column (the
        // inspector open on a small window) wider than the window.
        ViewThatFits(in: .horizontal) {
            buttons
            buttons.labelStyle(.iconOnly)
        }
    }

    private var buttons: some View {
        HStack(spacing: 10) {
            Button(action: play) {
                Label("Play", systemImage: "play.fill")
            }
            .buttonStyle(PlayButtonStyle(prominent: true, height: height))
            .help("Play")
            Button(action: shuffle) {
                Label("Shuffle", systemImage: "shuffle")
            }
            .buttonStyle(PlayButtonStyle(prominent: false, height: height))
            .help("Shuffle")
        }
    }

    private var height: CGFloat { size == .large ? 34 : 28 }
}

/// Play filled with the accent and Shuffle on plain glass. Prominent and tinted glass both lose
/// their tint and grey their label while the window is not key, which made both read as
/// disabled, so Play takes a solid fill and the label colours are set here.
private struct PlayButtonStyle: ButtonStyle {
    let prominent: Bool
    let height: CGFloat
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: height >= 34 ? 14 : 13, weight: .semibold))
            .foregroundStyle(prominent ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
            .padding(.horizontal, height >= 34 ? 20 : 14)
            .frame(height: height)
            .modifier(PlayButtonBacking(prominent: prominent))
            .contentShape(.capsule)
            .opacity(enabled ? (configuration.isPressed ? 0.75 : 1) : 0.4)
    }
}

private struct PlayButtonBacking: ViewModifier {
    let prominent: Bool

    func body(content: Content) -> some View {
        if prominent {
            content.background(Color.accentColor, in: .capsule)
        } else if #available(macOS 26.0, *) {
            content.glassEffect(.regular.interactive(), in: .capsule)
        } else {
            content.background(.quaternary, in: .capsule)
        }
    }
}

/// The menu a collection tile offers from its "more" button and on a secondary click.
struct PlayShuffleMenu: View {
    var play: () -> Void
    var shuffle: () -> Void

    var body: some View {
        Button("Play", systemImage: "play", action: play)
        Button("Shuffle", systemImage: "shuffle", action: shuffle)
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
