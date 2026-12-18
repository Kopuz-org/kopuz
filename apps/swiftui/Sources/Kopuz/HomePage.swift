import KopuzProto
import SwiftUI

struct HomePage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.windowIsFullScreen) private var fullScreen
    @State private var feed: Feed?
    @State private var catalog = CatalogFilters()
    @State private var error: String?
    struct Feed {
        var recents: [Track] = []
        var jumpBackIn: [Album] = []
        var added: [Album] = []
        var releases: [Album] = []
        var listen: [Album] = []
        var genre: [Album] = []
        var artists: [Rank] = []
        var downloads = Set<String>()

        struct Rank: Identifiable {
            let id: String
            let name: String
            var plays: UInt64
        }

        static func ranked(_ tracks: [Track], counts: [String: UInt64]) -> [Rank] {
            var artists: [String: Rank] = [:]
            for track in tracks.prefix(200) {
                guard let artist = track.credits.first, artist.hasKey, known(artist.name, kind: "artist"),
                      let plays = counts[track.uid], plays > 0 else { continue }
                artists[artist.key, default: Rank(id: artist.key, name: artist.name, plays: 0)].plays += plays
            }
            return Array(artists.values.sorted {
                if $0.plays != $1.plays { return $0.plays > $1.plays }
                return ($0.name, $0.id) < ($1.name, $1.id)
            }.prefix(8))
        }

        nonisolated static func known(_ name: String, kind: String) -> Bool {
            let clean = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            return !clean.isEmpty && clean != "unknown \(kind)"
        }

        /// Offline reads keep only the playlists with at least one downloaded song.
        static func shelved(_ playlists: [Playlist], restricted: Bool, downloads: Set<String>) -> [Playlist] {
            Array(playlists.lazy.filter { playlist in
                !restricted || playlist.trackKeys.contains(where: downloads.contains)
            }.prefix(18))
        }

        nonisolated static func named(_ album: Album) -> Bool {
            known(album.title, kind: "album") && known(album.artist, kind: "artist")
        }

        var jump: [Banner] {
            var seen = Set<String>()
            var cards: [Banner] = []
            for track in recents where !track.title.isEmpty {
                if let album = jumpBackIn.first(where: { $0.id == track.albumID }) {
                    if Self.named(album), seen.insert(album.id).inserted { cards.append(.album(album)) }
                } else if Self.known(track.artist, kind: "artist") {
                    cards.append(.song(track, album: nil))
                }
                if cards.count == 18 { break }
            }
            return cards
        }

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

    @HomeArrangement private var layout
    @WindowSetting("tips.dismissed") private var tipsDismissed = false
    @State private var editing = false
    @State private var confirmReset = false
    @State private var addingSource = false
    @State private var collection: Collection?
    @FocusState private var focused: Bool
    private var offline: Bool { daemon.network.offlineMode != .off || daemon.network.internetDown }
    private var restricted: Bool { offline && daemon.activeSource?.worksOffline == false }

    var body: some View {
        let track = daemon.track
        ScrollView {
            PageHeader(title: fluent("home")) {
                if editing {
                    Button(fluent("theme_reset") + "…") { confirmReset = true }
                        .confirmationDialog(fluent("mac_reset_home_question"), isPresented: $confirmReset) {
                            Button(fluent("mac_reset_home"), role: .destructive) { _layout.reset() }
                        }
                    Button(fluent("done_editing")) { editing = false }.buttonStyle(.borderedProminent)
                } else {
                    Button(fluent("customize_home"), systemImage: "slider.horizontal.3") {
                        editing = true
                        focused = true
                    }
                    .buttonBorderShape(.capsule)
                }
            }
            if !tipsDismissed, !editing, daemon.connected, !daemon.sources.isEmpty {
                GroupBox {
                    VStack(alignment: .leading, spacing: 8) {
                        HStack {
                            Text(fluent("mac_getting_started")).font(.headline).accessibilityAddTraits(.isHeader)
                            Spacer()
                            Button(fluent("mac_dismiss_tips"), systemImage: "xmark.circle.fill") { tipsDismissed = true }
                                .buttonStyle(.borderless).labelStyle(.iconOnly).help(fluent("mac_dismiss_tips"))
                        }
                        Button {
                            Command.palette.run()
                        } label: {
                            Label {
                                Text(fluent("mac_search_or_run_a_command"))
                                if let key = Shortcuts.shared.combo(.palette) { Text(key.label).foregroundStyle(.secondary) }
                            } icon: { Image(systemName: "magnifyingglass") }
                        }
                        .buttonStyle(.link)
                        Label(fluent("mac_click_the_cover_to_open_now_playing"), systemImage: "music.note")
                        Label(fluent("mac_switch_sources_at_the_top_of_the_sidebar"), systemImage: "sidebar.left")
                    }
                    .font(.callout)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(6)
                }
                .padding(.horizontal, 28)
                .padding(.vertical, 8)
            }
            Loadable(value: feed, error: error) { feed in
                let visible = layout
                let chipRow = visible.chipRow(hasMix: daemon.capabilities.trackRadio)
                let playlists = Feed.shelved(daemon.playlists, restricted: restricted, downloads: feed.downloads)
                let nothing = feed.recents.isEmpty && feed.added.isEmpty && playlists.isEmpty
                VStack(alignment: .leading, spacing: 26) {
                    if let track, case .song(_, let album) = feed.banner(for: track),
                       !visible.order.contains(.featured) || visible.hidden.contains(.featured)
                        || track.albumID != feed.jumpBackIn.first?.id {
                        NowPlayingCard(track: track, album: album)
                    }
                    if !daemon.capabilities.pages.isEmpty, !offline, !visible.hidden.contains(.catalog) {
                        SourcePageChips(pages: daemon.capabilities.pages)
                    }
                    ForEach(visible.order) { row in
                        let hidden = visible.hidden.contains(row)
                        if editing || !hidden {
                            if editing {
                                ShelfEditor(row: row, layout: $layout)
                                    .padding(12)
                                    .background(.quaternary.opacity(0.5), in: .rect(cornerRadius: 10))
                                    .padding(.horizontal, 28)
                            }
                            if row == chipRow, !offline, !catalog.chips.isEmpty {
                                CatalogChips(filters: $catalog)
                            }
                            shelf(row, feed: feed, playlists: playlists, arrangement: visible)
                                .opacity(hidden ? 0.4 : 1)
                                .allowsHitTesting(!hidden || row == .featured)
                        }
                    }
                    // The queue to resume is not a library, so offline it does not hide that nothing else plays.
                    if nothing && !editing && restricted {
                        ContentUnavailableView {
                            Label(fluent("library_empty_offline"), systemImage: "icloud.slash")
                        } description: { Text(fluent("library_empty_offline_detail")) } actions: {
                            Button(fluent("offline_mode_turn_off")) { daemon.setOffline(false) }
                        }
                    } else if nothing && !editing && track == nil && !visible.order.contains(.catalog) {
                        ContentUnavailableView {
                            Label(fluent("mac_no_albums"), systemImage: "opticaldisc")
                        } description: { Text(fluent("add_music_to_get_started")) } actions: {
                            Button(fluent("add_source") + "…") { addingSource = true }
                        }
                    }
                }
                .padding(.top, 12)
                .padding(.bottom, fullScreen ? 28 : 24)
            }
        }
        .navigationTitle(fluent("home"))
        .onChange(of: daemon.activeSource?.id) { catalog = CatalogFilters() }
        .focusable().focusEffectDisabled().focused($focused)
        .onKeyPress(.escape) {
            guard editing else { return .ignored }
            editing = false
            return .handled
        }
        .sheet(isPresented: $addingSource) { AddSourceSheet { daemon.selectSource($0) } }
        .retryableLoad(id: [daemon.generation(.recents), daemon.generation(.albums), restricted ? 1 : 0]) { await load() }
    }

    @ViewBuilder private func shelf(_ row: HomeShelf, feed: Feed, playlists: [Playlist], arrangement: HomeLayout) -> some View {
        switch row {
        case .forYou:
            if daemon.capabilities.trackRadio && !offline {
                HomeMix(daemon: daemon)
            }
        case .featured:
            if let album = feed.jumpBackIn.first {
                FeaturedAlbum(album: album, editing: editing, layout: $layout)
            } else if editing {
                FeaturedAlbum(album: nil, editing: true, layout: $layout)
            }
        case .catalog:
            if !offline { CatalogFeed(filters: $catalog) }
        case .jump:
            let cards = feed.jump
            if !cards.isEmpty {
                Shelf(title: row.title, tileWidth: 150, homeShelf: row) {
                    ForEach(cards.indices, id: \.self) { index in
                        let size: CGFloat = index == 0 ? 205 : 150
                        switch cards[index] {
                        case .song(let track, _): songTile(track).frame(width: size)
                        case .album(let album): albumTile(album).frame(width: size)
                        }
                    }
                }
            }
        case .listen:
            if !feed.listen.isEmpty, arrangement.list {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeader(title: row.title)
                    ListenGrid {
                        ForEach(feed.listen.prefix(8), id: \.id) { album in albumCard(album) }
                    }
                }.padding(.horizontal, 28)
            } else { albums(feed.listen, row: row) }
        case .additions: albums(feed.added, row: row)
        case .releases: albums(feed.releases, row: row)
        case .genre: albums(feed.genre, row: row)
        case .artists:
            if !feed.artists.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeader(title: row.title, seeAll: { shell.select(.artists) })
                    LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 12) {
                        ForEach(feed.artists.indices, id: \.self) { index in
                            RankedArtist(rank: index + 1, artist: feed.artists[index])
                        }
                    }
                }.padding(.horizontal, 28)
            }
        case .recents:
            let tracks = Array(feed.recents.lazy.filter { !$0.title.isEmpty }.prefix(18))
            if !tracks.isEmpty {
                Shelf(title: row.title, tileWidth: 150, homeShelf: row) {
                    ForEach(tracks.indices, id: \.self) { index in songTile(tracks[index]).frame(width: 150) }
                }
            }
        case .playlists:
            if !playlists.isEmpty {
                Shelf(title: row.title, tileWidth: 150, homeShelf: row, seeAll: { shell.select(.playlists) }) {
                    ForEach(playlists, id: \.id) { playlist in
                        Tile(title: playlist.name, subtitle: counted(playlist.trackKeys.count, .song),
                             artwork: playlist.hasArtwork ? playlist.artwork : nil, symbol: "music.note.list",
                             target: .playlist(playlist.id), play: { Playback.shared.play(.playlist(playlist.id)) },
                             open: { shell.open(.playlist(playlist.id)) }, menu: AnyView(PlaylistActions(playlist: playlist)))
                            .frame(width: 150)
                    }
                }
            }
        }
    }

    private struct ListenGrid<Content: View>: View {
        @Environment(\.pageContentWidth) private var width
        @ViewBuilder let content: Content

        var body: some View {
            let count = Int(min(3, max(1, (width - 56) / 260)))
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 12), count: count)) { content }
        }
    }

    @ViewBuilder private func albums(_ items: [Album], row: HomeShelf) -> some View {
        if !items.isEmpty {
            Shelf(title: row.title, tileWidth: 150, homeShelf: row, seeAll: { shell.select(.albums) }) {
                ForEach(items, id: \.id) { album in albumTile(album).frame(width: 150) }
            }
        }
    }

    private func songTile(_ track: Track) -> some View {
        let play = { Playback.shared.playSong(track, radio: false) }
        return Tile(title: track.title, subtitle: track.artist, artwork: track.hasArtwork ? track.artwork : nil,
                    symbol: "music.note", target: .track(track.key), play: play, open: {
                        if track.albumID.isEmpty { shell.openArtist(of: track) }
                        else { shell.openAlbum(of: track) }
                    }, menu: AnyView(TrackMenu(track: track, play: play)))
    }

    private func albumCard(_ album: Album) -> some View {
        RowCard(
            title: album.title,
            subtitle: album.artist,
            artwork: album.hasArtwork ? album.artwork : nil,
            target: .album(album.id),
            play: { Playback.shared.play(.album(album.id)) },
            open: { shell.open(.album(id: album.id, title: album.title)) },
            menu: AnyView(AlbumMenu(id: album.id, title: album.title))
        )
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
    }

    private struct Collection {
        let source: String?
        let generation: Int
        let restricted: Bool
        let byID: [String: Album]
        let added: [Album]
        let releases: [Album]
        let listen: [Album]
        let genre: [Album]

        nonisolated static func read(_ api: KopuzClient, source: String?, generation: Int, restricted: Bool) async throws -> Self {
            async let top = try? api.getTopGenre(.init())
            var albums: [Album] = []
            repeat {
                try Task.checkCancellation()
                let offset = albums.count
                let page = try await api.getAlbums(.with {
                    $0.query.sort = [.with { $0.field = .recentlyAdded; $0.descending = true }]
                    if restricted { $0.query.offline = true }
                    $0.page.offset = UInt32(offset)
                    $0.page.limit = 500
                })
                albums.append(contentsOf: page.albums)
                if page.albums.isEmpty || albums.count >= page.total { break }
            } while true
            let genre = await top?.genre
            let named = albums.filter { Feed.named($0) }
            let picks = named.filter { !$0.genre.isEmpty && $0.genre == genre }
            return Self(
                source: source, generation: generation, restricted: restricted,
                byID: Dictionary(albums.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first }),
                added: Array(named.prefix(18)), releases: Array(named.sorted { $0.year > $1.year }.prefix(18)),
                listen: Array(named.shuffled().prefix(10)), genre: Array(picks.shuffled().prefix(18))
            )
        }
    }

    private func load() async {
        guard let api = daemon.api else { return }
        let restricted = self.restricted
        let source = daemon.activeSource?.id
        let generation = daemon.generation(.albums)
        do {
            async let recents = api.getRecentTracks(.with { $0.limit = 50 })
            async let played = try? api.getTracks(.with { $0.filter.sort = .playCount; $0.page.limit = 200 })
            async let stats = try? api.getStats(.init())
            let albums: Collection
            if let collection, collection.source == source, collection.generation == generation, collection.restricted == restricted {
                albums = collection
            } else {
                albums = try await Collection.read(api, source: source, generation: generation, restricted: restricted)
                try Task.checkCancellation()
                collection = albums
            }
            let tracks = try await recents.items.filter { !restricted || $0.offline || $0.cached }
            let ranking = await Feed.ranked(played?.items ?? [], counts: stats?.listenCounts ?? [:])
            var downloads = Set<String>()
            if restricted { downloads = Set(try await api.getDownloads(.init()).keys) }
            try Task.checkCancellation()
            var seen = Set<String>()
            let history = tracks.compactMap { seen.insert($0.albumID).inserted ? albums.byID[$0.albumID] : nil }
            feed = Feed(recents: tracks, jumpBackIn: history, added: albums.added, releases: albums.releases,
                        listen: albums.listen, genre: albums.genre, artists: ranking, downloads: downloads)
            error = nil
        } catch {
            if !Task.isCancelled { self.error = Daemon.describe(error) }
        }
    }
}

