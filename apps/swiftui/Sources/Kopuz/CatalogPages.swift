import KopuzProto
import SwiftUI

typealias CatalogItem = Kopuz_V1_CatalogItem
typealias CatalogShelf = Kopuz_V1_CatalogShelf

/// One shelf of a source's catalog, drawn the way the source lays it out: covers in a row or a
/// grid, songs as rows, or one large feature.
struct CatalogShelfView: View {
    let shelf: CatalogShelf
    var compact = false
    var searching = false
    var artist: String?

    var body: some View {
        let shown = visibleShelf
        if !shown.items.isEmpty {
            ShelfContent(shelf: shown, compact: compact, searching: searching, artist: artist)
        }
    }

    private var visibleShelf: CatalogShelf {
        var shown = shelf
        shown.items.removeAll { CatalogChanges.shared.removed($0.actions) }
        return shown
    }
}

extension EnvironmentValues {
    /// Switches a catalog search to the filter that lists every result of one kind.
    @Entry var showSearchFilter: ((String) -> Void)?
}

private struct ShelfContent: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let shelf: CatalogShelf
    /// A preview of the shelf in a row of others: a grid of bare links folds into chips.
    var compact = false
    /// A shelf of search results, where a song row follows the source's search behaviour.
    var searching = false
    var artist: String?

    var body: some View {
        let tracks = shelf.items.filter(\.hasTrack).map(\.track)
        // Items with no picture at all (moods, genres) are links by name, not covers.
        let bare = shelf.items.allSatisfy { !$0.hasArtwork && !$0.hasTrack && !$0.kind.playable && $0.kind != .artist }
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
                                .pageAction()
                                .contextMenu { CatalogItemMenu(item: item) }
                        }
                    }
                    .padding(.vertical, 2)
                }
                .shelfOverflow()
            }
        } else {
            shelfBody(tracks: tracks)
        }
    }

    @ViewBuilder
    private func shelfBody(tracks: [Track]) -> some View {
        switch shelf.layout {
        case .hero:
            VStack(alignment: .leading, spacing: 12) {
                heading
                if let first = shelf.items.first {
                    ViewThatFits(in: .horizontal) {
                        HStack(alignment: .top, spacing: 20) {
                            tile(first, index: 0, tracks: tracks).frame(width: 248)
                            heroRows(tracks).frame(minWidth: 340)
                        }
                        VStack(alignment: .leading, spacing: 14) {
                            tile(first, index: 0, tracks: tracks).frame(maxWidth: 280)
                            heroRows(tracks)
                        }
                    }
                }
            }
            .padding(.horizontal, 28)
        case .trackGrid:
            VStack(alignment: .leading, spacing: 10) {
                heading.padding(.horizontal, 28)
                ScrollView(.horizontal) {
                    LazyHStack(alignment: .top, spacing: 18) {
                        ForEach(0..<((shelf.items.count + 3) / 4), id: \.self) { column in
                            VStack(spacing: 0) {
                                ForEach(column * 4..<min(column * 4 + 4, shelf.items.count), id: \.self) { index in
                                    row(index, tracks)
                                }
                            }
                            .frame(width: 310)
                        }
                    }
                }
                .shelfOverflow()
            }
        case .list:
            VStack(alignment: .leading, spacing: 10) {
                heading
                    .padding(.horizontal, 28)
                LazyVStack(spacing: 0) {
                    ForEach(shelf.items.indices, id: \.self) { index in row(index, tracks) }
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
            Shelf(title: shelf.title, tileWidth: 150, strapline: shelf.hasStrapline ? shelf.strapline : "", seeAll: more) {
                ForEach(Array(shelf.items.enumerated()), id: \.offset) { index, item in
                    tile(item, index: index, tracks: tracks)
                        .frame(width: 150)
                }
            }
        }
    }

    private func heroRows(_ tracks: [Track]) -> some View {
        VStack(spacing: 0) {
            ForEach(shelf.items.indices.dropFirst(), id: \.self) { index in row(index, tracks) }
        }
    }

    @ViewBuilder private func row(_ index: Int, _ tracks: [Track]) -> some View {
        let item = shelf.items[index]
        if item.hasTrack {
            TrackRow(track: item.track, index: index, showsAlbum: shelf.layout == .list,
                     showsArtist: item.track.artist != artist, catalog: item) {
                if searching, daemon.capabilities.searchRadio {
                    Playback.shared.playSong(item.track, radio: true)
                } else if searching, tracks.count == shelf.items.count {
                    Playback.shared.play(row: index, of: tracks, in: list)
                } else { Playback.shared.playSong(item) }
            }
        } else {
            Button { shell.open(item) } label: {
                HStack(spacing: 12) {
                    Artwork(ref: item.hasArtwork ? item.artwork : nil, symbol: item.kind.symbol)
                        .cover(radius: item.kind == .artist ? 18 : 6)
                        .frame(width: 36, height: 36)
                    VStack(alignment: .leading) {
                        Text(item.title).lineLimit(1)
                        if item.hasSubtitle { Text(item.subtitle).foregroundStyle(.secondary).lineLimit(1) }
                    }
                    Spacer()
                }
                .padding(.vertical, 6)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .contextMenu { CatalogItemMenu(item: item) }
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

    @Environment(\.showSearchFilter) private var showSearchFilter

    private var more: (() -> Void)? {
        if searching, shelf.hasSearchFilter, let showSearchFilter {
            let filter = shelf.searchFilter
            return { showSearchFilter(filter) }
        }
        guard shelf.hasMoreRef, !shelf.moreRef.isEmpty, shelf.moreKind != .podcast else { return nil }
        return {
            let kind: Kopuz_V1_CatalogItemKind = switch shelf.moreKind {
            case .unknown, .track, .video, .episode: .playlist
            default: shelf.moreKind
            }
            shell.open(.catalog(kind: kind, id: shelf.moreRef, title: shelf.title))
        }
    }

    private func tile(_ item: CatalogItem, index: Int, tracks: [Track]) -> some View {
        Tile(
            title: item.title,
            subtitle: item.hasSubtitle ? item.subtitle : "",
            artwork: item.hasArtwork ? item.artwork : nil,
            symbol: item.kind.symbol,
            round: item.kind == .artist,
            target: item.kind.playable ? Self.target(item) : nil,
            play: item.kind.playable ? { play(item, tracks: tracks) } : nil,
            open: { shell.open(item) },
            menu: AnyView(CatalogItemMenu(item: item))
        )
        .overlay(alignment: .topLeading) {
            if item.explicit {
                Image(systemName: "e.square.fill")
                    .accessibilityLabel(fluent("explicit"))
                    .foregroundStyle(.white, .black)
                    .padding(8)
                    .allowsHitTesting(false)
            }
        }
        .onHover { CatalogCache.shared.hover(.init(kind: item.kind, id: item.id), inside: $0) }
    }

    /// A shelf's songs play as one list, named by the shelf so its rows agree on what is playing.
    private var list: PlayTarget { .songs("shelf\u{1F}\(shelf.title)") }

    private static func target(_ item: CatalogItem) -> PlayTarget {
        item.hasTrack ? .track(item.track.key) : .catalog(item.kind, item.id)
    }

    private func play(_ item: CatalogItem, tracks: [Track]) {
        if item.hasTrack {
            Playback.shared.playSong(item)
        } else {
            Playback.shared.playCatalog(kind: item.kind, id: item.id)
        }
    }
}

struct CatalogItemMenu: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let item: CatalogItem

    var body: some View {
        if item.hasTrack {
            TrackMenu(track: item.track, play: { Playback.shared.play(.track(item.track.key), tracks: [item.track]) }, catalog: item)
        } else {
            let marks = CatalogMarks.shared
            if item.kind.playable {
                Button(fluent("play"), systemImage: "play") { Playback.shared.playCatalog(kind: item.kind, id: item.id) }
                Button(fluent("shuffle"), systemImage: "shuffle") { Playback.shared.playCatalog(kind: item.kind, id: item.id, shuffle: true) }
            } else {
                Button(fluent("palette_hint_open"), systemImage: "arrow.up.right") { shell.open(item) }
            }
            if item.kind == .playlist, daemon.capabilities.playlistRadio {
                Button(fluent("mac_start_station"), systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(item.id)) }
            }
            if item.kind == .album, daemon.capabilities.albumRadio {
                Button(fluent("mac_start_station"), systemImage: "dot.radiowaves.left.and.right") { daemon.play(.albumRadio(item.id)) }
            }
            if marks.offers(.follow, item.actions) || marks.offers(.save, item.actions) || CatalogRateItems.offered(item.actions) {
                Divider()
                CatalogMarkItems(actions: item.actions)
                CatalogRateItems(item: item)
            }
            if item.hasWebURL, let url = URL(string: item.webURL) {
                Divider()
                ShareLink(item: url)
                Button(fluent("mac_copy_link"), systemImage: "link") { daemon.copyLink(url.absoluteString) }
            }
            if CatalogHistoryItem.offered(item) {
                Divider()
                CatalogHistoryItem(item: item)
            }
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

    var title: String {
        switch self {
        case .album: fluent("album")
        case .playlist: fluent("pinned_playlist")
        case .artist: fluent("artist")
        case .podcast: fluent("mac_podcast")
        case .episode: fluent("mac_episode")
        case .video: fluent("track_version_video")
        default: ""
        }
    }
}

struct CatalogFilters {
    var chips: [Kopuz_V1_CatalogChip] = []
    private(set) var page: String?
    private var picked = false

    func selected(_ chip: Kopuz_V1_CatalogChip) -> Bool {
        picked ? page == chip.id : chip.selected
    }

    mutating func toggle(_ chip: Kopuz_V1_CatalogChip) {
        page = selected(chip) ? nil : chip.id
        picked = true
    }

    mutating func update(_ items: [Kopuz_V1_CatalogChip]) {
        if page == nil || !items.isEmpty { chips = items }
    }
}

struct CatalogChips: View {
    @Binding var filters: CatalogFilters

    var body: some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: 8) {
                ForEach(filters.chips, id: \.id) { item in
                    Toggle(item.label, isOn: Binding(
                        get: { filters.selected(item) },
                        set: { if $0 != filters.selected(item) { filters.toggle(item) } }
                    ))
                    .toggleStyle(.button)
                    .buttonBorderShape(.capsule)
                }
            }
        }
        .shelfOverflow()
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
    @State private var failure: CatalogFailure?
    @State private var filters = CatalogFilters()
    @State private var loading = false
    @State private var retry = 0
    @State private var pinned = false
    @State private var loadingShelf: Int?
    @State private var sourceID: String?

    private var key: CatalogCache.Key { .init(kind: kind, id: filters.page ?? id) }
    @State private var loadingMore = false
    @State private var editing = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 34) {
                header
                if !filters.chips.isEmpty { CatalogChips(filters: $filters) }
                if let failure { CatalogRecovery(failure: failure) { retry += 1 } }
                if let detail, failure?.signedOut != true {
                    if Self.isEmpty(detail), !loading {
                        ContentUnavailableView(fluent("mac_nothing_here"), systemImage: kind.symbol)
                    } else {
                        content(detail)
                            .opacity(loading ? 0.55 : 1)
                            .disabled(loading)
                            .allowsHitTesting(!loading)
                    }
                } else if failure == nil {
                    CatalogPlaceholder()
                    CatalogPlaceholder()
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(detail?.title ?? title)
        .toolbar {
            if pinned, let detail, detail.header == .artist, !shell.fullPlayer {
                ToolbarItem(placement: .principal) {
                    HStack(spacing: 8) {
                        Artwork(ref: detail.hasArtwork ? detail.artwork : nil, symbol: "music.microphone")
                            .cover(radius: 12).frame(width: 24, height: 24)
                        Text(detail.title).font(.headline).lineLimit(1)
                        if let songs = artistSongs(detail), !songs.isEmpty {
                            Button(fluent("play"), systemImage: "play.fill") { Playback.shared.play(target, tracks: songs) }
                                .labelStyle(.iconOnly)
                        }
                    }
                }
            }
        }
        .task(id: "\(daemon.activeSource?.id ?? "")|\(daemon.switching)|\(key.id)|\(retry)") {
            await load(refresh: retry > 0)
        }
        .onChange(of: Palette.shared.requestedPlaylistAction) { _, action in
            guard let action, kind == .playlist, let detail, detail.hasPrivacy,
                  shell.path.last == .catalog(kind: kind, id: id, title: title) else { return }
            Palette.shared.requestedPlaylistAction = nil
            switch action {
            case .edit(let target) where target == id: editing = true
            case .delete(let target) where target == id: deleteAtSource(detail, owned: true)
            default: break
            }
        }
        .sheet(isPresented: $editing) {
            if let detail {
                PlaylistDetailsSheet(
                    id: detail.id,
                    description: detail.hasDescription_p ? detail.description_p : "",
                    privacy: detail.privacy
                ) {
                    Task { await load(refresh: true) }
                }
            }
        }
    }

    private func artistSongs(_ detail: CatalogDetail) -> [Track]? {
        if !detail.tracks.isEmpty { return detail.tracks }
        return detail.shelves.first { !$0.items.isEmpty && $0.items.allSatisfy(\.hasTrack) }?.items.map(\.track)
    }

    @ViewBuilder
    private var header: some View {
        if let detail, detail.header == .artist {
            ArtistHeader(
                name: detail.title,
                artwork: detail.hasArtwork ? detail.artwork : nil,
                facts: facts(detail),
                summary: ""
            ) {
                actions(detail)
            }
            .onScrollVisibilityChange(threshold: 0.01) { pinned = !$0 }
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
                        .help(Strings.label("go_to_artist", "Go to Artist"))
                    } else {
                        Text(detail.subtitle).foregroundStyle(.secondary)
                    }
                }
            } actions: {
                actions(detail)
            }
        } else {
            PageHeader(title: detail?.title ?? title) {
                if let detail, detail.hasPlaybackID {
                    PlayButtons(target: .catalog(.playlist, detail.playbackID)) {
                        Playback.shared.playCatalog(kind: .playlist, id: detail.playbackID)
                    } shuffle: {
                        Playback.shared.playCatalog(kind: .playlist, id: detail.playbackID, shuffle: true)
                    }
                }
            }
        }
    }

    private var target: PlayTarget { .catalog(kind, id) }

    private static func isEmpty(_ detail: Kopuz_V1_CatalogDetail) -> Bool {
        detail.tracks.isEmpty && detail.shelves.isEmpty
    }

    @ViewBuilder
    private func content(_ detail: Kopuz_V1_CatalogDetail) -> some View {
        if !detail.tracks.isEmpty {
            let album = detail.kind == .album || kind == .album
            VStack(alignment: .leading, spacing: 14) {
                TrackRows(tracks: detail.tracks, numbered: album, showsAlbum: !album) {
                    Playback.shared.play(row: $0, of: detail.tracks, in: target)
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
        ForEach(Array(detail.shelves.enumerated()), id: \.offset) { index, shelf in
            VStack(alignment: .leading, spacing: 10) {
                CatalogShelfView(shelf: shelf, artist: detail.header == .artist ? detail.title : nil)
                if shelf.hasContinuation {
                    if loadingShelf == index {
                        ProgressView(fluent("mac_loading") + "…").progressViewStyle(.linear).padding(.horizontal, 28)
                    } else {
                        Button(Strings.label("discover_show_more", "Show More")) { Task { await extend(index, shelf: shelf) } }
                            .buttonStyle(.link)
                            .disabled(loadingShelf != nil)
                            .padding(.horizontal, 28)
                    }
                }
            }
        }
        if detail.header == .artist, detail.hasDescription_p, !detail.description_p.isEmpty {
            GroupBox(fluent("artist_about")) {
                Text(detail.description_p).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                    .padding(8)
            }
            .padding(.horizontal, 28)
        }
        if detail.hasContinuation {
            Button(loadingMore ? fluent("mac_loading") + "…" : fluent("mac_load_more")) { Task { await more() } }
                .disabled(loadingMore)
                .frame(maxWidth: .infinity)
                .whileVisible(detail.continuation) { await more() }
        }
    }

    private func actions(_ detail: Kopuz_V1_CatalogDetail) -> some View {
        HStack(spacing: 10) {
            if !detail.tracks.isEmpty {
                PlayButtons(target: target) {
                    Playback.shared.play(target, tracks: detail.tracks)
                } shuffle: {
                    if detail.hasShuffleRadio {
                        Playback.shared.shuffle(target, .playlistRadio(detail.shuffleRadio))
                    } else {
                        Playback.shared.play(target, tracks: detail.tracks, shuffle: true)
                    }
                }
            } else if detail.hasShuffleRadio {
                let shuffling = Playback.shared.state(of: target, shuffle: true) == .loading
                Button {
                    Playback.shared.shuffle(target, .playlistRadio(detail.shuffleRadio))
                } label: {
                    Label {
                        Text(fluent("shuffle"))
                    } icon: {
                        if shuffling { PlayGlyph(state: .loading) } else { Image(systemName: "shuffle") }
                    }
                }
                .pageAction(prominent: true)
            } else if detail.hasPlaybackID {
                let playlist = PlayTarget.catalog(.playlist, detail.playbackID)
                let state = Playback.shared.state(of: playlist)
                Button {
                    Playback.shared.press(playlist) { Playback.shared.playCatalog(kind: .playlist, id: detail.playbackID) }
                } label: {
                    PlayLabel(state: state)
                }
                .pageAction(prominent: true)
                .help(state.help)
            }
            if CatalogMarks.shared.offers(.follow, detail.actions) {
                CatalogMarkButton(mark: .follow, actions: detail.actions)
            } else if CatalogMarks.shared.offers(.save, detail.actions) {
                CatalogMarkButton(mark: .save, actions: detail.actions)
            }
            MoreActionsMenu { more(detail) }
        }
    }

    @ViewBuilder
    private func more(_ detail: Kopuz_V1_CatalogDetail) -> some View {
        let capabilities = daemon.capabilities
        let item = CatalogItem.with { $0.actions = detail.actions }
        Button(fluent("add_to_queue"), systemImage: "text.line.last.and.arrowtriangle.forward") {
            daemon.enqueue(detail.tracks, next: false)
        }
        .disabled(detail.tracks.isEmpty)
        if detail.hasMixRadio {
            Button(fluent("mac_start_station"), systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(detail.mixRadio)) }
        } else if kind == .playlist, capabilities.playlistRadio {
            Button(fluent("mac_start_station"), systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(detail.id)) }
        } else if kind == .album, capabilities.albumRadio {
            Button(fluent("mac_start_station"), systemImage: "dot.radiowaves.left.and.right") { daemon.play(.albumRadio(detail.id)) }
        }
        if capabilities.playlists != .none, !detail.tracks.isEmpty {
            Divider()
            AddToPlaylistMenu { detail.tracks }
        }
        if capabilities.downloads, !detail.tracks.isEmpty {
            Divider()
            DownloadItems(tracks: detail.tracks, title: fluent("mac_download_all"))
        }
        let marks = CatalogMarks.shared
        let save = marks.offers(.follow, detail.actions) && marks.offers(.save, detail.actions)
        if save || CatalogRateItems.offered(detail.actions) {
            Divider()
            if save {
                CatalogMarkItems(actions: .with {
                    $0.saveRef = detail.actions.saveRef
                    if detail.actions.hasSaved { $0.saved = detail.actions.saved }
                })
            }
            CatalogRateItems(item: item) {
                Task { await load() }
            }
        }
        if detail.hasWebURL, let url = URL(string: detail.webURL) {
            Divider()
            ShareLink(item: url)
            Button(fluent("mac_copy_link"), systemImage: "link") { daemon.copyLink(url.absoluteString) }
        }
        if CatalogHistoryItem.offered(item) {
            Divider()
            CatalogHistoryItem(item: item) {
                Task { await load() }
            }
        }
        if kind == .playlist {
            // The source marks a playlist the account owns by giving it a privacy.
            let owned = detail.hasPrivacy
            if owned, capabilities.playlistDetails {
                Divider()
                Button(Strings.label("playlist_edit_details", "Edit Details") + "…", systemImage: "pencil") { editing = true }
            }
            if capabilities.playlists != .none, owned || detail.actions.hasSaveRef {
                if !(owned && capabilities.playlistDetails) { Divider() }
                Button(owned ? fluent("delete_playlist") + "…" : fluent("remove_from_library") + "…", systemImage: "trash", role: .destructive) {
                    deleteAtSource(detail, owned: owned)
                }
            }
        }
    }

    private func deleteAtSource(_ detail: Kopuz_V1_CatalogDetail, owned: Bool) {
        let service = daemon.activeSource?.service.name.string ?? ""
        let alert = NSAlert()
        if owned {
            alert.messageText = Strings.label("playlist_delete_title", "Delete This Playlist?")
            alert.informativeText = fluent("mac_named_arg1_will_be_deleted_from_arg2_for_good", ["v1": detail.title, "v2": "\(service)"])
            alert.addButton(withTitle: fluent("delete"))
        } else {
            alert.messageText = Strings.label("playlist_unsave_title", "Remove from Your Library?")
            alert.informativeText = fluent("mac_named_arg1_leaves_your_arg2_library", ["v1": detail.title, "v2": "\(service)", "v3": "\(service)"])
            alert.addButton(withTitle: fluent("remove"))
        }
        alert.addButton(withTitle: fluent("cancel"))
        alert.buttons.first?.hasDestructiveAction = true
        let playlist = detail.id
        Task {
            guard await alert.confirmed() else { return }
            guard owned else {
                CatalogMarks.shared.set(.save, detail.actions, on: false)
                return
            }
            guard await daemon.perform({ try await $0.deletePlaylist(.with { $0.id = playlist }) }) != nil else { return }
            await daemon.loadPlaylists()
            if shell.path.last == .catalog(kind: kind, id: id, title: title) { shell.path.removeLast() }
        }
    }

    private func facts(_ detail: Kopuz_V1_CatalogDetail) -> String {
        var facts: [String] = []
        if detail.hasYear { facts.append(detail.year) }
        if detail.header != .detail, !detail.tracks.isEmpty { facts.append(counted(detail.tracks.count, .song)) }
        if detail.hasMonthlyListeners { facts.append(detail.monthlyListeners) }
        if detail.hasPlays { facts.append(detail.plays) }
        if detail.hasOwner { facts.append(detail.owner) }
        return facts.joined(separator: " · ")
    }

    private func load(refresh: Bool = true) async {
        guard let api = daemon.api, !daemon.switching else { return }
        if sourceID != daemon.activeSource?.id {
            sourceID = daemon.activeSource?.id
            detail = nil
            filters = CatalogFilters()
        }
        let requested = key
        let cached = CatalogCache.shared.page(requested)
        failure = nil
        if let page = cached?.detail {
            detail = page
            filters.update(page.chips)
        }
        loading = cached == nil
        defer { if !Task.isCancelled { loading = false } }
        do {
            let page = try await CatalogCache.shared.fetch(requested, api: api, refresh: refresh)
            guard !Task.isCancelled, key == requested else { return }
            detail = page
            filters.update(page.chips)
        } catch {
            if !Task.isCancelled, key == requested { failure = CatalogFailure(error) }
        }
    }

    private func extend(_ index: Int, shelf: CatalogShelf) async {
        guard loadingShelf == nil else { return }
        loadingShelf = index
        defer { loadingShelf = nil }
        let requested = key
        let response = await daemon.perform { try await $0.getCatalogDetail(.with {
            $0.kind = requested.kind
            $0.id = requested.id
            $0.continuation = shelf.continuation
        }) }
        guard let response, key == requested, var page = detail, page.shelves.indices.contains(index),
              page.shelves[index].continuation == shelf.continuation else { return }
        let extra = response.shelves.first
        page.shelves[index].items += extra?.items ?? []
        if let extra, extra.hasContinuation, extra.continuation != shelf.continuation {
            page.shelves[index].continuation = extra.continuation
        } else {
            page.shelves[index].clearContinuation()
        }
        detail = page
        CatalogCache.shared.store(page, for: requested)
    }

    private func more() async {
        guard !loadingMore, let current = detail, current.hasContinuation else { return }
        loadingMore = true
        defer { loadingMore = false }
        let request = Kopuz_V1_CatalogDetailRequest.with {
            $0.kind = kind
            $0.id = key.id
            $0.continuation = current.continuation
        }
        guard let next = await daemon.perform({ try await $0.getCatalogDetail(request) }),
              detail?.continuation == current.continuation else { return }
        detail?.tracks += next.tracks
        detail?.shelves += next.shelves
        if next.hasContinuation { detail?.continuation = next.continuation } else { detail?.clearContinuation() }
    }
}

