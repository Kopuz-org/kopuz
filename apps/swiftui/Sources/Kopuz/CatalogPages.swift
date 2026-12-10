import KopuzProto
import SwiftUI

typealias CatalogItem = Kopuz_V1_CatalogItem
typealias CatalogShelf = Kopuz_V1_CatalogShelf

/// One shelf of a source's catalog, drawn the way the source lays it out: covers in a row or a
/// grid, songs as rows, or one large feature.
struct CatalogShelfView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let shelf: CatalogShelf
    /// A preview of the shelf in a row of others: a grid of bare links folds into chips.
    var compact = false

    var body: some View {
        let tracks = shelf.items.filter(\.hasTrack).map(\.track)
        let rows = (shelf.layout == .list || shelf.layout == .trackGrid) && tracks.count == shelf.items.count
        let mixed = shelf.layout == .list || shelf.layout == .trackGrid
        // Items with no picture at all (moods, genres) are links by name, not covers.
        let bare = !shelf.items.isEmpty && !shelf.items.contains(where: \.hasArtwork)
        if bare, shelf.layout == .grid, !compact {
            VStack(alignment: .leading, spacing: 10) {
                heading
                    .padding(.horizontal, 28)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 170, maximum: 240), spacing: 18)], alignment: .leading, spacing: 18) {
                    ForEach(Array(shelf.items.enumerated()), id: \.offset) { _, item in
                        CategoryCard(title: item.title) { shell.open(item) }
                            .contextMenu { CatalogItemMenu(item: item) }
                    }
                }
                .padding(.horizontal, 28)
            }
        } else if bare {
            VStack(alignment: .leading, spacing: 10) {
                heading
                    .padding(.horizontal, 28)
                ScrollView(.horizontal) {
                    LazyHStack(spacing: 8) {
                        ForEach(Array(shelf.items.enumerated()), id: \.offset) { _, item in
                            Button(item.title) { shell.open(item) }
                                .buttonStyle(ActionButtonStyle())
                                .contextMenu { CatalogItemMenu(item: item) }
                        }
                    }
                    .padding(.vertical, 2)
                }
                .scrollIndicators(.never)
                .shelfOverflow()
            }
        } else {
            shelfBody(tracks: tracks, rows: rows, mixed: mixed)
        }
    }

    @ViewBuilder
    private func shelfBody(tracks: [Track], rows: Bool, mixed: Bool) -> some View {
        switch rows ? .list : (mixed ? .carousel : shelf.layout) {
        case .list:
            VStack(alignment: .leading, spacing: 10) {
                heading
                    .padding(.horizontal, 28)
                LazyVGrid(columns: shelf.layout == .trackGrid
                    ? [GridItem(.flexible(), spacing: 18), GridItem(.flexible(), spacing: 18)]
                    : [GridItem(.flexible())], spacing: 0) {
                    ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                        TrackRow(track: track, index: index, showsAlbum: shelf.layout == .list) {
                            daemon.play(tracks: tracks, at: index)
                        }
                    }
                }
                .padding(.horizontal, 18)
            }
        case .grid:
            VStack(alignment: .leading, spacing: 10) {
                heading
                    .padding(.horizontal, 28)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 150, maximum: 210), spacing: 18)], alignment: .leading, spacing: 24) {
                    ForEach(Array(shelf.items.enumerated()), id: \.offset) { index, item in
                        tile(item, index: index, tracks: tracks)
                    }
                }
                .padding(.horizontal, 28)
            }
        default:
            VStack(alignment: .leading, spacing: 10) {
                heading
                    .padding(.horizontal, 28)
                ScrollView(.horizontal) {
                    LazyHStack(alignment: .top, spacing: 18) {
                        ForEach(Array(shelf.items.enumerated()), id: \.offset) { index, item in
                            tile(item, index: index, tracks: tracks)
                                .frame(width: shelf.layout == .hero ? 300 : 170)
                        }
                    }
                    .padding(.bottom, 6)
                }
                .scrollIndicators(.never)
                .shelfOverflow()
            }
        }
    }

    private var heading: some View {
        VStack(alignment: .leading, spacing: 2) {
            if shelf.hasStrapline, !shelf.strapline.isEmpty {
                Text(shelf.strapline)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .textCase(.uppercase)
                    .lineLimit(1)
            }
            SectionHeading(verbatim: shelf.title, more: more)
                .lineLimit(1)
        }
    }

    private var more: (() -> Void)? {
        guard shelf.hasMoreRef, !shelf.moreRef.isEmpty else { return nil }
        return {
            shell.open(.catalog(kind: shelf.moreKind == .unknown ? .page : shelf.moreKind, id: shelf.moreRef, title: shelf.title))
        }
    }

    private func tile(_ item: CatalogItem, index: Int, tracks: [Track]) -> some View {
        Tile(
            title: item.title,
            subtitle: item.hasSubtitle ? item.subtitle : "",
            artwork: item.hasArtwork ? item.artwork : nil,
            symbol: item.kind.symbol,
            round: item.kind == .artist,
            play: item.kind.playable ? { play(item, tracks: tracks) } : nil,
            open: {
                if item.hasTrack, let at = tracks.firstIndex(where: { $0.key == item.track.key }) {
                    daemon.play(tracks: tracks, at: at)
                } else {
                    shell.open(item)
                }
            },
            menu: AnyView(CatalogItemMenu(item: item))
        )
    }

    private func play(_ item: CatalogItem, tracks: [Track]) {
        if item.hasTrack, let at = tracks.firstIndex(where: { $0.key == item.track.key }) {
            daemon.play(tracks: tracks, at: at)
        } else {
            daemon.playCatalog(kind: item.kind, id: item.id)
        }
    }
}