private struct RankedArtist: View {
    let rank: Int
    let artist: HomePage.Feed.Rank
    @State private var hovering = false

    var body: some View {
        Button {
            Shell.shared.open(.artist(key: artist.id, name: artist.name))
        } label: {
            HStack {
                Text(String(rank)).monospacedDigit().foregroundStyle(.secondary)
                Artwork(ref: .with { $0.target.artistKey = artist.id }, symbol: "person.fill").cover(44, radius: 22)
                VStack(alignment: .leading) {
                    Text(artist.name).foregroundStyle(hovering ? Color.accentColor : .primary)
                    Text(counted(artist.plays, .play)).font(.callout).foregroundStyle(.secondary)
                }.lineLimit(1)
                Spacer(minLength: 0)
            }.contentShape(.rect)
        }
        .buttonStyle(.plain)
        .contextMenu { ArtistMenu(key: artist.id, name: artist.name) }
        .scrollQuietHover($hovering)
    }
}

@MainActor @Observable
final class HomeMixModel {
    private(set) var tracks: [Track]?
    private(set) var error: String?
    private var revision = 0
    private(set) var loaded: String?

    func refresh() { revision += 1 }

    func token(for daemon: Daemon) -> String {
        "\(daemon.activeSource?.id ?? "")-\(daemon.hasFavorites)-\(revision)"
    }

