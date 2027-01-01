import KopuzProto
import SwiftUI

/// What Home last showed for a source. Leaving a page discards its state, and loading Home again
/// on every visit rebuilds it shelf by shelf under the pointer.
@MainActor
final class HomeCache {
    static let shared = HomeCache()

    struct Catalog {
        let shelves: [CatalogShelf]
        let continuation: String?
        let loaded: Date
    }

    private(set) var sourceID = ""
    var feed: HomePage.Feed?
    var topGenre: String?
    var forYou: [Track] = []
    var quickDial: [Kopuz_V1_QuickDialItem] = []
    var history: [CatalogItem] = []
    var catalog: Catalog?

    /// The entry for `source`, emptied first when it held another one's.
    func entry(for source: String) -> HomeCache {
        if sourceID != source {
            sourceID = source
            feed = nil
            topGenre = nil
            forYou = []
            quickDial = []
            history = []
            catalog = nil
        }
        return self
    }

    static var current: HomeCache { shared.entry(for: Daemon.shared.activeSource?.id ?? "") }
}

struct HomePage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.windowIsFullScreen) private var fullScreen
    @State private var feed = HomeCache.current.feed
    @State private var error: String?
    @State private var topGenre = HomeCache.current.topGenre
    @State private var forYou = HomeCache.current.forYou
    @State private var refreshingForYou = false
    @State private var forYouGeneration = 0
    @State private var quickDial = HomeCache.current.quickDial
    /// What the source itself says was played last.
    @State private var history = HomeCache.current.history
    /// How many of the sections below the fold are built. One joins per frame, so opening the
    /// page never holds up a single one.
    @State private var built = 0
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

        /// The track comes from the player: recent plays can arrive well after a skip, or never
        /// include a stream.
        func banner(for track: Track?) -> Banner? {
            guard let track else { return jumpBackIn.first.map(Banner.album) }
            let album = track.albumID.isEmpty ? nil : jumpBackIn.first { $0.id == track.albumID }
            return .song(track, album: album)
        }
    }

    enum Banner {
        case song(Track, album: Album?)
        case album(Album)

        var artwork: Kopuz_V1_ArtworkRef? {
            switch self {
            case .song(let track, let album):
                track.hasArtwork ? track.artwork : (album?.hasArtwork == true ? album?.artwork : nil)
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

    private var hasCatalogFeed: Bool { !daemon.capabilities.pages.isEmpty }

    var body: some View {
        // As an overlay the page takes the column's size as given. Sized directly, every shelf
        // that loads or scrolls in makes the window measure the whole page again.
        Color.clear
            .overlay { page }
            .navigationTitle(fluent("home"))
            .onChange(of: daemon.activeSource?.id) {
                feed = nil
                topGenre = nil
                forYou = []
                quickDial = []
                history = []
                error = nil
            }
            .task(id: "\(daemon.activeSource?.id ?? "")|\(historyPage ?? "")|\(daemon.generation(.recents))|\(attempt)") {
                await loadHistory()
            }
            .task(id: "\(daemon.activeSource?.id ?? "")|\(daemon.generation(.recents))|\(daemon.generation(.albums))|\(attempt)") {
                await load()
            }
            .task(id: feed != nil || error != nil) {
                guard feed != nil || error != nil else { return }
                while built < 4, (try? await Task.sleep(for: .milliseconds(16))) != nil { built += 1 }
            }
    }

    private var page: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                PageHeader(verbatim: fluent("home"))
                    .padding(.top, fullScreen ? 12 : 0)
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width in
                        guard width > 0 else { return }
                        cardColumns = CardLayout.columns(in: width)
                    }

                if hasCatalogFeed {
                    sections(feed ?? Feed())
                } else {
                    libraryHome
                }
            }
            .padding(.bottom, fullScreen ? 28 : 24)
        }
    }

    /// Home for sources without a feed of their own.
    private var libraryHome: some View {
        Loadable(
            value: feed ?? (daemon.track == nil ? nil : Feed()),
            error: error,
            isEmpty: { feed in
                feed.recentSongs.isEmpty && feed.jumpBackIn.isEmpty && feed.added.isEmpty
                    && forYou.isEmpty && daemon.playlists.isEmpty && daemon.track == nil
            },
            empty: ("Nothing Here Yet", "music.note.house"),
            emptyDescription: "Albums you add and songs you play show up here.",
            retry: {
                error = nil
                attempt += 1
            }
        ) { feed in
            sections(feed)
        }
    }

    /// The local shelves come first: they are there at once, while the source's own feed takes a
    /// moment and grows at its end.
    private func sections(_ feed: Feed) -> some View {
        VStack(alignment: .leading, spacing: 28) {
            HomeBanner(feed: feed)
            let picks = SpeedDial.picks(
                quickDial: quickDial,
                history: history,
                recents: feed.recentSongs,
                suggestions: forYou,
                albums: feed.added + feed.jumpBackIn
            )
            if !picks.isEmpty { SpeedDial(picks: picks, columns: cardColumns) }
            JumpBackIn(feed: feed, columns: cardColumns)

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

            if built >= 1, let topGenre {
                Button {
                    shell.open(.genre(topGenre))
                } label: {
                    Label("Top Genre · \(topGenre)", systemImage: "music.quarternote.3")
                        .lineLimit(1)
                }
                .chromeButton()
                .padding(.horizontal, 28)
            }

            if built >= 2, !forYou.isEmpty {
                Shelf(
                    title: "For You",
                    tileWidth: 150,
                    refresh: { Task { await refreshForYou() } },
                    refreshing: refreshingForYou,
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

            if built >= 3, !daemon.playlists.isEmpty {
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

            if built >= 4, hasCatalogFeed {
                CatalogFeed()
            }
        }
        .padding(.top, 16)
    }

    private var historyPage: String? {
        daemon.capabilities.pages.first { $0.label.value == "catalog_page_history" }?.id
    }

    private func loadHistory() async {
        guard let api = daemon.api, let page = historyPage else { return }
        let source = daemon.activeSource?.id ?? ""
        guard let detail = try? await api.getCatalogDetail(.with {
            $0.kind = .page
            $0.id = page
        }), !Task.isCancelled else { return }
        let tracks = detail.tracks.map { track in
            CatalogItem.with {
                $0.kind = .track
                $0.id = track.key
                $0.title = track.title
                $0.track = track
            }
        }
        let items = Array((tracks + detail.shelves.flatMap(\.items)).prefix(60))
        if history != items { history = items }
        HomeCache.shared.entry(for: source).history = items
    }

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

    private func refreshForYou() async {
        guard !refreshingForYou, let api = daemon.api else { return }
        let source = daemon.activeSource?.id ?? ""
        refreshingForYou = true
        defer { refreshingForYou = false }
        let outcome = try? await api.refreshForYou(.init()).outcome
        guard !Task.isCancelled, (daemon.activeSource?.id ?? "") == source, let outcome else { return }
        let songs: [Track] = if case .mix(let mix) = outcome { mix.items } else { [] }
        forYouGeneration += 1
        forYou = songs
        HomeCache.shared.entry(for: source).forYou = songs
    }

    private func load() async {
        guard let api = daemon.api else { return }
        let source = daemon.activeSource?.id ?? ""
        let initialForYouGen = forYouGeneration
        async let suggestions = try? api.getForYou(.init()).outcome
        async let top = try? api.getTopGenre(.init())
        async let dial = try? api.getQuickDial(.with { $0.limit = 36 }).items
        do {
            async let recents = api.getRecentTracks(.with { $0.limit = 60 })
            async let added = api.getRecentlyAddedAlbums(.with { $0.limit = 20 })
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
            let recentAdditions = try await added.albums
            guard !Task.isCancelled else { return }
            let fresh = Feed(
                recentSongs: Self.deduplicatedRecentSongs(tracks),
                jumpBackIn: order.compactMap { byID[$0] },
                added: recentAdditions
            )
            if feed != fresh { feed = fresh }
            HomeCache.shared.entry(for: source).feed = fresh
            error = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error), feed == nil {
                self.error = Daemon.describe(error)
            }
        }
        let genre = await top
        guard !Task.isCancelled else { return }
        let name = genre?.hasGenre == true ? genre?.genre : nil
        if topGenre != name { topGenre = name }
        HomeCache.shared.entry(for: source).topGenre = name
        let outcome = await suggestions
        guard !Task.isCancelled else { return }
        if forYouGeneration == initialForYouGen {
            let songs: [Track] = if case .mix(let mix)? = outcome { mix.items } else { [] }
            if forYou != songs { forYou = songs }
            HomeCache.shared.entry(for: source).forYou = songs
        }
        if let dialItems = await dial, !Task.isCancelled {
            if quickDial != dialItems { quickDial = dialItems }
            HomeCache.shared.entry(for: source).quickDial = dialItems
        }
    }
}

private struct HomeBanner: View {
    let feed: HomePage.Feed

    var body: some View {
        if let banner = feed.banner(for: Daemon.shared.track) {
            NowPlayingCard(banner: banner)
        }
    }
}

private struct JumpBackIn: View {
    private var shell: Shell { .shared }
    let feed: HomePage.Feed
    let columns: Int

    var body: some View {
        let banner = feed.banner(for: Daemon.shared.track)
        let albums = feed.jumpBackIn.filter { $0.id != banner?.albumID }.prefix(columns)
        if !albums.isEmpty {
            CardSection(title: Text("Jump Back In"), seeAll: { shell.openLibrary(.albums) }) {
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
            } trailing: {}
        }
    }
}

enum CardLayout {
    private nonisolated static let minimum: CGFloat = 240
    nonisolated static let spacing: CGFloat = 12
    nonisolated static let margin: CGFloat = 28
    static let grid = [GridItem(.adaptive(minimum: minimum), spacing: spacing)]

    /// How many cards the grid puts in a row of a page this wide.
    nonisolated static func columns(in width: CGFloat) -> Int {
        max(1, Int((width - 2 * margin + spacing) / (minimum + spacing)))
    }
}

struct CardSection<Cards: View, Trailing: View>: View {
    let title: Text
    var seeAll: (() -> Void)?
    @ViewBuilder var cards: Cards
    @ViewBuilder var trailing: Trailing

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: title, seeAll: seeAll) { trailing }
            LazyVGrid(columns: CardLayout.grid, alignment: .leading, spacing: CardLayout.spacing) { cards }
        }
        .padding(.horizontal, CardLayout.margin)
    }
}