struct CatalogItemMenu: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let item: CatalogItem

    var body: some View {
        if item.hasTrack {
            TrackMenu(track: item.track) { daemon.play(tracks: [item.track]) }
            CatalogItemExtras(item: item)
        } else {
            if item.kind.playable {
                Button("Play", systemImage: "play") { daemon.playCatalog(kind: item.kind, id: item.id) }
                Button("Shuffle", systemImage: "shuffle") { daemon.playCatalog(kind: item.kind, id: item.id, shuffle: true) }
            }
            if item.kind == .playlist, daemon.capabilities.playlistRadio {
                Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(item.id)) }
            }
            if item.kind == .album, daemon.capabilities.albumRadio {
                Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.albumRadio(item.id)) }
            }
            Button("Open", systemImage: "arrow.up.right") { shell.open(item) }
            if item.hasWebURL, let url = URL(string: item.webURL) {
                Divider()
                ShareLink(item: url)
                Button("Copy Link", systemImage: "link") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(url.absoluteString, forType: .string)
                }
            }
            CatalogItemExtras(item: item)
        }
    }
}

extension Kopuz_V1_CatalogItemKind {
    static let unknown = catalogItemUnknown
    static let track = catalogItemTrack
    static let album = catalogItemAlbum
    static let playlist = catalogItemPlaylist
    static let artist = catalogItemArtist
    static let mood = catalogItemMood
    static let podcast = catalogItemPodcast
    static let episode = catalogItemEpisode
    static let video = catalogItemVideo
    static let page = catalogItemPage

    var symbol: String {
        switch self {
        case .artist: "music.microphone"
        case .playlist: "music.note.list"
        case .podcast, .episode: "mic"
        case .video: "play.rectangle"
        case .mood, .page: "square.grid.2x2"
        default: "square.stack"
        }
    }

    var playable: Bool {
        switch self {
        case .album, .playlist, .track, .episode, .video: true
        default: false
        }
    }

    var title: LocalizedStringKey {
        switch self {
        case .album: "Album"
        case .playlist: "Playlist"
        case .artist: "Artist"
        case .podcast: "Podcast"
        case .episode: "Episode"
        case .video: "Video"
        default: ""
        }
    }
}

