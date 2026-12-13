import KopuzProto
import SwiftUI

struct HomePage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.windowIsFullScreen) private var fullScreen
    @State private var feed: Feed?
    @State private var error: String?
    @State private var topGenre: String?
    @State private var forYou: [Track] = []

    struct Feed {
        var recents: [Track] = []
        var jumpBackIn: [Album] = []
        var added: [Album] = []

        // Recent plays can arrive well after a skip, or never include a stream.
        func banner(for track: Track?) -> Banner? {
            guard let track else { return jumpBackIn.first.map(Banner.album) }
            let album = track.albumID.isEmpty ? nil : jumpBackIn.first { $0.id == track.albumID }
            return .song(track, albumArt: album?.hasArtwork == true ? album?.artwork : nil)
        }
    }

    enum Banner {
        case song(Track, albumArt: Kopuz_V1_ArtworkRef?)
        case album(Album)

        var artwork: Kopuz_V1_ArtworkRef? {
            switch self {
            case .song(let track, let albumArt): track.hasArtwork ? track.artwork : albumArt
            case .album(let album): album.hasArtwork ? album.artwork : nil
            }
        }

        var albumID: String {
            switch self {
            case .song(let track, _): track.albumID
            case .album(let album): album.id
            }
        }
    }

    var body: some View {
        let track = daemon.track
        ScrollView {
            Loadable(
                value: feed ?? (track == nil ? nil : Feed()),
                error: error,
                isEmpty: { feed in
                    track == nil && feed.recents.isEmpty && feed.jumpBackIn.isEmpty && feed.added.isEmpty
                        && daemon.playlists.isEmpty && daemon.capabilities.pages.isEmpty
                },
                empty: ("Nothing Here Yet", "music.note.house"),
                emptyDescription: "Albums you add and songs you play show up here."
            ) { feed in
                let spacing: CGFloat = fullScreen ? 28 : 34
                VStack(alignment: .leading, spacing: spacing) {
                    PageHeader("Home")
                        .padding(.bottom, 16 - spacing)
                    let banner = feed.banner(for: track)
                    if let banner {
                        Hero(banner: banner)
                    }
                    let albums = feed.jumpBackIn.filter { $0.id != banner?.albumID }
                    if !albums.isEmpty {
                        Shelf(title: "Jump Back In") {
                            ForEach(albums, id: \.id) { album in
                                albumTile(album)
                            }
                        }
                    }
                    if !feed.added.isEmpty {
                        Shelf(title: "Recently Added") {
                            ForEach(feed.added, id: \.id) { album in
                                albumTile(album)
                            }
                        }
                    }
                    if !feed.recents.isEmpty {
                        RecentlyPlayed(tracks: Array(feed.recents.prefix(12)))
                    }
                    if let topGenre {
                        Button {
                            shell.open(.genre(topGenre))
                        } label: {
                            Label("Top Genre · \(topGenre)", systemImage: "music.quarternote.3")
                        }.padding(.horizontal, 28)
                    }
                    if !forYou.isEmpty {
                        Shelf(title: "For You") {
                            ForEach(forYou, id: \.key) { track in
                                Tile(
                                    title: track.title,
                                    subtitle: track.artist,
                                    artwork: track.hasArtwork ? track.artwork : nil,
                                    symbol: "music.note",
                                    target: .track(track.key),
                                    play: { Playback.shared.playSong(track, radio: true) },
                                    open: { Playback.shared.playSong(track, radio: true) },
                                    menu: AnyView(TrackMenu(track: track, play: { Playback.shared.playSong(track, radio: true) }))
                                )
                                .frame(width: 170)
                            }
                        }
                    }
                    if !daemon.capabilities.pages.isEmpty {
                        CatalogFeed()
                    }
                    if !daemon.playlists.isEmpty {
                        Shelf(title: "Playlists", seeAll: { shell.section = .playlists }) {
                            ForEach(daemon.playlists, id: \.id) { playlist in
                                Tile(
                                    title: playlist.name,
                                    subtitle: counted(playlist.trackKeys.count, "song"),
                                    artwork: playlist.hasArtwork ? playlist.artwork : nil,
                                    symbol: "music.note.list",
                                    target: .playlist(playlist.id),
                                    play: { Playback.shared.play(.playlist(playlist.id)) },
                                    open: { shell.open(.playlist(playlist.id)) },
                                    menu: AnyView(PlaylistActions(playlist: playlist))
                                )
                                .frame(width: 170)
                            }
                        }
                    }
                }
                .padding(.top, fullScreen ? 12 : 0)
                .padding(.bottom, fullScreen ? 28 : 24)
            }
        }
        .navigationTitle("Home")
        .task(id: [daemon.generation(.recents), daemon.generation(.albums)]) { await load() }
    }

    private func albumTile(_ album: Album) -> some View {
        Tile(
            title: album.title,
            subtitle: album.artist,
            artwork: album.hasArtwork ? album.artwork : nil,
            target: .album(album.id),
            play: { Playback.shared.play(.album(album.id)) },
            open: { shell.open(.album(id: album.id, title: album.title)) },
            menu: AnyView(AlbumMenu(id: album.id, title: album.title))
        )
        .frame(width: 170)
    }

    private func load() async {
        guard let api = daemon.api else { return }
        do {
            async let recents = api.getRecentTracks(.with { $0.limit = 60 })
            async let added = api.getRecentlyAddedAlbums(.with { $0.limit = 20 })
            let tracks = try await recents.items
            var order: [String] = []
            for track in tracks where !track.albumID.isEmpty && !order.contains(track.albumID) {
                order.append(track.albumID)
            }
            order = Array(order.prefix(16))
            let albums = order.isEmpty ? [] : try await api.getAlbums(.with {
                $0.query.ids.ids = order
                $0.page.limit = UInt32(order.count)
            }).albums
            let byID = Dictionary(albums.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
            let recentAdditions = try await added.albums
            guard !Task.isCancelled else { return }
            feed = Feed(
                recents: tracks,
                jumpBackIn: order.compactMap { byID[$0] },
                added: recentAdditions
            )
            error = nil
        } catch {
            if feed == nil { self.error = String(describing: error) }
        }
        async let top = try? api.getTopGenre(.init())
        let suggestions = try? await api.getForYou(.init()).outcome
        let genre = await top
        guard !Task.isCancelled else { return }
        topGenre = genre?.hasGenre == true ? genre?.genre : nil
        if case .mix(let mix)? = suggestions { forYou = mix.items }
        else { forYou = [] }
    }
}