    func load(from daemon: Daemon, motion: Animation? = nil) async {
        let token = token(for: daemon)
        guard loaded != token, let api = daemon.api else { return }
        guard daemon.hasFavorites else {
            tracks = []
            error = nil
            loaded = token
            return
        }
        withAppAnimation(motion) { tracks = nil; error = nil }
        do {
            let response = try await revision > 0 ? api.refreshForYou(.init()) : api.getForYou(.init())
            try Task.checkCancellation()
            loaded = token
            withAppAnimation(motion) {
                if case .mix(let mix) = response.outcome { tracks = mix.items } else { tracks = [] }
            }
        } catch { if !Task.isCancelled { self.error = Daemon.describe(error) } }
    }
}

struct HomeMix: View {
    let daemon: Daemon
    @State var model = HomeMixModel()

    @Environment(\.accessibilityReduceMotion) private var reduced

    private var motion: Animation? {
        reduced || Preferences.shared.window.reduceAnimations ? nil : .easeInOut(duration: 0.2)
    }

    var body: some View {
        Group {
            if let tracks = model.tracks, !tracks.isEmpty {
                Shelf(title: Strings.label("for_you", "For You"), tileWidth: 150, homeShelf: .forYou, refresh: model.refresh) {
                    ForEach(tracks.indices, id: \.self) { index in
                        let song = tracks[index]
                        let play = { Playback.shared.playSong(song, radio: true) }
                        Tile(title: song.title, subtitle: song.artist, artwork: song.hasArtwork ? song.artwork : nil,
                             symbol: "music.note", target: .track(song.key), play: play, open: play,
                             menu: AnyView(TrackMenu(track: song, play: play))).frame(width: 150)
                    }
                }
            } else if let error = model.error {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeader(title: Strings.label("for_you", "For You"))
                    ContentUnavailableView {
                        Label(fluent("for_you_failed"), systemImage: "exclamationmark.triangle")
                    } description: {
                        Text(error).textSelection(.enabled)
                    } actions: {
                        Button(Strings.label("retry_now", "Retry Now")) { model.refresh() }
                    }
                }.padding(.horizontal, 28)
            } else if model.loaded != model.token(for: daemon) {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeader(title: Strings.label("for_you", "For You"))
                        .padding(.horizontal, 28)
                    ScrollView(.horizontal) {
                        HStack(spacing: 18) {
                            ForEach(0..<8, id: \.self) { _ in
                                VStack(alignment: .leading, spacing: 6) {
                                    RoundedRectangle(cornerRadius: 8).fill(.quaternary).frame(width: 150, height: 150)
                                    Text(fluent("title")).font(.headline)
                                    Text(fluent("artist")).font(.subheadline)
                                }
                            }
                        }
                        .redacted(reason: .placeholder)
                        .accessibilityHidden(true)
                        .modifier(CatalogPulse())
                    }
                    .scrollDisabled(true)
                    .shelfOverflow()
                    .overlay { ProgressView(fluent("mac_loading_for_you") + "…") }
                }
            }
        }
        .whileVisible(model.token(for: daemon)) { await model.load(from: daemon, motion: motion) }
    }
}