extension Daemon {
    /// Play a catalog album or playlist: its songs as the source lists them.
    func playCatalog(kind: Kopuz_V1_CatalogItemKind, id: String, shuffle: Bool = false) {
        Task {
            let detail = await perform { try await $0.getCatalogDetail(.with {
                $0.kind = kind
                $0.id = id
            }) }
            guard let detail, !detail.tracks.isEmpty else { return }
            play(tracks: detail.tracks, shuffle: shuffle ? true : nil)
        }
    }
}

/// A source's album, playlist, artist or page, with its songs and the shelves under them.
struct CatalogDetailPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let kind: Kopuz_V1_CatalogItemKind
    let id: String
    let title: String
    @State private var detail: Kopuz_V1_CatalogDetail?
    @State private var error: String?
    @State private var chip: String?
    @State private var loadingMore = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 34) {
                header
                if let detail, !detail.chips.isEmpty {
                    chips(detail.chips)
                }
                Loadable(value: detail, error: error, isEmpty: Self.isEmpty, empty: ("Nothing Here", kind.symbol)) { detail in
                    content(detail)
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(detail?.title ?? title)
        .task(id: chip ?? id) { await load() }
    }

    @ViewBuilder
    private var header: some View {
        if let detail, detail.header == .artist {
            ArtistHeader(
                name: detail.title,
                artwork: detail.hasArtwork ? detail.artwork : nil,
                facts: facts(detail),
                summary: detail.hasDescription_p ? detail.description_p : ""
            ) {
                actions(detail)
            }
        } else if let detail, detail.header == .detail {
            DetailHeader(
                title: detail.title,
                artwork: detail.hasArtwork ? detail.artwork : nil,
                mosaic: detail.hasArtwork ? [] : distinctCovers(detail.tracks),
                symbol: kind.symbol,
                facts: facts(detail),
                summary: detail.hasDescription_p ? detail.description_p : ""
            ) {
                if detail.hasSubtitle {
                    if detail.hasArtistKey, !detail.artistKey.isEmpty {
                        Button(detail.subtitle) {
                            shell.open(.catalog(kind: .artist, id: detail.artistKey, title: detail.subtitle))
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(.tint)
                        .help("Go to Artist")
                    } else {
                        Text(detail.subtitle).foregroundStyle(.secondary)
                    }
                }
            } actions: {
                actions(detail)
            }
        } else {
            PageHeader(title: LocalizedStringKey(detail?.title ?? title)) {
                if let detail, detail.hasPlaybackID {
                    PlayButtons {
                        daemon.playCatalog(kind: .playlist, id: detail.playbackID)
                    } shuffle: {
                        daemon.playCatalog(kind: .playlist, id: detail.playbackID, shuffle: true)
                    }
                }
            }
        }
    }

    private static func isEmpty(_ detail: Kopuz_V1_CatalogDetail) -> Bool {
        detail.tracks.isEmpty && detail.shelves.isEmpty
    }

    @ViewBuilder
    private func content(_ detail: Kopuz_V1_CatalogDetail) -> some View {
        if !detail.tracks.isEmpty {
            let album = kind == Kopuz_V1_CatalogItemKind.album
            VStack(alignment: .leading, spacing: 14) {
                TrackRows(tracks: detail.tracks, numbered: album, showsAlbum: !album) {
                    daemon.play(tracks: detail.tracks, at: $0)
                }
                .padding(.horizontal, 18)
                if detail.header == .detail, !detail.hasContinuation {
                    Text(songsAndLength(detail.tracks))
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 28)
                }
            }
        }
        ForEach(Array(detail.shelves.enumerated()), id: \.offset) { _, shelf in
            CatalogShelfView(shelf: shelf)
        }
        if detail.hasContinuation {
            Button(loadingMore ? "Loading…" : "Load More") { Task { await more() } }
                .disabled(loadingMore)
                .frame(maxWidth: .infinity)
                .whileVisible(detail.continuation) { await more() }
        }
    }

    private func actions(_ detail: Kopuz_V1_CatalogDetail) -> some View {
        HStack(spacing: 10) {
            if !detail.tracks.isEmpty {
                PlayButtons {
                    daemon.play(tracks: detail.tracks)
                } shuffle: {
                    if detail.hasShuffleRadio {
                        daemon.play(.playlistRadio(detail.shuffleRadio))
                    } else {
                        daemon.play(tracks: detail.tracks, shuffle: true)
                    }
                }
            } else if detail.hasShuffleRadio {
                Button("Shuffle", systemImage: "shuffle") { daemon.play(.playlistRadio(detail.shuffleRadio)) }
                    .buttonStyle(ActionButtonStyle(prominent: true))
            } else if detail.hasPlaybackID {
                Button("Play", systemImage: "play.fill") { daemon.playCatalog(kind: .playlist, id: detail.playbackID) }
                    .buttonStyle(ActionButtonStyle(prominent: true))
            }
            if detail.hasMixRadio {
                Button("Radio", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(detail.mixRadio)) }
                    .buttonStyle(ActionButtonStyle())
            }
            if detail.actions.hasSaveRef, daemon.capabilities.save {
                let saved = detail.actions.saved
                Button(saved ? "Saved" : "Save", systemImage: saved ? "checkmark" : "plus") {
                    act { try await $0.save(.with {
                        $0.itemRef = detail.actions.saveRef
                        $0.saved = !saved
                    }) }
                }
                .buttonStyle(ActionButtonStyle())
            }
            if detail.actions.hasFollowRef, daemon.capabilities.follow {
                let followed = detail.actions.followed
                Button(followed ? "Following" : "Follow", systemImage: followed ? "checkmark" : "person.badge.plus") {
                    act { try await $0.follow(.with {
                        $0.artistRef = detail.actions.followRef
                        $0.follow = !followed
                    }) }
                }
                .buttonStyle(ActionButtonStyle())
            }
            if detail.hasWebURL, let url = URL(string: detail.webURL) {
                ShareLink(item: url) {
                    Image(systemName: "square.and.arrow.up")
                }
                .buttonStyle(ActionButtonStyle(circle: true))
                .help("Share")
            }
        }
    }

    private func chips(_ chips: [Kopuz_V1_CatalogChip]) -> some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(chips, id: \.id) { item in
                    let selected = chip == item.id || (chip == nil && item.selected)
                    Button(item.label) { chip = item.id }
                        .glassButton(prominent: selected)
                        .buttonBorderShape(.capsule)
                }
            }
        }
        .scrollIndicators(.never)
        .shelfOverflow()
    }

    private func facts(_ detail: Kopuz_V1_CatalogDetail) -> String {
        var facts: [String] = []
        if detail.hasYear { facts.append(detail.year) }
        if detail.header != .detail, !detail.tracks.isEmpty { facts.append(counted(detail.tracks.count, "song")) }
        if detail.hasMonthlyListeners { facts.append(detail.monthlyListeners) }
        if detail.hasPlays { facts.append(detail.plays) }
        if detail.hasOwner { facts.append(detail.owner) }
        return facts.joined(separator: " · ")
    }

    private func load() async {
        let request = Kopuz_V1_CatalogDetailRequest.with {
            $0.kind = kind
            $0.id = chip ?? id
        }
        guard let api = daemon.api else { return }
        do {
            detail = try await api.getCatalogDetail(request)
            error = nil
        } catch {
            if detail == nil { self.error = Daemon.describe(error) }
        }
    }

    private func more() async {
        guard !loadingMore, let current = detail, current.hasContinuation else { return }
        loadingMore = true
        defer { loadingMore = false }
        let request = Kopuz_V1_CatalogDetailRequest.with {
            $0.kind = kind
            $0.id = chip ?? id
            $0.continuation = current.continuation
        }
        guard let next = await daemon.perform({ try await $0.getCatalogDetail(request) }),
              detail?.continuation == current.continuation else { return }
        detail?.tracks += next.tracks
        detail?.shelves += next.shelves
        if next.hasContinuation { detail?.continuation = next.continuation } else { detail?.clearContinuation() }
    }

    private func act(_ call: @escaping @Sendable (KopuzClient) async throws -> Kopuz_V1_Unit) {
        Task {
            _ = await daemon.perform(call)
            await load()
        }
    }
}