/// A source playlist's description and who can see it, sent to the source together.
struct PlaylistDetailsSheet: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    let id: String
    @State var description: String
    @State var privacy: Kopuz_V1_PlaylistPrivacy
    var saved: () -> Void
    @State private var saving = false

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(Strings.label("playlist_edit_details", "Edit Details"))
                .font(.headline)
            VStack(alignment: .leading, spacing: 6) {
                Text(fluent("playlist_description"))
                    .font(.callout)
                    .foregroundStyle(.secondary)
                TextField(fluent("playlist_description"), text: $description, prompt: Text(fluent("mac_add_a_description")), axis: .vertical)
                    .textFieldStyle(.roundedBorder)
                    .labelsHidden()
                    .lineLimit(3...6)
            }
            Picker(Strings.label("playlist_privacy", "Who Can See It"), selection: $privacy) {
                Text(fluent("playlist_privacy_public")).tag(Kopuz_V1_PlaylistPrivacy.public)
                Text(fluent("playlist_privacy_unlisted")).tag(Kopuz_V1_PlaylistPrivacy.unlisted)
                Text(fluent("playlist_privacy_private")).tag(Kopuz_V1_PlaylistPrivacy.private)
            }
            .pickerStyle(.radioGroup)
            HStack {
                Spacer()
                Button(fluent("cancel"), role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(fluent("save"), action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(saving)
            }
            .controlSize(.regular)
        }
        .padding(20)
        .frame(minWidth: 360, idealWidth: 380)
    }

    private func save() {
        saving = true
        let (id, description, privacy) = (id, description, privacy)
        Task {
            let done = await daemon.perform { try await $0.renamePlaylist(.with {
                $0.id = id
                $0.description_p = description
                $0.privacy = privacy
            }) }
            saving = false
            guard done != nil else { return }
            saved()
            dismiss()
        }
    }
}

