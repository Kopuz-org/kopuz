import KopuzProto
import SwiftUI

/// The current app's Home: the newest recent album as the hero, then Jump Back In, Recently
/// Added, Recently Played and the playlists.
struct HomePage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var feed: Feed?
    @State private var error: String?
    @State private var topGenre: String?
    @State private var forYou: [Track] = []

    struct Feed {
        var playingKey: String?
        var recents: [Track] = []
        var jumpBackIn: [Album] = []
        var added: [Album] = []

        func showsContinueCard(for track: Track) -> Bool {
            track.key == playingKey && (track.albumID.isEmpty || track.albumID != jumpBackIn.first?.id)
        }
    }

    var body: some View {
        ScrollView {
            Loadable(
                value: feed,
                error: error,
                isEmpty: { feed in
                    feed.recents.isEmpty && feed.jumpBackIn.isEmpty && feed.added.isEmpty
                        && daemon.playlists.isEmpty && daemon.capabilities.pages.isEmpty
                },
                empty: ("Nothing Here Yet", "music.note.house"),
                emptyDescription: "Albums you add and songs you play show up here."
            ) { feed in
                VStack(alignment: .leading, spacing: 34) {
                    PageHeader("Home")
                        .padding(.bottom, -18)
                    if let track = daemon.track, feed.showsContinueCard(for: track) {
                        ContinueCard(track: track)
                    }
                    if let hero = feed.jumpBackIn.first {
                        Hero(album: hero)
                    }
                    if feed.jumpBackIn.count > 1 {
                        Shelf(title: "Jump Back In") {
                            ForEach(feed.jumpBackIn.dropFirst(), id: \.id) { album in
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
                .padding(.bottom, 24)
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
        let playingKey = daemon.track?.key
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
                playingKey: playingKey,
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

/// The newest recent album: its cover sharp on the left over a blurred wash of itself, so a
/// thumbnail-sized cover never has to be stretched across the page.
private struct Hero: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let album: Album
    /// Starts at zero so the first pass lays out without the cover: a split view pushed wide by
    /// a too-wide first pass does not give the width back.
    @State private var width: CGFloat = 0

    var body: some View {
        let ref = album.hasArtwork ? album.artwork : nil
        HStack(alignment: .bottom, spacing: 28) {
            // The cover gives way on a narrow column (the inspector open on a small window), so
            // the hero never holds the page wider than the window. 640 fits the tallest cover
            // beside the buttons.
            if width >= 640 {
                Artwork(ref: ref, symbol: "square.stack", retainWhileLoading: true)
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
            Artwork(ref: ref, symbol: "square.stack", retainWhileLoading: true)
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
        .environment(\.colorScheme, .dark)
        .contentShape(.rect)
        .onTapGesture { shell.open(.album(id: album.id, title: album.title)) }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { shell.open(.album(id: album.id, title: album.title)) }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .padding(.horizontal, 28)
    }

    private var info: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text("Jump Back In")
                .font(.caption.weight(.semibold))
                .textCase(.uppercase)
                .foregroundStyle(.white.opacity(0.7))
            Text(album.title)
                .font(.system(size: 34, weight: .bold))
                .lineLimit(2)
                .minimumScaleFactor(0.8)
            Text(album.artist)
                .font(.title3)
                .foregroundStyle(.white.opacity(0.8))
                .lineLimit(1)
            ViewThatFits(in: .horizontal) {
                buttons
                buttons.labelStyle(.iconOnly)
            }
            .padding(.top, 14)
        }
        .foregroundStyle(.white)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var buttons: some View {
        let target = PlayTarget.album(album.id)
        let state = Playback.shared.state(of: target)
        let shuffling = Playback.shared.state(of: target, shuffle: true) == .loading
        return HStack(spacing: 10) {
            Button {
                Playback.shared.press(target) { Playback.shared.play(target) }
            } label: {
                PlayLabel(state: state)
            }
            .buttonStyle(HeroButtonStyle(filled: true))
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
            .buttonStyle(HeroButtonStyle(filled: false))
            .help("Shuffle")
        }
    }
}

/// The hero's buttons sit on a cover, not on window chrome: a solid white Play and a translucent
/// Shuffle stay legible over light and dark art alike, where glass would melt into it.
private struct HeroButtonStyle: ButtonStyle {
    let filled: Bool

    func makeBody(configuration: Configuration) -> some View {
        HeroButtonBody(configuration: configuration, filled: filled)
    }

    private struct HeroButtonBody: View {
        let configuration: Configuration
        let filled: Bool
        @State private var hovering = false

        var body: some View {
            configuration.label
                .font(.body.weight(.semibold))
                .foregroundStyle(filled ? Color.black : Color.white)
                .padding(.horizontal, 18)
                .frame(height: 34)
                .background(
                    filled ? AnyShapeStyle(.white.opacity(hovering ? 0.88 : 1)) : AnyShapeStyle(.white.opacity(hovering ? 0.3 : 0.22)),
                    in: .capsule
                )
                .opacity(configuration.isPressed ? 0.7 : 1)
                .contentShape(.capsule)
                .scrollQuietHover($hovering)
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

/// The queue the player is in, with the one button that picks it up: the song, how much is left
/// after it, and play or pause. The card itself opens the song's album, or its artist without one.
private struct ContinueCard: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let track: Track
    @State private var left = 0
    @State private var hovering = false

    var body: some View {
        HStack(spacing: 16) {
            Artwork(ref: track.hasArtwork ? track.artwork : nil)
                .cover(72, radius: 8)
            VStack(alignment: .leading, spacing: 2) {
                Text(fluent("home_continue"))
                    .font(.caption.weight(.semibold))
                    .textCase(.uppercase)
                    .foregroundStyle(.secondary)
                Text(track.title)
                    .font(.title3.bold())
                    .lineLimit(1)
                Text(left > 0 ? "\(track.artist) · \(fluent("home_queue_left", ["count": String(left)]))" : track.artist)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            Button {
                daemon.toggle()
            } label: {
                PlayLabel(state: daemon.playing ? .playing : .paused)
            }
            .buttonStyle(ActionButtonStyle(prominent: true))
        }
        .padding(14)
        .background(hovering ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.quinary), in: .rect(cornerRadius: 14, style: .continuous))
        .contentShape(.rect(cornerRadius: 14))
        .scrollQuietHover($hovering)
        .onTapGesture {
            if track.albumID.isEmpty { shell.openArtist(of: track) } else { shell.openAlbum(of: track) }
        }
        .padding(.horizontal, 28)
        .task(id: "\(daemon.queueRevision)-\(daemon.queueIndex.map(String.init) ?? "")") {
            guard let window = try? await daemon.api?.getQueue(.with { $0.limit = 1 }) else { return }
            left = max(0, Int(window.total) - Int(daemon.queueIndex ?? 0) - 1)
        }
    }
}