/// The source's home feed, one shelf after another, read further as it scrolls.
struct CatalogFeed: View {
    private var daemon: Daemon { .shared }
    @State private var shelves: [CatalogShelf] = []
    @State private var continuation: String?

    var body: some View {
        LazyVStack(alignment: .leading, spacing: 34) {
            ForEach(Array(shelves.enumerated()), id: \.offset) { _, shelf in
                CatalogShelfView(shelf: shelf)
            }
            if let continuation {
                ProgressView()
                    .frame(maxWidth: .infinity)
                    .whileVisible(continuation) { await load(after: continuation) }
            }
        }
        .task(id: daemon.activeSource?.id) {
            shelves = []
            continuation = nil
            await load(after: nil)
        }
    }

    /// The first page, or the one after `token` while it is still the next one to read.
    private func load(after token: String?) async {
        let request = Kopuz_V1_CatalogRequest.with { if let token { $0.continuation = token } }
        guard let page = await daemon.perform({ try await $0.getCatalog(request) }),
              !Task.isCancelled, token == continuation else { return }
        shelves = token == nil ? page.shelves : shelves + page.shelves
        continuation = page.hasContinuation ? page.continuation : nil
    }
}

extension View {
    /// Run `load` while this view is on screen, again each time `token` changes; an end-of-list
    /// marker uses it to read the next page for as long as the end stays in sight.
    func whileVisible(_ token: String, _ load: @escaping @MainActor () async -> Void) -> some View {
        modifier(WhileVisible(token: token, load: load))
    }
}