/// A page can start with tracks of its own. A plain feed only continues as a whole,
/// but a catalog page can also continue its final shelf in place.
struct CatalogRows {
    private(set) var shelves: [CatalogShelf] = []
    private(set) var continuation: String?
    private var trackIndex: Int?
    private var pagingShelf = false

    mutating func receive(_ page: CatalogDetail, plainFeed: Bool, after token: String?) {
        guard token == continuation else { return }
        if pagingShelf, let index = shelves.indices.last {
            let more = page.shelves.first
            shelves[index].items += more?.items ?? []
            if let more, more.hasContinuation {
                shelves[index].continuation = more.continuation
            } else {
                shelves[index].clearContinuation()
            }
        } else {
            if !page.tracks.isEmpty {
                if trackIndex == nil {
                    trackIndex = shelves.count
                    shelves.append(.with { $0.layout = .list; $0.title = fluent("tracks") })
                }
                if let trackIndex {
                    shelves[trackIndex].items += page.tracks.map { track in
                        .with { $0.kind = .track; $0.id = track.key; $0.title = track.title; $0.track = track }
                    }
                }
            }
            shelves += page.shelves
        }
        pagingShelf = !plainFeed && !page.hasContinuation && shelves.last?.hasContinuation == true
        let next = pagingShelf ? shelves.last?.continuation : page.hasContinuation ? page.continuation : nil
        continuation = next == token || next?.isEmpty == true ? nil : next
    }
}