private struct FeaturedAlbum: View {
    let album: Album?
    let editing: Bool
    @Binding var layout: HomeLayout
    @State private var start: Int?
    private enum Heading { case compact, regular, large }
    @Environment(\.pageContentWidth) private var width
    private var heading: Heading { width >= 656 ? .large : width > 556 ? .regular : .compact }
    @State private var songs: [Track] = []

    var body: some View {
        ZStack(alignment: .bottomLeading) {
            if let album {
                Button {
                    Shell.shared.open(.album(id: album.id, title: album.title))
                } label: {
                    Color.black.overlay {
                        Artwork(ref: album.hasArtwork ? album.artwork : nil)
                            .scaledToFill().clipped()
                    }
                    .overlay { LinearGradient(colors: [.black.opacity(0.18), .black.opacity(0.85)], startPoint: .topTrailing, endPoint: .bottomLeading) }
                    .clipped()
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(fluent("featured_album"))
                .accessibilityValue(album.title)
                VStack(alignment: .leading, spacing: 8) {
                    Text(album.title)
                        .font(.system(size: heading == .large ? 38 : 26, weight: .bold))
                        .lineLimit(2).help(album.title).onTapGesture { Shell.shared.open(.album(id: album.id, title: album.title)) }
                    if !album.artist.isEmpty && (layout.height >= 260 || heading != .compact) {
                        Text(fluent("mac_by_arg1", ["v1": album.artist])).font(.title3).lineLimit(1).allowsHitTesting(false)
                    }
                    actions(album)
                }
                .foregroundStyle(.white)
                .padding(24)
                .environment(\.colorScheme, .dark)
            } else {
                RoundedRectangle(cornerRadius: 14).fill(.quaternary).overlay {
                    Label(fluent("mac_play_an_album_to_feature_it_here"), systemImage: "square.stack").foregroundStyle(.secondary)
                }
            }
        }
        .frame(maxWidth: .infinity)
        .frame(height: CGFloat(layout.height))
        .clipShape(.rect(cornerRadius: 14))
        .contextMenu { if let album { AlbumMenu(id: album.id, title: album.title, tracks: songs) } }
        .overlay(alignment: .bottom) {
            if editing {
                Capsule().fill(.secondary).frame(width: 64, height: 5)
                    .padding(9).frame(maxWidth: .infinity).contentShape(.rect)
                    .pointerStyle(.frameResize(position: .bottom))
                    .gesture(DragGesture(coordinateSpace: .global).onChanged { drag in
                        let initial = start ?? layout.height
                        start = initial
                        layout.resize(initial + Int(drag.translation.height))
                    }.onEnded { _ in start = nil })
                    .accessibilityLabel(fluent("mac_resize_featured_album"))
                    .accessibilityAdjustableAction { direction in
                        layout.resize(layout.height + (direction == .increment ? 40 : -40))
                    }
            }
        }
        .padding(.horizontal, 28)
        .task(id: album?.id) {
            songs = []
            guard let album else { return }
            let loaded = await Daemon.shared.albumTracks(album.id)
            if !Task.isCancelled { songs = loaded }
        }
    }

    private func actions(_ album: Album) -> some View {
        let daemon = Daemon.shared
        let favorite = !songs.isEmpty && songs.allSatisfy { daemon.isFavorite($0.key) }
        let target = PlayTarget.album(album.id)
        return HStack(spacing: 10) {
            Button { Playback.shared.play(target, .album(album.id), at: 0) } label: {
                ViewThatFits(in: .horizontal) {
                    Label(Strings.label("start_listening", "Start Listening"), systemImage: "play.fill").fixedSize()
                    Image(systemName: "play.fill").accessibilityLabel(Strings.label("start_listening", "Start Listening"))
                }
                .fontWeight(.semibold)
                .foregroundStyle(.white)
            }
            .glassButton(prominent: true)
            .buttonBorderShape(.capsule)
            .help(fluent("mac_play_this_album"))
            Button {
                for song in songs where daemon.isFavorite(song.key) == favorite {
                    daemon.setFavorite(song.key, !favorite)
                }
            } label: {
                Image(systemName: favorite ? "heart.fill" : "heart")
                    .frame(width: 16, height: 16)
                    .foregroundStyle(favorite ? Color.pink : .white)
            }
            .glassButton()
            .buttonBorderShape(.circle)
            .disabled(songs.isEmpty)
            .accessibilityLabel(favorite ? fluent("mac_remove_album_from_favorites") : fluent("mac_add_album_to_favorites"))
            Menu {
                AlbumMenu(id: album.id, title: album.title, tracks: songs.isEmpty ? nil : songs)
            } label: {
                Image(systemName: "ellipsis").frame(width: 16, height: 16)
            }
            .accessibilityLabel(fluent("mac_more_actions"))
            .menuStyle(.button)
            .menuIndicator(.hidden)
            .labelStyle(.iconOnly)
            .glassButton()
            .buttonBorderShape(.circle)
            .fixedSize()
        }
        .controlSize(.large)
    }
}

/// Bake the blur and fade at a fixed resolution so resizing only stretches the bitmap.
private struct CardWash: View {
    let ref: Kopuz_V1_ArtworkRef?
    @Environment(\.layoutDirection) private var direction
    @State private var wash: CGImage?