private struct WhileVisible: ViewModifier {
    let token: String
    let load: @MainActor () async -> Void
    @State private var visible = false

    func body(content: Content) -> some View {
        content
            .onScrollVisibilityChange(threshold: 0.01) { visible = $0 }
            .task(id: "\(visible)|\(token)") {
                if visible { await load() }
            }
    }
}

/// Mixes the source makes, albums never played and favorites not heard in a while.
struct DiscoverPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var rows: Kopuz_V1_DiscoverRows?
    @State private var forYou: Kopuz_V1_ForYou?
    @State private var error: String?
    @State private var refreshing = false
    @State private var pageRows: [String: CatalogShelf] = [:]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 34) {
                PageHeader(title: "Discover") {
                    Button("Refresh", systemImage: "arrow.clockwise") { Task { await refresh() } }
                        .labelStyle(.iconOnly)
                        .disabled(refreshing)
                }
                .padding(.bottom, -18)
                if !pages.isEmpty {
                    SourcePageChips(pages: pages)
                        .padding(.bottom, -14)
                }
                if case .mix(let mix)? = forYou?.outcome, !mix.items.isEmpty {
                    ForYouCard(tracks: mix.items)
                }
                if daemon.capabilities.discover {
                    discoverRows
                }
                ForEach(pages.filter(\.landing), id: \.id) { page in
                    if let shelf = pageRows[page.id] {
                        CatalogShelfView(shelf: shelf, compact: true)
                    }
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle("Discover")
        .task(id: daemon.activeSource?.id) { await load() }
        .task(id: daemon.activeSource?.id) { await loadPageRows() }
    }

    /// Each page the source marks for the landing, previewed by its first shelf that holds
    /// anything under the page's own name; the heading opens the whole page.
    private func loadPageRows() async {
        for page in pages where page.landing {
            let request = Kopuz_V1_CatalogDetailRequest.with {
                $0.kind = .page
                $0.id = page.id
            }
            let detail = await daemon.perform { try await $0.getCatalogDetail(request) }
            guard !Task.isCancelled else { return }
            guard var first = detail?.shelves.first(where: { !$0.items.isEmpty }) else {
                pageRows[page.id] = nil
                continue
            }
            first.title = page.label.string
            first.clearStrapline()
            first.moreRef = page.id
            first.moreKind = .page
            pageRows[page.id] = first
        }
    }

    /// The pages the source publishes past its home feed, which Home already shows.
    private var pages: [Kopuz_V1_PageEntry] {
        daemon.capabilities.pages.filter { $0.label.value != "home" }
    }

    private var discoverRows: some View {
        Loadable(value: rows, error: error, isEmpty: { $0.mixes.isEmpty && $0.neverPlayed.isEmpty && $0.forgottenFavorites.isEmpty }, empty: ("Nothing to Discover Yet", "sparkles")) { rows in
            if !rows.mixes.isEmpty {
                CatalogShelfView(shelf: .with {
                    $0.title = String(localized: "Mixes for You")
                    $0.items = rows.mixes
                })
            }
            if !rows.neverPlayed.isEmpty {
                Shelf(title: "Never Played") {
                    ForEach(rows.neverPlayed, id: \.id) { album in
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
                        .frame(width: 170)
                    }
                }
            }
            if !rows.forgottenFavorites.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeading(title: "Forgotten Favorites")
                        .padding(.horizontal, 28)
                    TrackRows(tracks: Array(rows.forgottenFavorites.prefix(20))) {
                        daemon.play(tracks: rows.forgottenFavorites, at: $0)
                    }
                    .padding(.horizontal, 18)
                }
            }
        }
    }

    private func load() async {
        guard daemon.capabilities.discover, let api = daemon.api else { return }
        do {
            rows = try await api.getDiscoverRows(.init())
            error = nil
        } catch {
            if rows == nil { self.error = Daemon.describe(error) }
        }
        forYou = try? await api.getForYou(.init())
    }

    private func refresh() async {
        refreshing = true
        defer { refreshing = false }
        if let fresh = await daemon.perform({ try await $0.refreshDiscoverRows(.init()) }) { rows = fresh }
        if let fresh = await daemon.perform({ try await $0.refreshForYou(.init()) }) { forYou = fresh }
    }
}

