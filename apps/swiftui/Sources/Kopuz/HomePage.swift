import KopuzProto
import SwiftUI

struct HomePage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.windowIsFullScreen) private var fullScreen
    @State private var feed: Feed?
    @State private var error: String?
    @State private var forYou: [Track] = []
    @State private var attempt = 0
    @State private var addedHover = ShelfHover()
    @State private var forYouHover = ShelfHover()
    @State private var playlistsHover = ShelfHover()

    /// How many cards the grid puts in a row, so a section shows whole rows only.
    @State private var cardColumns = 3

    struct Feed: Equatable {
        var recentSongs: [Track] = []
        var jumpBackIn: [Album] = []
        var added: [Album] = []
    }

    private var hasCatalogFeed: Bool { !daemon.capabilities.pages.isEmpty }

    var body: some View {
        // As an overlay the page takes the column's size as given. Sized directly, every shelf
        // that loads or scrolls in makes the window measure the whole page again.
        Color.clear
            .overlay { page }
            .navigationTitle(fluent("home"))
            .onChange(of: daemon.activeSource?.id) {
                feed = nil
                forYou = []
                error = nil
            }
            .task(id: "\(daemon.activeSource?.id ?? "")|\(daemon.generation(.recents))|\(daemon.generation(.albums))|\(attempt)") {
                await load()
            }
    }

    private var page: some View {
        ScrollView {
            // Plain eager outer VStack so `CatalogFeed`'s `LazyVStack` is the sole lazy vertical
            // stack inside the ScrollView — scrolling never unmounts `CatalogFeed` or `PageHeader`.
            VStack(alignment: .leading, spacing: 0) {
                PageHeader(verbatim: fluent("home"))
                    .padding(.top, fullScreen ? 12 : 0)
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width in
                        guard width > 0 else { return }
                        cardColumns = CardLayout.columns(in: width)
                    }

                if hasCatalogFeed {
                    catalogHome
                } else {
                    libraryHome
                }
            }
            .padding(.bottom, fullScreen ? 28 : 24)
        }
    }

    /// Catalog-backed sources (YouTube Music, Spotify, Apple Music): mount `CatalogFeed` immediately
    /// outside `Loadable(value: feed)` so the source's home feed loads on frame 1 above the fold,
    /// never blocks on local recents, and never shifts from late-arriving `For You` mixes.
    private var catalogHome: some View {
        VStack(alignment: .leading, spacing: 28) {
            if let feed {
                let jumpAlbums = Array(feed.jumpBackIn.prefix(cardColumns))
                if !jumpAlbums.isEmpty {
                    jumpBackInSection(jumpAlbums)
                }
            }
            CatalogFeed()
        }
        .padding(.top, 16)
    }

    /// Local and server library sources without a remote catalog feed.
    private var libraryHome: some View {
        Loadable(
            value: feed,
            error: error,
            isEmpty: { feed in
                feed.recentSongs.isEmpty && feed.jumpBackIn.isEmpty && feed.added.isEmpty
                    && forYou.isEmpty && daemon.playlists.isEmpty
            },
            empty: ("Nothing Here Yet", "music.note.house"),
            emptyDescription: "Albums you add and songs you play show up here.",
            retry: {
                error = nil
                attempt += 1
            }
        ) { feed in
            VStack(alignment: .leading, spacing: 28) {
                let jumpAlbums = Array(feed.jumpBackIn.prefix(cardColumns))
                if !jumpAlbums.isEmpty {
                    jumpBackInSection(jumpAlbums)
                }

                if !feed.added.isEmpty {
                    Shelf(
                        verbatim: fluent("recently_added"),
                        tileWidth: 150,
                        seeAll: { shell.openLibrary(.albums) },
                        hover: addedHover,
                        itemCount: feed.added.count,
                        onTap: { index in
                            guard feed.added.indices.contains(index) else { return }
                            let album = feed.added[index]
                            shell.open(.album(id: album.id, title: album.title))
                        },
                        contextMenu: { index in
                            guard feed.added.indices.contains(index) else { return (nil, nil, "") }
                            let album = feed.added[index]
                            return (AnyView(AlbumMenu(id: album.id, title: album.title)), album.hasArtwork ? album.artwork : nil, album.title)
                        }
                    ) {
                        ForEach(Array(feed.added.enumerated()), id: \.element.id) { index, album in
                            Tile(
                                title: album.title,
                                subtitle: album.artist,
                                artwork: album.hasArtwork ? album.artwork : nil,
                                target: .album(album.id),
                                play: { Playback.shared.play(.album(album.id)) },
                                open: { shell.open(.album(id: album.id, title: album.title)) },
                                width: 150,
                                shelfHover: addedHover,
                                shelfIndex: index,
                                lazyMenu: { AnyView(AlbumMenu(id: album.id, title: album.title)) }
                            )
                        }
                    }
                }

                let recents = Array(feed.recentSongs.prefix(cardColumns * 2))
                if !recents.isEmpty {
                    CardSection(title: "Recently Played") {
                        ForEach(recents, id: \.key) { track in
                            songCard(track)
                        }
                    }
                }

                if !forYou.isEmpty {
                    Shelf(
                        title: "For You",
                        tileWidth: 150,
                        hover: forYouHover,
                        itemCount: forYou.count,
                        onTap: { index in
                            guard forYou.indices.contains(index) else { return }
                            Playback.shared.playSong(forYou[index], radio: daemon.capabilities.trackRadio)
                        },
                        contextMenu: { index in
                            guard forYou.indices.contains(index) else { return (nil, nil, "") }
                            let track = forYou[index]
                            return (AnyView(TrackMenu(track: track, play: { Playback.shared.playSong(track, radio: daemon.capabilities.trackRadio) })), track.hasArtwork ? track.artwork : nil, track.title)
                        }
                    ) {
                        ForEach(Array(forYou.enumerated()), id: \.element.key) { index, track in
                            let play = { Playback.shared.playSong(track, radio: daemon.capabilities.trackRadio) }
                            Tile(
                                title: track.title,
                                subtitle: track.artist,
                                artwork: track.hasArtwork ? track.artwork : nil,
                                symbol: "music.note",
                                target: .track(track.key),
                                play: play,
                                open: play,
                                width: 150,
                                shelfHover: forYouHover,
                                shelfIndex: index,
                                lazyMenu: { AnyView(TrackMenu(track: track, play: play)) }
                            )
                        }
                    }
                }

                if !daemon.playlists.isEmpty {
                    Shelf(
                        verbatim: fluent("playlists"),
                        tileWidth: 150,
                        seeAll: { shell.openLibrary(.playlists) },
                        hover: playlistsHover,
                        itemCount: daemon.playlists.count,
                        onTap: { index in
                            guard daemon.playlists.indices.contains(index) else { return }
                            shell.open(.playlist(daemon.playlists[index].id))
                        },
                        contextMenu: { index in
                            guard daemon.playlists.indices.contains(index) else { return (nil, nil, "") }
                            let playlist = daemon.playlists[index]
                            return (AnyView(PlaylistActions(playlist: playlist)), playlist.hasArtwork ? playlist.artwork : nil, playlist.name)
                        }
                    ) {
                        ForEach(Array(daemon.playlists.enumerated()), id: \.element.id) { index, playlist in
                            Tile(
                                title: playlist.name,
                                subtitle: counted(playlist.trackKeys.count, "song"),
                                artwork: playlist.hasArtwork ? playlist.artwork : nil,
                                symbol: "music.note.list",
                                target: .playlist(playlist.id),
                                play: { Playback.shared.play(.playlist(playlist.id)) },
                                open: { shell.open(.playlist(playlist.id)) },
                                width: 150,
                                shelfHover: playlistsHover,
                                shelfIndex: index,
                                lazyMenu: { AnyView(PlaylistActions(playlist: playlist)) }
                            )
                        }
                    }
                }
            }
            .padding(.top, 16)
        }
    }

    private func jumpBackInSection(_ albums: [Album]) -> some View {
        CardSection(title: "Jump Back In", seeAll: { shell.openLibrary(.albums) }) {
            ForEach(albums, id: \.id) { album in
                RowCard(
                    title: album.title,
                    subtitle: album.artist,
                    artwork: album.hasArtwork ? album.artwork : nil,
                    target: .album(album.id),
                    play: { Playback.shared.play(.album(album.id)) },
                    open: { shell.open(.album(id: album.id, title: album.title)) }
                ) {
                    AlbumMenu(id: album.id, title: album.title)
                }
            }
        }
    }

    private func songCard(_ track: Track) -> some View {
        let play = { Playback.shared.playSong(track, radio: daemon.capabilities.trackRadio) }
        return RowCard(
            title: track.title,
            subtitle: track.artist,
            artwork: track.hasArtwork ? track.artwork : nil,
            symbol: "music.note",
            target: .track(track.key),
            play: play,
            open: play,
            drag: track.key
        ) {
            TrackMenu(track: track, play: play)
        }
    }

    /// Deduplicate recent plays once at load time rather than recomputing inside `body`.
    private static func deduplicatedRecentSongs(_ tracks: [Track]) -> [Track] {
        var seen: Set<String> = []
        var unique: [Track] = []
        unique.reserveCapacity(16)
        for track in tracks where seen.insert(track.key).inserted {
            unique.append(track)
            if unique.count == 16 { break }
        }
        return unique
    }

    private func load() async {
        guard let api = daemon.api else { return }
        let fetchForYou = !hasCatalogFeed
        async let suggestions: Kopuz_V1_ForYou.OneOf_Outcome? = fetchForYou
            ? (try? await api.getForYou(.init()).outcome)
            : nil
        do {
            async let recents = api.getRecentTracks(.with { $0.limit = 60 })
            async let added: [Album] = fetchForYou
                ? (try await api.getRecentlyAddedAlbums(.with { $0.limit = 20 }).albums)
                : []
            let tracks = try await recents.items
            var order: [String] = []
            var seenAlbums = Set<String>()
            for track in tracks where !track.albumID.isEmpty && seenAlbums.insert(track.albumID).inserted {
                order.append(track.albumID)
                if order.count == 16 { break }
            }
            let albums = order.isEmpty ? [] : try await api.getAlbums(.with {
                $0.query.ids.ids = order
                $0.page.limit = UInt32(order.count)
            }).albums
            let byID = Dictionary(albums.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
            let recentAdditions = try await added
            guard !Task.isCancelled else { return }
            let fresh = Feed(
                recentSongs: Self.deduplicatedRecentSongs(tracks),
                jumpBackIn: order.compactMap { byID[$0] },
                added: recentAdditions
            )
            if feed != fresh { feed = fresh }
            error = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error), feed == nil {
                self.error = Daemon.describe(error)
            }
        }
        if fetchForYou {
            let outcome = await suggestions
            guard !Task.isCancelled else { return }
            let songs: [Track] = if case .mix(let mix)? = outcome { mix.items } else { [] }
            if forYou != songs { forYou = songs }
        } else if !forYou.isEmpty {
            forYou = []
        }
    }
}

private enum CardLayout {
    private nonisolated static let minimum: CGFloat = 240
    nonisolated static let spacing: CGFloat = 12
    nonisolated static let margin: CGFloat = 28
    static let grid = [GridItem(.adaptive(minimum: minimum), spacing: spacing)]

    /// How many cards the grid puts in a row of a page this wide.
    nonisolated static func columns(in width: CGFloat) -> Int {
        max(1, Int((width - 2 * margin + spacing) / (minimum + spacing)))
    }
}

private struct CardSection<Cards: View>: View {
    let title: LocalizedStringKey
    var seeAll: (() -> Void)?
    @ViewBuilder var cards: Cards

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: title, seeAll: seeAll)
            LazyVGrid(columns: CardLayout.grid, alignment: .leading, spacing: CardLayout.spacing) { cards }
        }
        .padding(.horizontal, CardLayout.margin)
    }
}