private struct Hero: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let banner: HomePage.Banner
    /// Starts at zero so the first pass lays out without the cover: a split view pushed wide by
    /// a too-wide first pass does not give the width back.
    @State private var width: CGFloat = 0

    var body: some View {
        let ref = banner.artwork
        HStack(alignment: .bottom, spacing: 28) {
            // The cover gives way on a narrow column (the inspector open on a small window), so
            // the hero never holds the page wider than the window. 640 fits the tallest cover
            // beside the buttons.
            if width >= 640 {
                Artwork(ref: ref, symbol: "square.stack")
                    .cover(radius: 10)
                    .shadow(color: .black.opacity(0.3), radius: 16, y: 8)
            }
            info
        }
        .padding(28)
        .containerRelativeFrame(.vertical) { length, _ in
            min(380, max(240, length * 0.38))
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background {
            Artwork(ref: ref, symbol: "square.stack")
                .scaleEffect(1.4)
                .blur(radius: 50, opaque: true)
                .saturation(1.3)
                .drawingGroup()
                .overlay {
                    LinearGradient(
                        colors: [.black.opacity(0.55), .black.opacity(0.2)],
                        startPoint: .bottomLeading,
                        endPoint: .topTrailing
                    )
                }
        }
        .clipShape(.rect(cornerRadius: 16, style: .continuous))
        .contentShape(.rect)
        .onTapGesture(perform: open)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { open() }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .padding(.horizontal, 28)
    }

    private func open() {
        switch banner {
        case .song(let track, _):
            if track.albumID.isEmpty { shell.openArtist(of: track) } else { shell.openAlbum(of: track) }
        case .album(let album):
            shell.open(.album(id: album.id, title: album.title))
        }
    }

    private var info: some View {
        VStack(alignment: .leading, spacing: 4) {
            switch banner {
            case .song(let track, _):
                let left = max(0, Int(daemon.queueLength) - Int(daemon.queueIndex ?? 0) - 1)
                let artist = left > 0 ? "\(track.artist) · \(fluent("home_queue_left", ["count": String(left)]))" : track.artist
                details(fluent(daemon.playing ? "now_playing" : "home_continue"), track.title, artist)
            case .album(let album):
                details("Jump Back In", album.title, album.artist)
            }
            ViewThatFits(in: .horizontal) {
                buttons
                buttons.labelStyle(.iconOnly)
            }
            .controlSize(.large)
            .buttonBorderShape(.capsule)
            .padding(.top, 14)
        }
        .foregroundStyle(.white)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func details(_ heading: String, _ title: String, _ artist: String) -> some View {
        Text(heading)
            .font(.caption.weight(.semibold))
            .textCase(.uppercase)
            .foregroundStyle(.white.opacity(0.7))
        Text(title)
            .font(.system(size: 34, weight: .bold))
            .lineLimit(2)
            .minimumScaleFactor(0.8)
        Text(artist)
            .font(.title3)
            .foregroundStyle(.white.opacity(0.8))
            .lineLimit(1)
    }

    @ViewBuilder
    private var buttons: some View {
        switch banner {
        case .song:
            HStack(spacing: 10) {
                Button { daemon.toggle() } label: {
                    PlayLabel(state: daemon.playing ? .playing : .paused)
                }
                .glassButton(prominent: true)
                Button("Shuffle", systemImage: "shuffle") { daemon.toggleShuffle() }
                    .glassButton(prominent: daemon.shuffle)
                    .accessibilityValue(daemon.shuffle ? "On" : "Off")
            }
        case .album(let album):
            albumButtons(album)
        }
    }

    private func albumButtons(_ album: Album) -> some View {
        let target = PlayTarget.album(album.id)
        let state = Playback.shared.state(of: target)
        let shuffling = Playback.shared.state(of: target, shuffle: true) == .loading
        return HStack(spacing: 10) {
            Button {
                Playback.shared.press(target) { Playback.shared.play(target) }
            } label: {
                PlayLabel(state: state)
            }
            .glassButton(prominent: true)
            .help(state.help)
            Button {
                Playback.shared.play(target, shuffle: true)
            } label: {
                Label {
                    Text("Shuffle")
                } icon: {
                    if shuffling { PlayGlyph(state: .loading) } else { Image(systemName: "shuffle") }
                }
            }
            .glassButton()
            .foregroundStyle(.primary)
            .help("Shuffle")
        }
    }
}

private struct RecentlyPlayed: View {
    private var daemon: Daemon { .shared }
    let tracks: [Track]

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Recently Played")
                .font(.title2.bold())
                .accessibilityAddTraits(.isHeader)
                .padding(.horizontal, 28)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 300), spacing: 18)], spacing: 0) {
                ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                    TrackRow(track: track, index: index, showsAlbum: false, oneClick: true) {
                        Playback.shared.playSong(track, radio: daemon.capabilities.trackRadio)
                    }
                }
            }
            .padding(.horizontal, 18)
        }
    }
}