    var body: some View {
        Color.clear.overlay {
            if let wash {
                Image(decorative: wash, scale: 1).resizable()
                    .scaleEffect(x: direction == .rightToLeft ? -1 : 1)
            }
        }
        .task(id: ref) {
            wash = nil
            guard let ref, let cover = await ArtworkStore.shared.image(
                for: ref, hq: false, pixels: 96, scale: 1, api: Daemon.shared.api
            ), !Task.isCancelled else { return }
            let image = Image(nsImage: cover).resizable().scaledToFill()
                .frame(width: 96, height: 48)
                .scaleEffect(1.4)
                .blur(radius: 9, opaque: true)
                .saturation(1.3)
                .opacity(0.20)
                .mask(LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing))
            wash = ImageRenderer(content: image).cgImage
        }
    }
}

/// Keep the current queue accessible even when it is missing from recent plays.
private struct NowPlayingCard: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let track: Track
    let album: Album?
    private enum Layout { case compact, cover, queue }
    @Environment(\.pageContentWidth) private var width
    private var layout: Layout {
        width - 56 >= Self.upNextWidth ? .queue : width - 56 >= Self.coverWidth ? .cover : .compact
    }
    @State private var upNext: [Kopuz_V1_QueueItem] = []

    // 40 padding, the cover and its gap, and room for the buttons in their icon-only form.
    private nonisolated static let coverWidth: CGFloat = 440
    // The same plus the full buttons and the Up Next column.
    private nonisolated static let upNextWidth: CGFloat = 760
    // The symbols have different heights, which otherwise size the glass capsules a point apart.
    private static let labelHeight: CGFloat = 22

    var body: some View {
        let ref = HomePage.Banner.song(track, album: album).artwork
        HStack(spacing: 20) {
            if layout != .compact {
                Artwork(ref: ref, symbol: "square.stack")
                    .cover(104, radius: 8)
                    .shadow(color: .black.opacity(0.2), radius: 8, y: 4)
            }
            info
            if layout == .queue, !upNext.isEmpty {
                upNextColumn
                    .frame(width: 220, alignment: .leading)
            }
        }
        .padding(20)
        .frame(maxWidth: .infinity, minHeight: 150, alignment: .leading)
        .background {
            // The wash stays faint over the card fill, so primary and secondary text read in
            // both appearances without forcing white.
            ZStack {
                Rectangle().fill(.quaternary.opacity(0.5))
                CardWash(ref: ref)
            }
        }
        .clipShape(.rect(cornerRadius: 14, style: .continuous))
        .contentShape(.rect)
        .onTapGesture(perform: open)
        .contextMenu {
            TrackMenu(track: track, play: { daemon.toggle() })
        }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { open() }
        .padding(.horizontal, 28)
        .task(id: "\(daemon.queueRevision)-\(daemon.queueEpoch)-\(daemon.queueIndex.map(String.init) ?? "")") {
            await loadUpNext()
        }
    }

    private func loadUpNext() async {
        guard let api = daemon.api, let index = daemon.queueIndex else {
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
        if track.albumID.isEmpty { shell.openArtist(of: track) } else { shell.openAlbum(of: track) }
    }

    private var info: some View {
        VStack(alignment: .leading, spacing: 3) {
            details(fluent(daemon.playing ? "now_playing" : "home_continue"), track.title, byline(track.artist, album?.year))
            if let position = queuePosition {
                Text(position)
                    .font(.system(size: 12).monospacedDigit())
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
            }
            ViewThatFits(in: .horizontal) {
                buttons
                buttons.labelStyle(.iconOnly)
            }
            .controlSize(.large)
            .buttonBorderShape(.capsule)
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
        return fluent("mac_track_arg1_of_arg2_in_queue", ["v1": (Int(index) + 1).formatted(), "v2": Int(daemon.queueLength).formatted()])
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
        HStack(spacing: 8) {
            Button { daemon.toggle() } label: {
                Image(systemName: daemon.playing ? "pause.fill" : "play.fill")
                    .frame(width: Self.labelHeight, height: Self.labelHeight)
            }
            .accessibilityLabel(daemon.playing ? fluent("pause") : fluent("play"))
            .pageAction(prominent: true, circle: true)
            if !track.albumID.isEmpty {
                Button { shell.openAlbum(of: track) } label: {
                    Label(fluent("mac_open_album"), systemImage: "square.stack").frame(height: Self.labelHeight)
                }
                .glassButton()
            }
            if daemon.capabilities.trackRadio {
                startMix { Playback.shared.playSong(track, radio: true) }
            }
            FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key))
                .pageAction(circle: true)
        }
    }

    private func startMix(_ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(fluent("mac_start_mix"), systemImage: "sparkles").frame(height: Self.labelHeight)
        }
        .glassButton()
        .foregroundStyle(.primary)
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
                Artwork(ref: track.hasArtwork ? track.artwork : nil)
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