/// The source's home feed, one shelf after another, read further as it scrolls.
struct CatalogFeed: View {
    private var daemon: Daemon { .shared }
    @Binding var filters: CatalogFilters
    @State private var rows = CatalogRows()
    @State private var phase = Phase.loading
    @State private var attempt = 0
    @State private var source: String?

    private var continuation: String? { phase == .loading ? nil : rows.continuation }
    private var pageID: String? { filters.page ?? daemon.capabilities.pages.first?.id }

    private enum Phase { case loading, loaded, failed }

    var body: some View {
        LazyVStack(alignment: .leading, spacing: 34) {
            ForEach(Array(rows.shelves.enumerated()), id: \.offset) { _, shelf in
                CatalogShelfView(shelf: shelf)
                    .opacity(phase == .loading ? 0.55 : 1)
                    .disabled(phase == .loading)
                    .allowsHitTesting(phase != .loading)
            }
            if phase == .failed {
                ContentUnavailableView {
                    Label(fluent("mac_couldn_t_load"), systemImage: "exclamationmark.triangle")
                } actions: {
                    Button(Strings.label("update_retry", "Try Again")) {
                        if continuation != nil { phase = .loaded } else { attempt += 1 }
                    }
                }
                .frame(maxWidth: .infinity, minHeight: 160)
            } else if let continuation {
                ProgressView()
                    .frame(maxWidth: .infinity)
                    .whileVisible(continuation) { await load(after: continuation) }
            } else if rows.shelves.isEmpty, phase == .loading {
                ProgressView()
                    .frame(maxWidth: .infinity, minHeight: 120)
            }
        }
        .task(id: "\(daemon.activeSource?.id ?? "")|\(pageID ?? "")|\(attempt)") {
            if source != daemon.activeSource?.id {
                source = daemon.activeSource?.id
                rows = CatalogRows()
            }
            phase = .loading
            await load(after: nil)
        }
    }

