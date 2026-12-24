import KopuzProto
import SwiftUI

struct SearchPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let query: String
    @State private var filter: String?
    @State private var results: Kopuz_V1_SearchResults?
    @State private var resultsKey = ""
    @State private var error: String?
    @State private var loadingMore = false
    @State private var allSongs = false
    @State private var width: CGFloat = 900

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 34) {
                VStack(alignment: .leading, spacing: 14) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(fluent("search"))
                            .font(.largeTitle.bold())
                            .accessibilityAddTraits(.isHeader)
                        Text("Results for \u{201C}\(query)\u{201D}")
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    .padding(.horizontal, 28)
                    .padding(.top, 16)
                    let filters = daemon.capabilities.searchFilters
                    if !filters.isEmpty {
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 8) {
                                ForEach(Array(filters.enumerated()), id: \.element.id) { index, option in
                                    chip(option.label.string, selected: filter == option.id || (filter == nil && index == 0)) {
                                        filter = index == 0 ? nil : option.id
                                    }
                                }
                            }
                            .padding(.vertical, 2)
                        }
                        .shelfOverflow()
                    }
                }
                let currentKey = "\(query)-\(filter ?? "")"
                let shownResults = resultsKey == currentKey ? results : nil
                if let shownResults, isEmpty(shownResults) {
                    ContentUnavailableView.search(text: query)
                        .frame(maxWidth: .infinity, minHeight: 320)
                } else {
                    Loadable(value: shownResults, error: error) { results in
                        sections(results)
                    }
                }
            }
            .padding(.bottom, 24)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        }
        .navigationTitle(fluent("search"))
        .task(id: "\(query)-\(filter ?? "")") {
            let key = "\(query)-\(filter ?? "")"
            error = nil
            loadingMore = false
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled, let api = daemon.api else { return }
            do {
                let filter = filter
                let answer = try await api.search(.with {
                    $0.query = query
                    if let filter { $0.filter = filter }
                })
                guard !Task.isCancelled else { return }
                results = answer
                resultsKey = key
                allSongs = false
                error = nil
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error) {
                    results = nil
                    resultsKey = key
                    self.error = Daemon.describe(error)
                }
            }
        }
        .onChange(of: daemon.activeSource?.id) { filter = nil }
    }

    private func isEmpty(_ results: Kopuz_V1_SearchResults) -> Bool {
        results.tracks.isEmpty && results.albums.isEmpty && results.shelves.isEmpty && playlists.isEmpty
    }

    /// Library playlists whose name matches, which the source's search does not cover.
    private var playlists: [Playlist] {
        let words = query.trimmingCharacters(in: .whitespaces)
        guard !words.isEmpty, filter == nil else { return [] }
        return daemon.playlists.filter { $0.name.localizedStandardContains(words) }
    }

    /// Artists billed on the matching songs and albums, each once, in the order they turn up.
    private func artists(_ results: Kopuz_V1_SearchResults) -> [(key: String, name: String)] {
        var seen = Set<String>()
        var found: [(key: String, name: String)] = []
        let words = query.trimmingCharacters(in: .whitespaces)
        let credits = results.albums.compactMap { $0.hasArtistKey ? ($0.artistKey, $0.artist) : nil }
            + results.tracks.flatMap { $0.credits.compactMap { $0.hasKey ? ($0.key, $0.name) : nil } }
        for (key, name) in credits where !key.isEmpty && seen.insert(key).inserted {
            found.append((key, name))
        }
        return found.sorted { lhs, rhs in
            lhs.name.localizedStandardContains(words) && !rhs.name.localizedStandardContains(words)
        }
    }

    @ViewBuilder
    private func sections(_ results: Kopuz_V1_SearchResults) -> some View {
        if results.hasCorrection {
            Text("Showing results for \(Text(results.correction).bold())")
                .foregroundStyle(.secondary)
                .padding(.horizontal, 28)
        }
        let wide = width >= 1000
        if let top = topResult(results) {
            if wide, !results.tracks.isEmpty {
                HStack(alignment: .top, spacing: 18) {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionHeading(title: "Top Result")
                        top
                    }
                    .frame(width: 340, alignment: .leading)
                    .padding(.leading, 28)
                    songs(results, columns: 1, limit: 4)
                        .frame(maxWidth: .infinity)
                }
            } else {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeading(title: "Top Result")
                    top.frame(maxWidth: 420, alignment: .leading)
                }
                .padding(.horizontal, 28)
                if !results.tracks.isEmpty {
                    songs(results, columns: wide ? 2 : 1, limit: wide ? 8 : 5)
                }
            }
        } else if !results.tracks.isEmpty {
            songs(results, columns: wide ? 2 : 1, limit: filter == nil ? (wide ? 8 : 5) : results.tracks.count)
        }
        let artists = artists(results)
        if !artists.isEmpty, filter == nil {
            Shelf(title: LocalizedStringKey(fluent("artists")), tileWidth: 150) {
                ForEach(artists, id: \.key) { artist in
                    Tile(
                        title: artist.name,
                        subtitle: "",
                        artwork: .with { $0.target.artistKey = artist.key },
                        symbol: "music.microphone",
                        round: true,
                        open: { shell.open(.artist(key: artist.key, name: artist.name)) },
                        menu: AnyView(ArtistMenu(key: artist.key, name: artist.name))
                    )
                    .frame(width: 150)
                }
            }
        }
        if !results.albums.isEmpty {
            Shelf(title: LocalizedStringKey(fluent("albums"))) {
                ForEach(results.albums, id: \.id) { album in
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
            }
        }
        if !playlists.isEmpty {
            Shelf(title: LocalizedStringKey(fluent("playlists"))) {
                ForEach(playlists, id: \.id) { playlist in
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
        ForEach(Array(results.shelves.enumerated()), id: \.offset) { _, shelf in
            CatalogShelfView(shelf: shelf, searching: true)
        }
        if results.hasContinuation {
            HStack {
                Spacer()
                if loadingMore {
                    ProgressView().controlSize(.small)
                } else {
                    Button("Load More", action: more)
                }
                Spacer()
            }
        }
    }

    /// The album whose title or artist matches the words best, else the first song.
    private func topResult(_ results: Kopuz_V1_SearchResults) -> TopResultCard? {
        guard filter == nil else { return nil }
        let words = query.trimmingCharacters(in: .whitespaces)
        if let album = results.albums.first(where: { $0.title.localizedStandardContains(words) || $0.artist.localizedStandardContains(words) }) {
            return TopResultCard(
                title: album.title,
                detail: String(localized: "Album · \(album.artist)"),
                artwork: album.hasArtwork ? album.artwork : nil,
                target: .album(album.id),
                play: { Playback.shared.play(.album(album.id)) },
                open: { shell.open(.album(id: album.id, title: album.title)) }
            )
        }
        guard let track = results.tracks.first else { return nil }
        return TopResultCard(
            title: track.title,
            detail: String(localized: "Song · \(track.artist)"),
            artwork: track.hasArtwork ? track.artwork : nil,
            target: .track(track.key),
            play: {
                if daemon.capabilities.searchRadio {
                    Playback.shared.playSong(track, radio: true)
                } else {
                    Playback.shared.play(row: 0, of: results.tracks, in: .songs("search"))
                }
            },
            open: track.albumID.isEmpty ? nil : { shell.openAlbum(of: track) }
        )
    }

    private func songs(_ results: Kopuz_V1_SearchResults, columns: Int, limit: Int) -> some View {
        let tracks = results.tracks
        let columns = tracks.count > limit / columns ? columns : 1
        let shown = allSongs ? tracks : Array(tracks.prefix(limit))
        let perColumn = Int((Double(shown.count) / Double(columns)).rounded(.up))
        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                SectionHeading(verbatim: fluent("search_filter_songs"))
                Spacer()
                if tracks.count > limit {
                    Button(allSongs ? "Show Less" : "Show All") {
                        withAnimation(.snappy(duration: 0.25)) { allSongs.toggle() }
                    }
                    .buttonStyle(.link)
                }
            }
            .padding(.horizontal, 28)
            HStack(alignment: .top, spacing: 18) {
                ForEach(0..<columns, id: \.self) { column in
                    let start = column * perColumn
                    TrackRows(tracks: Array(shown.dropFirst(start).prefix(perColumn)), showsAlbum: columns == 1 && width >= 1300) {
                        if daemon.capabilities.searchRadio {
                            Playback.shared.playSong(tracks[start + $0], radio: true)
                        } else {
                            Playback.shared.play(row: start + $0, of: tracks, in: .songs("search"))
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .top)
                }
            }
            .padding(.horizontal, 18)
        }
    }

    private func chip(_ title: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(verbatim: title).padding(.horizontal, 4)
        }
        .glassButton(prominent: selected)
        .buttonBorderShape(.capsule)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private func more() {
        guard !loadingMore, let current = results, current.hasContinuation else { return }
        loadingMore = true
        let (query, filter, token) = (query, filter, current.continuation)
        Task {
            defer { if self.filter == filter { loadingMore = false } }
            if let page = await daemon.perform({ try await $0.search(.with {
                $0.query = query
                if let filter { $0.filter = filter }
                $0.continuation = token
            }) }) {
                guard self.filter == filter, results?.continuation == token else { return }
                var merged = current
                merged.tracks += page.tracks
                merged.albums += page.albums
                merged.shelves += page.shelves
                if page.hasContinuation { merged.continuation = page.continuation } else { merged.clearContinuation() }
                results = merged
            }
        }
    }
}

/// The best match as a card: its cover, title and kind, with a play button.
private struct TopResultCard: View {
    let title: String
    let detail: String
    let artwork: Kopuz_V1_ArtworkRef?
    let target: PlayTarget
    let play: () -> Void
    var open: (() -> Void)?
    private var playback: Playback { .shared }

    var body: some View {
        HStack(spacing: 16) {
            Artwork(ref: artwork)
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
                .buttonStyle(ActionButtonStyle(prominent: true))
                .help(state.help)
                .padding(.top, 8)
            }
            Spacer(minLength: 0)
        }
        .padding(14)
        .glassCard(radius: 14)
        .contentShape(.rect(cornerRadius: 14))
        .onTapGesture {
            if let open { open() } else { press() }
        }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction {
            if let open { open() } else { press() }
        }
    }

    private func press() {
        playback.press(target, start: play)
    }
}

/// What the source suggests for the words typed so far, under the search field.
struct SearchSuggestionList: View {
    private var shell: Shell { .shared }

    var body: some View {
        ForEach(Array(shell.suggestions.enumerated()), id: \.offset) { _, suggestion in
            if suggestion.hasItem {
                Label(suggestion.item.title, systemImage: suggestion.item.kind.symbol)
                    .searchCompletion(suggestion.text)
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
