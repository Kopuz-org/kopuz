import KopuzProto
import SwiftUI

struct SearchPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let query: String
    @State private var filter: String?
    @State private var results: Kopuz_V1_SearchResults?
    @State private var error: String?
    @State private var loadingMore = false
    @State private var allSongs = false
    private enum Columns { case single, double, withAlbum }
    @State private var columns: Columns = .single

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 34) {
                VStack(alignment: .leading, spacing: 14) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(fluent("search"))
                            .font(.largeTitle.bold())
                            .accessibilityAddTraits(.isHeader)
                        Text(fluent("mac_results_for_named_arg1", ["v1": "\(query)"]))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    .padding(.horizontal, 28)
                    .padding(.top, 16)
                    let filters = daemon.capabilities.searchFilters
                    if !filters.isEmpty {
                        ScrollView(.horizontal) {
                            LazyHStack(spacing: 8) {
                                ForEach(Array(filters.enumerated()), id: \.element.id) { index, option in
                                    chip(option.label.string, selected: filter == option.id || (filter == nil && index == 0)) {
                                        filter = index == 0 ? nil : option.id
                                    }
                                }
                            }
                        }
                        .shelfOverflow()
                    }
                }
                if let results, isEmpty(results) {
                    ContentUnavailableView.search(text: query)
                        .frame(maxWidth: .infinity, minHeight: 320)
                } else {
                    Loadable(value: results, error: error) { results in
                        sections(results)
                    }
                }
            }
            .padding(.bottom, 24)
            .onGeometryChange(for: Columns.self) { proxy in
                proxy.size.width >= 1300 ? .withAlbum : proxy.size.width >= 1000 ? .double : .single
            } action: { columns = $0 }
        }
        .navigationTitle(fluent("search"))
        .retryableLoad(id: "\(query)-\(filter ?? "")") {
            try? await Task.sleep(for: .milliseconds(250))
            guard !Task.isCancelled, let api = daemon.api else { return }
            do {
                let filter = filter
                results = try await api.search(.with {
                    $0.query = query
                    if let filter { $0.filter = filter }
                })
                allSongs = false
                error = nil
            } catch {
                if !Task.isCancelled { self.error = Daemon.describe(error) }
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
            Text(correctionLabel(results.correction))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 28)
        }
        let wide = columns != .single
        if let top = topResult(results) {
            if wide, !results.tracks.isEmpty {
                HStack(alignment: .top, spacing: 18) {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionHeading(title: fluent("mac_top_result"))
                        top
                    }
                    .frame(width: 340, alignment: .leading)
                    .padding(.leading, 28)
                    songs(results, columns: 1, limit: 4)
                        .frame(maxWidth: .infinity)
                }
            } else {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeading(title: fluent("mac_top_result"))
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
            Shelf(title: fluent("artists"), tileWidth: 150) {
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
            Shelf(title: fluent("albums")) {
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
            Shelf(title: fluent("playlists")) {
                ForEach(playlists, id: \.id) { playlist in
                    Tile(
                        title: playlist.name,
                        subtitle: counted(playlist.trackKeys.count, .song),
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
                    Button(fluent("mac_load_more"), action: more)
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
                detail: fluent("mac_album_arg1", ["v1": album.artist]),
                artwork: album.hasArtwork ? album.artwork : nil,
                target: .album(album.id),
                play: { Playback.shared.play(.album(album.id)) },
                open: { shell.open(.album(id: album.id, title: album.title)) }
            )
        }
        guard let track = results.tracks.first else { return nil }
        return TopResultCard(
            title: track.title,
            detail: fluent("mac_song_arg1", ["v1": track.artist]),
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
                SectionHeading(title: fluent("search_filter_songs"))
                Spacer()
                if tracks.count > limit {
                    Button(allSongs ? Strings.label("discover_show_less", "Show Less") : fluent("menu_show_all")) {
                        withAppAnimation(.snappy(duration: 0.25)) { allSongs.toggle() }
                    }
                    .buttonStyle(.link)
                }
            }
            .padding(.horizontal, 28)
            HStack(alignment: .top, spacing: 18) {
                ForEach(0..<columns, id: \.self) { column in
                    let start = column * perColumn
                    TrackRows(tracks: Array(shown.dropFirst(start).prefix(perColumn)), showsAlbum: columns == 1 && self.columns == .withAlbum) {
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
            Text(title).padding(.horizontal, 4)
        }
        .glassButton(prominent: selected)
        .buttonBorderShape(.capsule)
    }

    private func more() {
        guard let current = results, current.hasContinuation else { return }
        loadingMore = true
        let (query, filter, token) = (query, filter, current.continuation)
        Task {
            if let page = await daemon.perform({ try await $0.search(.with {
                $0.query = query
                if let filter { $0.filter = filter }
                $0.continuation = token
            }) }) {
                var merged = current
                merged.tracks += page.tracks
                merged.albums += page.albums
                merged.shelves += page.shelves
                if page.hasContinuation { merged.continuation = page.continuation } else { merged.clearContinuation() }
                results = merged
            }
            loadingMore = false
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
                .pageAction(prominent: true)
                .help(state.help)
                .padding(.top, 8)
            }
            Spacer(minLength: 0)
        }
        .padding(14)
        .glassPanel(radius: 14)
        .contentShape(.rect(cornerRadius: 14))
        .onTapGesture(count: 2) { if !playback.isCurrent(target) { play() } }
        .onTapGesture { open?() }
    }

    private func press() {
        playback.press(target, start: play)
    }
}

private func correctionLabel(_ correction: String) -> AttributedString {
    var text = AttributedString(fluent("mac_showing_results_for_arg1", ["v1": correction]))
    if let range = text.range(of: correction) { text[range].inlinePresentationIntent = .stronglyEmphasized }
    return text
}