    /// The first page, or the one after `token` while it is still the next one to read.
    private func load(after token: String?) async {
        let id = pageID
        let page = await daemon.perform { try await Self.fetch(from: $0, id: id, after: token) }
        guard !Task.isCancelled, token == continuation, id == pageID, source == daemon.activeSource?.id else { return }
        guard let page else {
            if token == nil { rows = CatalogRows() }
            phase = .failed
            return
        }
        if token == nil {
            filters.update(page.chips)
            rows = CatalogRows()
        }
        rows.receive(page, plainFeed: id == nil, after: token)
        phase = .loaded
    }

    nonisolated static func fetch(from api: KopuzClient, id: String?, after token: String?) async throws -> CatalogDetail {
        if let id {
            return try await api.getCatalogDetail(.with {
                $0.kind = .page
                $0.id = id
                if let token { $0.continuation = token }
            })
        }
        let feed = try await api.getCatalog(.with { if let token { $0.continuation = token } })
        return .with {
            $0.shelves = feed.shelves
            if feed.hasContinuation { $0.continuation = feed.continuation }
        }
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
    @State private var failures: [String: CatalogFailure] = [:]
    @State private var refreshing = false
    @State private var pageRows: [String: CatalogShelf] = [:]
    @State private var genres: [GenreInfo]?
    @State private var loadedSource: String?
    @State private var retry = 0

    private struct Request: Equatable {
        let source: String?
        let capabilities: Kopuz_V1_SourceCapabilities
        let tracks: Int
        let albums: Int
        let switching: Bool
        let retry: Int
    }

    private var request: Request {
        Request(source: daemon.activeSource?.id, capabilities: daemon.capabilities,
                tracks: daemon.generation(.tracks), albums: daemon.generation(.albums),
                switching: daemon.switching, retry: retry)
    }

    private var pages: [Kopuz_V1_PageEntry] {
        daemon.capabilities.pages.filter { $0.label.value != "home" }
    }

    private var hasContent: Bool {
        if case .mix(let mix)? = forYou?.outcome, !mix.items.isEmpty { return true }
        if let rows, !rows.mixes.isEmpty || !rows.neverPlayed.isEmpty || !rows.forgottenFavorites.isEmpty { return true }
        return !pageRows.isEmpty || genres?.isEmpty == false
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 34) {
                PageHeader(title: fluent("discover")) {
                    Button { retry += 1 } label: {
                        Label {
                            Text(fluent("refresh"))
                        } icon: {
                            if refreshing { PlayGlyph(state: .loading) } else { Image(systemName: "arrow.clockwise") }
                        }
                    }
                    .labelStyle(.iconOnly)
                    .disabled(refreshing)
                    .help(fluent("refresh"))
                }
                if let failure = failures.values.first(where: \.signedOut) {
                    CatalogRecovery(failure: failure) { retry += 1 }
                } else {
                    if !pages.isEmpty { SourcePageChips(pages: pages) }
                    if refreshing, !hasContent {
                        if daemon.capabilities.discover || daemon.capabilities.searchFilters.isEmpty { CatalogPlaceholder() }
                        ForEach(pages.filter(\.landing), id: \.id) { _ in CatalogPlaceholder() }
                    } else {
                        contents.opacity(refreshing ? 0.55 : 1)
                    }
                }
            }
            .padding(.bottom, 24)
            .appAnimation(Preferences.shared.window.reduceAnimations ? nil : .easeOut(duration: 0.18), value: refreshing)
        }
        .navigationTitle(fluent("discover"))
        .task(id: request) { await load() }
    }

    @ViewBuilder private var contents: some View {
        if !hasContent, let failure = failures.values.first {
            CatalogRecovery(failure: failure) { retry += 1 }
        } else {
            if case .mix(let mix)? = forYou?.outcome, !mix.items.isEmpty {
                ForYouCard(tracks: mix.items)
            }
            if let failure = failures["forYou"] {
                CatalogRecovery(failure: failure) { retry += 1 }
            }
            if let failure = failures["discover"] {
                CatalogRecovery(failure: failure) { retry += 1 }
            }
            discoverRows
            ForEach(pages.filter(\.landing), id: \.id) { page in
                if let shelf = pageRows[page.id] {
                    CatalogShelfView(shelf: shelf, compact: true)
                } else if let failure = failures["page:" + page.id] {
                    VStack(alignment: .leading) {
                        SectionHeading(verbatim: page.label.string).padding(.horizontal, 28)
                        CatalogRecovery(failure: failure) { retry += 1 }
                    }
                }
            }
            if let genres {
                VStack(alignment: .leading, spacing: 14) {
                    SectionHeading(title: fluent("browse_genres"))
                    if genres.isEmpty {
                        Text(fluent("mac_no_genres")).foregroundStyle(.secondary)
                    } else {
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 170, maximum: 240), spacing: 18)], spacing: 18) {
                            ForEach(genres) { genre in GenreCard(info: genre) }
                        }
                    }
                }
                .padding(.horizontal, 28)
            } else if let failure = failures["genres"] {
                CatalogRecovery(failure: failure) { retry += 1 }
            } else if !hasContent, !refreshing {
                ContentUnavailableView(fluent("mac_nothing_here"), systemImage: "safari", description: Text(fluent("mac_search_for_a_song_artist_or_album")))
            }
        }
    }

    private func load() async {
        guard let api = daemon.api, let source = daemon.activeSource, !daemon.switching else { return }
        let refresh = retry > 0 && loadedSource == source.id
        if loadedSource != source.id {
            rows = nil
            forYou = nil
            pageRows = [:]
            genres = nil
            loadedSource = source.id
        }
        refreshing = true
        defer { if !Task.isCancelled { refreshing = false } }
        var issues: [String: CatalogFailure] = [:]
        func record(_ error: any Error, at key: String) {
            let failure = CatalogFailure(error)
            if !failure.unsupported { issues[key] = failure }
        }
        if source.capabilities.discover {
            do {
                let fresh = try await (refresh ? api.refreshDiscoverRows(.init()) : api.getDiscoverRows(.init()))
                guard !Task.isCancelled else { return }
                rows = fresh
            } catch {
                record(error, at: "discover")
            }
            guard !Task.isCancelled else { return }
            do {
                let mix = try await (refresh ? api.refreshForYou(.init()) : api.getForYou(.init()))
                guard !Task.isCancelled else { return }
                forYou = mix
            } catch {
                record(error, at: "forYou")
            }
        } else {
            rows = nil
            forYou = nil
        }
        var fetched: [String: CatalogShelf] = [:]
        for page in pages where page.landing {
            guard !Task.isCancelled else { return }
            do {
                let key = CatalogCache.Key(kind: .page, id: page.id)
                let detail = try await CatalogCache.shared.fetch(key, api: api, refresh: true)
                guard var first = detail.shelves.first(where: { !$0.items.isEmpty }) else { continue }
                first.title = page.label.string
                first.clearStrapline()
                first.moreRef = page.id
                first.moreKind = .page
                fetched[page.id] = first
            } catch {
                record(error, at: "page:" + page.id)
            }
        }
        guard !Task.isCancelled else { return }
        pageRows = fetched
        if source.capabilities.searchFilters.isEmpty {
            do {
                let index = try await GenreInfo.read(api)
                guard !Task.isCancelled else { return }
                genres = index
            } catch {
                record(error, at: "genres")
            }
        } else { genres = nil }
        if !Task.isCancelled { failures = issues }
    }

    @ViewBuilder private var discoverRows: some View {
        if let rows {
            if !rows.mixes.isEmpty {
                CatalogShelfView(shelf: .with {
                    $0.title = fluent("mac_mixes_for_you")
                    $0.items = rows.mixes
                })
            }
            if !rows.neverPlayed.isEmpty {
                Shelf(title: Strings.label("discover_never_played", "Never Played")) {
                    ForEach(rows.neverPlayed, id: \.id) { album in
                        Tile(
                            title: album.title,
                            subtitle: album.artist,
                            artwork: album.hasArtwork ? album.artwork : nil,
                            open: { shell.open(.album(id: album.id, title: album.title)) },
                            menu: AnyView(AlbumMenu(id: album.id, title: album.title))
                        )
                        .frame(width: 170)
                    }
                }
            }
            if !rows.forgottenFavorites.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeading(title: Strings.label("discover_forgotten_favorites", "Forgotten Favorites"))
                        .padding(.horizontal, 28)
                    TrackRows(tracks: Array(rows.forgottenFavorites.prefix(20)), oneClick: true) {
                        Playback.shared.playSong(rows.forgottenFavorites[$0], radio: daemon.capabilities.trackRadio)
                    }
                    .padding(.horizontal, 18)
                }
            }
        }
    }

}

/// Every page the source publishes, as a row of capsules under the title: the way into the
/// pages that have no row of their own below.
struct SourcePageChips: View {
    private var shell: Shell { .shared }
    let pages: [Kopuz_V1_PageEntry]

    var body: some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: 8) {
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
                Text(fluent("mac_your_mix"))
                    .font(.title.bold())
                Text(fluent("mac_arg1_picked_from_what_you_love", ["v1": counted(tracks.count, .song)]))
                    .foregroundStyle(.secondary)
                PlayButtons(target: .songs("mix")) {
                    Playback.shared.play(.songs("mix"), tracks: tracks)
                } shuffle: {
                    Playback.shared.play(.songs("mix"), tracks: tracks, shuffle: true)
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
