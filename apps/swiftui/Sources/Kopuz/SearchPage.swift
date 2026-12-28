import KopuzProto
import SwiftUI

struct SearchPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let query: String

    @State private var filter: String?
    @State private var results: Kopuz_V1_SearchResults?
    @State private var lastQuery = ""
    @State private var lastFilter: String?
    @State private var loading = false
    @State private var loadingMore = false
    @State private var error: String?
    @State private var allSongs = false
    @State private var width: CGFloat = 900
    @State private var attempt = 0

    // Derived models cached outside `body` so scrolling and hover never re-sort or re-filter.
    @State private var derivedArtists: [(key: String, name: String)] = []
    @State private var matchingPlaylists: [Playlist] = []
    @State private var topHit: TopHit?

    @State private var artistsHover = ShelfHover()
    @State private var albumsHover = ShelfHover()
    @State private var playlistsHover = ShelfHover()

    private enum TopHit {
        case album(Album)
        case track(Track)
    }

    var body: some View {
        Color.clear
            .overlay { page }
            .navigationTitle(fluent("search"))
            .onChange(of: daemon.activeSource?.id) {
                filter = nil
                results = nil
                derivedArtists = []
                matchingPlaylists = []
                topHit = nil
                error = nil
            }
            .onChange(of: daemon.playlists) {
                rebuildDerived()
            }
            .task(id: "\(query)|\(filter ?? "")|\(daemon.generation(.tracks))|\(attempt)") {
                await performSearch()
            }
    }

    private var page: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 28) {
                VStack(alignment: .leading, spacing: 12) {
                    PageHeader(verbatim: fluent("search")) {
                        if loading {
                            ProgressView().controlSize(.small)
                        }
                    }
                    let filters = daemon.capabilities.searchFilters
                    if !filters.isEmpty {
                        ScrollView(.horizontal) {
                            HStack(spacing: 8) {
                                ForEach(Array(filters.enumerated()), id: \.element.id) { index, option in
                                    let selected = filter == option.id || (filter == nil && index == 0)
                                    FlatChipButton(title: option.label.string, selected: selected) {
                                        let next = index == 0 ? nil : option.id
                                        if filter != next { filter = next }
                                    }
                                }
                            }
                            .padding(.vertical, 2)
                        }
                        .scrollIndicators(.never)
                        .shelfOverflow()
                    }
                }

                if let results, isEmpty(results) {
                    if loading {
                        ProgressView()
                            .frame(maxWidth: .infinity, minHeight: 320)
                    } else {
                        ContentUnavailableView.search(text: query)
                            .frame(maxWidth: .infinity, minHeight: 320)
                    }
                } else {
                    Loadable(
                        value: results,
                        error: error,
                        retry: {
                            error = nil
                            attempt += 1
                        }
                    ) { results in
                        sections(results)
                    }
                }
            }
            .padding(.bottom, 24)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { if $0 > 0 { width = $0 } }
        }
    }

    private func performSearch() async {
        let targetQuery = query
        let targetFilter = filter
        let queryChanged = targetQuery != lastQuery
        error = nil
        loadingMore = false

        // Debounce keystrokes, but apply filter-chip clicks immediately without artificial delay.
        if queryChanged {
            try? await Task.sleep(for: .milliseconds(200))
        }
        guard !Task.isCancelled, let api = daemon.api else { return }

        loading = true
        defer { loading = false }

        do {
            let answer = try await api.search(.with {
                $0.query = targetQuery
                if let targetFilter { $0.filter = targetFilter }
            })
            guard !Task.isCancelled else { return }
            results = answer
            lastQuery = targetQuery
            lastFilter = targetFilter
            allSongs = false
            error = nil
            rebuildDerived()
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                if results == nil {
                    self.error = Daemon.describe(error)
                } else {
                    daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
                }
            }
        }
    }

    private func rebuildDerived() {
        let words = query.trimmingCharacters(in: .whitespacesAndNewlines)
        if !words.isEmpty, filter == nil {
            matchingPlaylists = daemon.playlists.filter { $0.name.localizedStandardContains(words) }
        } else {
            matchingPlaylists = []
        }

        guard let results else {
            derivedArtists = []
            topHit = nil
            return
        }

        if filter == nil {
            var seen = Set<String>()
            var found: [(key: String, name: String)] = []
            let credits = results.albums.compactMap { $0.hasArtistKey ? ($0.artistKey, $0.artist) : nil }
                + results.tracks.flatMap { $0.credits.compactMap { $0.hasKey ? ($0.key, $0.name) : nil } }
            for (key, name) in credits where !key.isEmpty && seen.insert(key).inserted {
                found.append((key, name))
            }
            derivedArtists = found.sorted { lhs, rhs in
                lhs.name.localizedStandardContains(words) && !rhs.name.localizedStandardContains(words)
            }

            if let album = results.albums.first(where: {
                $0.title.localizedStandardContains(words) || $0.artist.localizedStandardContains(words)
            }) {
                topHit = .album(album)
            } else if let track = results.tracks.first {
                topHit = .track(track)
            } else {
                topHit = nil
            }
        } else {
            derivedArtists = []
            topHit = nil
        }
    }

    private func isEmpty(_ results: Kopuz_V1_SearchResults) -> Bool {
        results.tracks.isEmpty && results.albums.isEmpty && results.shelves.isEmpty && matchingPlaylists.isEmpty
    }

    @ViewBuilder
    private func sections(_ results: Kopuz_V1_SearchResults) -> some View {
        if results.hasCorrection {
            Text("Showing results for \(Text(results.correction).bold())")
                .foregroundStyle(.secondary)
                .padding(.horizontal, 28)
        }
        let wide = width >= 1000
        if let top = topHit {
            if wide, !results.tracks.isEmpty {
                HStack(alignment: .top, spacing: 18) {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionHeader(title: "Top Result")
                        topResultCard(top, tracks: results.tracks)
                    }
                    .frame(width: 340, alignment: .leading)
                    .padding(.leading, 28)
                    songs(results, columns: 1, limit: 4, besideTopResult: true)
                        .frame(maxWidth: .infinity)
                }
            } else {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeader(title: "Top Result")
                    topResultCard(top, tracks: results.tracks)
                        .frame(maxWidth: 420, alignment: .leading)
                }
                .padding(.horizontal, 28)
                if !results.tracks.isEmpty {
                    songs(results, columns: wide ? 2 : 1, limit: wide ? 8 : 5)
                }
            }
        } else if !results.tracks.isEmpty {
            songs(results, columns: wide ? 2 : 1, limit: filter == nil ? (wide ? 8 : 5) : results.tracks.count)
        }

        if !derivedArtists.isEmpty, filter == nil {
            Shelf(
                verbatim: fluent("artists"),
                tileWidth: 150,
                hover: artistsHover,
                itemCount: derivedArtists.count,
                onTap: { index in
                    guard derivedArtists.indices.contains(index) else { return }
                    let artist = derivedArtists[index]
                    shell.open(.artist(key: artist.key, name: artist.name))
                },
                contextMenu: { index in
                    guard derivedArtists.indices.contains(index) else { return (nil, nil, "") }
                    let artist = derivedArtists[index]
                    return (
                        AnyView(ArtistMenu(key: artist.key, name: artist.name)),
                        .with { $0.target.artistKey = artist.key },
                        artist.name
                    )
                }
            ) {
                ForEach(Array(derivedArtists.enumerated()), id: \.element.key) { index, artist in
                    Tile(
                        title: artist.name,
                        subtitle: "",
                        artwork: .with { $0.target.artistKey = artist.key },
                        symbol: "music.microphone",
                        round: true,
                        target: .artist(artist.key),
                        play: { Playback.shared.play(.artist(artist.key)) },
                        open: { shell.open(.artist(key: artist.key, name: artist.name)) },
                        width: 150,
                        shelfHover: artistsHover,
                        shelfIndex: index,
                        lazyMenu: { AnyView(ArtistMenu(key: artist.key, name: artist.name)) }
                    )
                }
            }
        }

        if !results.albums.isEmpty {
            Shelf(
                verbatim: fluent("albums"),
                tileWidth: 170,
                hover: albumsHover,
                itemCount: results.albums.count,
                onTap: { index in
                    guard results.albums.indices.contains(index) else { return }
                    let album = results.albums[index]
                    shell.open(.album(id: album.id, title: album.title))
                },
                contextMenu: { index in
                    guard results.albums.indices.contains(index) else { return (nil, nil, "") }
                    let album = results.albums[index]
                    return (
                        AnyView(AlbumMenu(id: album.id, title: album.title)),
                        album.hasArtwork ? album.artwork : nil,
                        album.title
                    )
                }
            ) {
                ForEach(Array(results.albums.enumerated()), id: \.element.id) { index, album in
                    Tile(
                        title: album.title,
                        subtitle: album.artist,
                        artwork: album.hasArtwork ? album.artwork : nil,
                        target: .album(album.id),
                        play: { Playback.shared.play(.album(album.id)) },
                        open: { shell.open(.album(id: album.id, title: album.title)) },
                        width: 170,
                        shelfHover: albumsHover,
                        shelfIndex: index,
                        lazyMenu: { AnyView(AlbumMenu(id: album.id, title: album.title)) }
                    )
                }
            }
        }

        if !matchingPlaylists.isEmpty {
            Shelf(
                verbatim: fluent("playlists"),
                tileWidth: 170,
                hover: playlistsHover,
                itemCount: matchingPlaylists.count,
                onTap: { index in
                    guard matchingPlaylists.indices.contains(index) else { return }
                    shell.open(.playlist(matchingPlaylists[index].id))
                },
                contextMenu: { index in
                    guard matchingPlaylists.indices.contains(index) else { return (nil, nil, "") }
                    let playlist = matchingPlaylists[index]
                    return (
                        AnyView(PlaylistActions(playlist: playlist)),
                        playlist.hasArtwork ? playlist.artwork : nil,
                        playlist.name
                    )
                }
            ) {
                ForEach(Array(matchingPlaylists.enumerated()), id: \.element.id) { index, playlist in
                    Tile(
                        title: playlist.name,
                        subtitle: counted(playlist.trackKeys.count, "song"),
                        artwork: playlist.hasArtwork ? playlist.artwork : nil,
                        symbol: "music.note.list",
                        target: .playlist(playlist.id),
                        play: { Playback.shared.play(.playlist(playlist.id)) },
                        open: { shell.open(.playlist(playlist.id)) },
                        width: 170,
                        shelfHover: playlistsHover,
                        shelfIndex: index,
                        lazyMenu: { AnyView(PlaylistActions(playlist: playlist)) }
                    )
                }
            }
        }

        ForEach(Array(results.shelves.enumerated()), id: \.offset) { _, shelf in
            CatalogShelfView(shelf: shelf, searching: true)
        }

        if results.hasContinuation {
            Group {
                if loadingMore {
                    ProgressView()
                        .controlSize(.small)
                } else {
                    Button("Load More") {
                        Task { await more() }
                    }
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 12)
            .whileVisible(results.continuation) { await more() }
        }
    }

    @ViewBuilder
    private func topResultCard(_ hit: TopHit, tracks: [Track]) -> some View {
        switch hit {
        case .album(let album):
            TopResultCard(
                title: album.title,
                detail: String(localized: "Album · \(album.artist)"),
                artwork: album.hasArtwork ? album.artwork : nil,
                symbol: "square.stack",
                target: .album(album.id),
                play: { Playback.shared.play(.album(album.id)) },
                open: { shell.open(.album(id: album.id, title: album.title)) }
            ) {
                AlbumMenu(id: album.id, title: album.title)
            }
        case .track(let track):
            let playAction = {
                if daemon.capabilities.searchRadio {
                    Playback.shared.playSong(track, radio: true)
                } else {
                    Playback.shared.play(row: 0, of: tracks, in: .songs("search"))
                }
            }
            TopResultCard(
                title: track.title,
                detail: String(localized: "Song · \(track.artist)"),
                artwork: track.hasArtwork ? track.artwork : nil,
                target: .track(track.key),
                play: playAction,
                open: track.albumID.isEmpty ? nil : { shell.openAlbum(of: track) }
            ) {
                TrackMenu(track: track, play: playAction)
            }
        }
    }

    private func songs(_ results: Kopuz_V1_SearchResults, columns: Int, limit: Int, besideTopResult: Bool = false) -> some View {
        let tracks = results.tracks
        let cols = tracks.count > max(1, limit / max(1, columns)) ? columns : 1
        let shown = allSongs ? tracks : Array(tracks.prefix(limit))
        let perColumn = Int((Double(shown.count) / Double(cols)).rounded(.up))
        let availableWidth = besideTopResult ? max(0, width - 386) : width
        return VStack(alignment: .leading, spacing: 10) {
            SectionHeader(verbatim: fluent("search_filter_songs")) {
                if tracks.count > limit {
                    Button(allSongs ? "Show Less" : "Show All") {
                        withAnimation(.snappy(duration: 0.25)) { allSongs.toggle() }
                    }
                    .buttonStyle(.link)
                }
            }
            .padding(.leading, besideTopResult ? 10 : 28)
            .padding(.trailing, 28)
            HStack(alignment: .top, spacing: 18) {
                ForEach(0..<cols, id: \.self) { column in
                    let start = column * perColumn
                    TrackRows(
                        tracks: Array(shown.dropFirst(start).prefix(perColumn)),
                        showsAlbum: cols == 1 && availableWidth >= 620
                    ) {
                        if daemon.capabilities.searchRadio {
                            Playback.shared.playSong(tracks[start + $0], radio: true)
                        } else {
                            Playback.shared.play(row: start + $0, of: tracks, in: .songs("search"))
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .top)
                }
            }
            .padding(.leading, besideTopResult ? 0 : 18)
            .padding(.trailing, 18)
        }
    }

    private func more() async {
        guard !loadingMore, let current = results, current.hasContinuation else { return }
        let (activeQuery, activeFilter, token) = (query, filter, current.continuation)
        loadingMore = true
        defer {
            if self.query == activeQuery && self.filter == activeFilter {
                loadingMore = false
            }
        }
        guard let page = await daemon.perform({ try await $0.search(.with {
            $0.query = activeQuery
            if let activeFilter { $0.filter = activeFilter }
            $0.continuation = token
        }) }) else { return }
        guard self.query == activeQuery, self.filter == activeFilter, results?.continuation == token else { return }
        var merged = current
        merged.tracks += page.tracks
        merged.albums += page.albums
        merged.shelves += page.shelves
        if page.hasContinuation, !page.continuation.isEmpty, page.continuation != token {
            merged.continuation = page.continuation
        } else {
            merged.clearContinuation()
        }
        results = merged
        rebuildDerived()
    }
}