/// What plays, or the album to pick up again, as a card: cover, details and actions, and the
/// next two songs beside them when the card is wide enough.
private struct NowPlayingCard: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let banner: HomePage.Banner
    /// Starts at zero so the first pass lays out without the cover or Up Next: a split view
    /// pushed wide by a too-wide first pass does not give the width back.
    @State private var width: CGFloat = 0
    @State private var upNext: [Kopuz_V1_QueueItem] = []

    /// Below this the buttons need the cover's room, and below the next Up Next's.
    private static let coverWidth: CGFloat = 440
    private static let upNextWidth: CGFloat = 760
    /// The symbols differ in height, which would size the capsules a point apart.
    private static let labelHeight: CGFloat = 18
    private static let buttonSpacing: CGFloat = 8
    private static let favoriteSize: CGFloat = 34
    private static let buttonChrome: CGFloat = 54

    var body: some View {
        let ref = banner.artwork
        HStack(spacing: 20) {
            if showsCover {
                Artwork(ref: ref, symbol: "square.stack", size: 104)
                    .cover(104, radius: 8)
                    .shadow(color: .black.opacity(0.2), radius: 8, y: 4)
            }
            info
            if showsUpNext {
                upNextColumn
                    .frame(width: 220, alignment: .leading)
            }
        }
        .padding(20)
        .frame(maxWidth: .infinity, minHeight: 150, alignment: .leading)
        .background {
            ZStack {
                Rectangle().fill(.quaternary.opacity(0.5))
                Artwork(ref: ref, symbol: "square.stack", showsPlaceholder: false)
                    .scaleEffect(1.4)
                    .blur(radius: 50, opaque: true)
                    .saturation(1.3)
                    .mask {
                        LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing)
                    }
                    .drawingGroup()
                    .opacity(0.20)
            }
        }
        .clipShape(.rect(cornerRadius: 14, style: .continuous))
        .contentShape(.rect)
        .onTapGesture(perform: open)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { open() }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .padding(.horizontal, 28)
        .task(id: "\(daemon.track?.key ?? "")-\(daemon.queueRevision)-\(daemon.queueEpoch)-\(daemon.queueIndex.map(String.init) ?? "")") {
            await loadUpNext()
        }
    }

    private func loadUpNext() async {
        guard case .song = banner, let api = daemon.api, let index = daemon.queueIndex else {
            upNext = []
            return
        }
        guard let window = try? await api.getQueue(.with {
            $0.offset = index + 1
            $0.limit = 2
        }), !Task.isCancelled else { return }
        upNext = window.items
    }

    private func open() {
        switch banner {
        case .song(let track, _):
            if track.albumID.isEmpty { shell.openArtist(of: track) } else { shell.openAlbum(of: track) }
        case .album(let album):
            shell.open(.album(id: album.id, title: album.title))
        }
    }

    private var showsCover: Bool { width >= Self.coverWidth }

    private var showsUpNext: Bool {
        guard case .song = banner else { return false }
        return width >= Self.upNextWidth && !upNext.isEmpty
    }

    /// Whether the buttons fit with their labels. Worked out from the card's width, as trying both
    /// forms with `ViewThatFits` lays them out again on every pass over the page.
    private var labelsFit: Bool {
        var labels: [String] = []
        var needed: CGFloat = 0
        switch banner {
        case .song(let track, _):
            if !track.albumID.isEmpty { labels.append(String(localized: "Open Album")) }
            if daemon.capabilities.trackRadio { labels.append(String(localized: "Start Mix")) }
            needed = Self.favoriteSize
        case .album:
            let play = [String(localized: "Play"), String(localized: "Pause")]
            labels = [play.max { LabelWidth.of($0) < LabelWidth.of($1) } ?? "", String(localized: "Shuffle")]
            if daemon.capabilities.albumRadio { labels.append(String(localized: "Start Mix")) }
            needed = -Self.buttonSpacing
        }
        needed += labels.reduce(0) { $0 + LabelWidth.of($1) + Self.buttonChrome + Self.buttonSpacing }
        let taken: CGFloat = 40 + (showsCover ? 104 + 20 : 0) + (showsUpNext ? 220 + 20 : 0)
        return needed <= width - taken
    }

    private var info: some View {
        VStack(alignment: .leading, spacing: 3) {
            switch banner {
            case .song(let track, let album):
                details(fluent(daemon.playing ? "now_playing" : "home_continue"), track.title, byline(track.artist, album?.year))
                if let position = queuePosition {
                    Text(position)
                        .font(.system(size: 12).monospacedDigit())
                        .foregroundStyle(.tertiary)
                        .lineLimit(1)
                }
            case .album(let album):
                details(String(localized: "Jump Back In"), album.title, byline(album.artist, album.year))
            }
            Group {
                if labelsFit { buttons } else { buttons.labelStyle(.iconOnly) }
            }
            .controlSize(.large)
            .padding(.top, 10)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func byline(_ artist: String, _ year: UInt32?) -> String {
        guard let year, year > 0 else { return artist }
        return artist.isEmpty ? String(year) : "\(artist) · \(year)"
    }

    private var queuePosition: String? {
        guard let index = daemon.queueIndex, daemon.queueLength > 0 else { return nil }
        return String(localized: "Track \((Int(index) + 1).formatted()) of \(Int(daemon.queueLength).formatted()) in queue")
    }

    @ViewBuilder
    private func details(_ heading: String, _ title: String, _ byline: String) -> some View {
        Text(heading)
            .font(.system(size: 12, weight: .semibold))
            .foregroundStyle(.tint)
        Text(title)
            .font(.system(size: 22, weight: .bold))
            .lineLimit(1)
            .minimumScaleFactor(0.8)
        if !byline.isEmpty {
            Text(byline)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
                .lineLimit(1)
        }
    }

    @ViewBuilder
    private var buttons: some View {
        switch banner {
        case .song(let track, _):
            HStack(spacing: Self.buttonSpacing) {
                if !track.albumID.isEmpty {
                    Button { shell.openAlbum(of: track) } label: {
                        Label("Open Album", systemImage: "square.stack").frame(height: Self.labelHeight)
                    }
                    .chromeButton(prominent: true)
                    .help("Open Album")
                }
                if daemon.capabilities.trackRadio {
                    startMix { Playback.shared.playSong(track, radio: true) }
                }
                FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key), size: Self.favoriteSize, circle: true)
            }
        case .album(let album):
            albumButtons(album)
        }
    }

    private func startMix(_ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label("Start Mix", systemImage: "sparkles").frame(height: Self.labelHeight)
        }
        .chromeButton()
        .help("Start Mix")
    }

    private func albumButtons(_ album: Album) -> some View {
        let target = PlayTarget.album(album.id)
        let state = Playback.shared.state(of: target)
        let shuffling = Playback.shared.state(of: target, shuffle: true) == .loading
        return HStack(spacing: Self.buttonSpacing) {
            Button {
                Playback.shared.press(target) { Playback.shared.play(target) }
            } label: {
                PlayLabel(state: state).frame(height: Self.labelHeight)
            }
            .chromeButton(prominent: true)
            .help(state.help)
            Button {
                Playback.shared.play(target, shuffle: true)
            } label: {
                Label {
                    Text("Shuffle")
                } icon: {
                    if shuffling { PlayGlyph(state: .loading) } else { Image(systemName: "shuffle") }
                }
                .frame(height: Self.labelHeight)
            }
            .chromeButton()
            .help("Shuffle")
            if daemon.capabilities.albumRadio {
                startMix { daemon.play(.albumRadio(album.id)) }
            }
        }
    }

    private var upNextColumn: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(fluent("up_next"))
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(.secondary)
            ForEach(upNext, id: \.index) { item in
                upNextRow(item)
            }
        }
    }

    private func upNextRow(_ item: Kopuz_V1_QueueItem) -> some View {
        let track = item.track
        return Button {
            daemon.jump(to: item.index)
        } label: {
            HStack(spacing: 8) {
                Artwork(ref: track.hasArtwork ? track.artwork : nil, size: 28)
                    .cover(28, radius: 4)
                VStack(alignment: .leading, spacing: 1) {
                    Text(track.title)
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(.primary)
                    Text(track.artist)
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help("\(track.artist) - \(track.title)")
        .contextMenu { TrackMenu(track: track, play: { daemon.jump(to: item.index) }) }
    }
}

/// Widths of button labels, measured once each.
@MainActor
private enum LabelWidth {
    private static var known: [String: CGFloat] = [:]

    static func of(_ label: String) -> CGFloat {
        if let width = known[label] { return width }
        let width = (label as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: NSFont.systemFontSize)]).width
        known[label] = width
        return width
    }
}