/// Every page the source publishes, as a row of capsules under the title: the way into the
/// pages that have no row of their own below.
private struct SourcePageChips: View {
    private var shell: Shell { .shared }
    let pages: [Kopuz_V1_PageEntry]

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(pages, id: \.id) { page in
                    Button {
                        shell.open(.catalog(kind: .page, id: page.id, title: page.label.string))
                    } label: {
                        Label(page.label.string, systemImage: page.icon.symbol)
                    }
                    .glassButton()
                    .buttonBorderShape(.capsule)
                }
            }
            .padding(.vertical, 2)
        }
        .scrollIndicators(.never)
        .shelfOverflow()
    }
}

private struct ForYouCard: View {
    private var daemon: Daemon { .shared }
    let tracks: [Track]

    var body: some View {
        HStack(spacing: 20) {
            ZStack {
                ForEach(Array(tracks.prefix(3).enumerated().reversed()), id: \.offset) { index, track in
                    Artwork(ref: track.hasArtwork ? track.artwork : nil)
                        .cover(120, radius: 8)
                        .rotationEffect(.degrees(Double(index) * 6 - 6))
                        .offset(x: CGFloat(index) * 14)
                        .shadow(radius: 4, y: 2)
                }
            }
            .frame(width: 170, height: 140)
            VStack(alignment: .leading, spacing: 6) {
                Text("Your Mix")
                    .font(.title.bold())
                Text("\(counted(tracks.count, "song")) picked from what you love.")
                    .foregroundStyle(.secondary)
                PlayButtons {
                    daemon.play(tracks: tracks)
                } shuffle: {
                    daemon.play(tracks: tracks, shuffle: true)
                }
                .padding(.top, 6)
            }
            Spacer()
        }
        .padding(22)
        .background(.quinary, in: .rect(cornerRadius: 14, style: .continuous))
        .padding(.horizontal, 28)
    }
}