/// The best match as a flat native content card with cover, title, kind, play button, and context menu.
private struct TopResultCard<MenuContent: View>: View {
    let title: String
    let detail: String
    let artwork: Kopuz_V1_ArtworkRef?
    var symbol = "music.note"
    let target: PlayTarget
    let play: () -> Void
    var open: (() -> Void)?
    @ViewBuilder var menu: () -> MenuContent
    @State private var hovering = false
    private var playback: Playback { .shared }

    var body: some View {
        HStack(spacing: 16) {
            Artwork(ref: artwork, symbol: symbol, size: 96)
                .cover(96, radius: 8)
            VStack(alignment: .leading, spacing: 4) {
                Text(title)
                    .font(.title3.bold())
                    .lineLimit(2)
                Text(detail)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                let state = playback.state(of: target)
                Button(action: press) {
                    PlayLabel(state: state)
                }
                .chromeButton(prominent: true)
                .help(state.help)
                .padding(.top, 8)
            }
            Spacer(minLength: 0)
        }
        .padding(14)
        .contentCard(radius: 14, hovered: hovering)
        .scrollQuietHover($hovering)
        .onDisappear { hovering = false }
        .onTapGesture {
            if let open { open() } else { press() }
        }
        .contextMenu {
            menu()
            if let artwork {
                PictureItems(ref: artwork, name: title)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityAction(named: open != nil ? "Open" : "Play") {
            if let open { open() } else { press() }
        }
    }

    private func press() {
        playback.press(target, start: play)
    }
}

/// What the source suggests for the words typed so far, under the search field.
/// Direct catalog hits open or play immediately; query suggestions complete the search text.
struct SearchSuggestionList: View {
    private var shell: Shell { .shared }

    var body: some View {
        ForEach(Array(shell.suggestions.enumerated()), id: \.offset) { _, suggestion in
            if suggestion.hasItem {
                Button {
                    shell.open(suggestion.item)
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: suggestion.item.kind.symbol)
                            .foregroundStyle(.secondary)
                            .frame(width: 18)
                        VStack(alignment: .leading, spacing: 1) {
                            Text(suggestion.item.title)
                                .lineLimit(1)
                            if suggestion.item.hasSubtitle, !suggestion.item.subtitle.isEmpty {
                                Text(suggestion.item.subtitle)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
            } else {
                Label(suggestion.text, systemImage: suggestion.fromHistory ? "clock.arrow.circlepath" : "magnifyingglass")
                    .searchCompletion(suggestion.text)
            }
        }
    }
}

extension Shell {
    func loadSuggestions() async {
        let query = query.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else {
            suggestions = []
            return
        }
        try? await Task.sleep(for: .milliseconds(150))
        guard !Task.isCancelled, let api = Daemon.shared.api else { return }
        let answer = try? await api.getSearchSuggestions(.with { $0.query = query })
        if !Task.isCancelled { suggestions = Array((answer?.suggestions ?? []).prefix(8)) }
    }
}
