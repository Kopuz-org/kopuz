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
    /// A shelf of search results, where a song row follows the source's search behaviour.
    var searching = false
    @State private var hover = ShelfHover()

    var body: some View {
        let tracks = shelf.items.filter(\.hasTrack).map(\.track)
        let rows = (shelf.layout == .list || shelf.layout == .trackGrid) && tracks.count == shelf.items.count
        let mixed = shelf.layout == .list || shelf.layout == .trackGrid
        // Items with no picture at all (moods, genres) are links by name, not covers.
        let bare = !shelf.items.isEmpty && !shelf.items.contains(where: \.hasArtwork)
        // One view at the root: a lazy stack opens each shelf it passes to count what is in it
        // unless the root is known to be a single view.
        VStack(alignment: .leading, spacing: 10) {
            heading
                .padding(.horizontal, 28)
            if bare, shelf.layout == .grid, !compact {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 170, maximum: 240), spacing: 18)], alignment: .leading, spacing: 18) {
                    ForEach(Array(shelf.items.enumerated()), id: \.offset) { _, item in
                        CategoryCard(title: item.title) { shell.open(item) }
                            .contextMenu { CatalogItemMenu(item: item) }
                    }
                }
                .padding(.horizontal, 28)
            } else if bare {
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
            } else {
                items(tracks: tracks, rows: rows, mixed: mixed)
            }
        }
    }

    @ViewBuilder
    private func items(tracks: [Track], rows: Bool, mixed: Bool) -> some View {
        switch rows ? .list : (mixed ? .carousel : shelf.layout) {
        case .list:
            LazyVGrid(columns: shelf.layout == .trackGrid
                ? [GridItem(.adaptive(minimum: 340), spacing: 18)]
                : [GridItem(.flexible())], spacing: 0) {
                ForEach(Array(tracks.enumerated()), id: \.offset) { index, track in
                    TrackRow(track: track, index: index, showsAlbum: shelf.layout == .list, catalog: shelf.items[index]) {
                        if searching, daemon.capabilities.searchRadio {
                            Playback.shared.playSong(track, radio: true)
                        } else if searching {
                            Playback.shared.play(row: index, of: tracks, in: list)
                        } else {
                            Playback.shared.playSong(shelf.items[index])
                        }
                    }
                }
            }
            .padding(.horizontal, 18)
        case .grid:
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 150, maximum: 210), spacing: 18, alignment: .top)], alignment: .leading, spacing: 24) {
                ForEach(Array(shelf.items.enumerated()), id: \.offset) { _, item in
                    tile(item)
                }
            }
            .padding(.horizontal, 28)
        default:
            let tileWidth: CGFloat = shelf.layout == .hero ? 300 : 150
            let spacing: CGFloat = 18
            ScrollView(.horizontal) {
                LazyHStack(alignment: .top, spacing: spacing) {
                    ForEach(Array(shelf.items.enumerated()), id: \.offset) { index, item in
                        tile(item, width: tileWidth, hover: hover, index: index)
                    }
                }
                .padding(.bottom, 6)
                .modifier(ShelfInteraction(
                    hover: hover,
                    stride: tileWidth + spacing,
                    tileWidth: tileWidth,
                    count: shelf.items.count,
                    onTap: { index in shell.open(shelf.items[index]) },
                    contextMenu: { index in
                        let item = shelf.items[index]
                        return (AnyView(CatalogItemMenu(item: item)), item.hasArtwork ? item.artwork : nil, item.title)
                    }
                ))
            }
            .scrollIndicators(.never)
            .shelfOverflow()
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
        guard shelf.hasMoreRef, !shelf.moreRef.isEmpty, shelf.moreKind != .podcast else { return nil }
        return {
            let kind: Kopuz_V1_CatalogItemKind = switch shelf.moreKind {
            case .unknown, .track, .video, .episode: .playlist
            default: shelf.moreKind
            }
            shell.open(.catalog(kind: kind, id: shelf.moreRef, title: shelf.title))
        }
    }

    private func tile(_ item: CatalogItem, width: CGFloat? = nil, hover: ShelfHover? = nil, index: Int? = nil) -> some View {
        Tile(
            title: item.title,
            subtitle: item.hasSubtitle ? item.subtitle : "",
            artwork: item.hasArtwork ? item.artwork : nil,
            symbol: item.kind.symbol,
            round: item.kind == .artist,
            target: item.kind.playable ? Self.target(item) : nil,
            play: item.kind.playable ? { play(item) } : nil,
            open: { shell.open(item) },
            width: width,
            shelfHover: hover,
            shelfIndex: index,
            lazyMenu: { AnyView(CatalogItemMenu(item: item)) }
        )
    }

    /// A shelf's songs play as one list, named by the shelf so its rows agree on what is playing.
    private var list: PlayTarget { .songs("shelf\u{1F}\(shelf.title)") }

    private static func target(_ item: CatalogItem) -> PlayTarget {
        item.hasTrack ? .track(item.track.key) : .catalog(item.kind, item.id)
    }

    private func play(_ item: CatalogItem) {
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
                Button("Play", systemImage: "play") { Playback.shared.playCatalog(kind: item.kind, id: item.id) }
                Button("Shuffle", systemImage: "shuffle") { Playback.shared.playCatalog(kind: item.kind, id: item.id, shuffle: true) }
            } else {
                Button("Open", systemImage: "arrow.up.right") { shell.open(item) }
            }
            if item.kind == .playlist, daemon.capabilities.playlistRadio {
                Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(item.id)) }
            }
            if item.kind == .album, daemon.capabilities.albumRadio {
                Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.albumRadio(item.id)) }
            }
            if marks.offers(.follow, item.actions) || marks.offers(.save, item.actions) || CatalogRateItems.offered(item.actions) {
                Divider()
                CatalogMarkItems(actions: item.actions)
                CatalogRateItems(item: item)
            }
            if item.hasWebURL, let url = URL(string: item.webURL) {
                Divider()
                ShareLink(item: url)
                Button("Copy Link", systemImage: "link") { daemon.copyLink(url.absoluteString) }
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
    @State private var editing = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 34) {
                VStack(alignment: .leading, spacing: 14) {
                    header
                    if let detail, !detail.chips.isEmpty {
                        chips(detail.chips)
                    }
                }
                Loadable(value: detail, error: error, isEmpty: Self.isEmpty, empty: ("Nothing Here", kind.symbol), retry: {
                    error = nil
                    Task { await load() }
                }) { detail in
                    content(detail)
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(detail?.title ?? title)
        .task(id: chip ?? id) { await load() }
        .sheet(isPresented: $editing) {
            if let detail {
                PlaylistDetailsSheet(
                    id: detail.id,
                    description: detail.hasDescription_p ? detail.description_p : "",
                    privacy: detail.privacy
                ) {
                    Task { await load() }
                }
            }
        }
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
            PageHeader(verbatim: detail?.title ?? title) {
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
            let album = kind == Kopuz_V1_CatalogItemKind.album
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
                ViewThatFits(in: .horizontal) {
                    shuffleRadioButton(detail.shuffleRadio, shuffling: shuffling, circle: false)
                    shuffleRadioButton(detail.shuffleRadio, shuffling: shuffling, circle: true)
                }
            } else if detail.hasPlaybackID {
                let playlist = PlayTarget.catalog(.playlist, detail.playbackID)
                let state = Playback.shared.state(of: playlist)
                ViewThatFits(in: .horizontal) {
                    playbackIDButton(playlist, id: detail.playbackID, state: state, circle: false)
                    playbackIDButton(playlist, id: detail.playbackID, state: state, circle: true)
                }
            }
            if CatalogMarks.shared.offers(.follow, detail.actions) {
                CatalogMarkButton(mark: .follow, actions: detail.actions)
            } else if CatalogMarks.shared.offers(.save, detail.actions) {
                CatalogMarkButton(mark: .save, actions: detail.actions)
            }
            MoreActionsMenu { more(detail) }
        }
    }

    private func shuffleRadioButton(_ radio: String, shuffling: Bool, circle: Bool) -> some View {
        Button {
            Playback.shared.shuffle(target, .playlistRadio(radio))
        } label: {
            if circle {
                if shuffling { PlayGlyph(state: .loading) } else { Image(systemName: "shuffle") }
            } else {
                Label {
                    Text("Shuffle")
                } icon: {
                    if shuffling { PlayGlyph(state: .loading) } else { Image(systemName: "shuffle") }
                }
            }
        }
        .buttonStyle(ActionButtonStyle(prominent: true, circle: circle))
        .help("Shuffle")
        .accessibilityLabel("Shuffle")
    }

    private func playbackIDButton(_ playlist: PlayTarget, id: String, state: Playback.State, circle: Bool) -> some View {
        Button {
            Playback.shared.press(playlist) { Playback.shared.playCatalog(kind: .playlist, id: id) }
        } label: {
            if circle { PlayGlyph(state: state) } else { PlayLabel(state: state) }
        }
        .buttonStyle(ActionButtonStyle(prominent: true, circle: circle))
        .help(state.help)
        .accessibilityLabel(state.help)
    }

    @ViewBuilder
    private func more(_ detail: Kopuz_V1_CatalogDetail) -> some View {
        let capabilities = daemon.capabilities
        let item = CatalogItem.with { $0.actions = detail.actions }
        Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
            daemon.enqueue(detail.tracks, next: false)
        }
        .disabled(detail.tracks.isEmpty)
        if detail.hasMixRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(detail.mixRadio)) }
        } else if kind == .playlist, capabilities.playlistRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(detail.id)) }
        } else if kind == .album, capabilities.albumRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.albumRadio(detail.id)) }
        }
        if capabilities.playlists != .none, !detail.tracks.isEmpty {
            Divider()
            AddToPlaylistMenu { detail.tracks }
        }
        if capabilities.downloads, !detail.tracks.isEmpty {
            Divider()
            DownloadItems(tracks: detail.tracks, title: "Download All")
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
            Button("Copy Link", systemImage: "link") { daemon.copyLink(url.absoluteString) }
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
                Button("Edit Details…", systemImage: "pencil") { editing = true }
            }
            if capabilities.playlists != .none, owned || marks.isOn(.save, detail.actions) {
                if !(owned && capabilities.playlistDetails) { Divider() }
                Button(owned ? "Delete Playlist…" : "Remove from Library…", systemImage: "trash", role: .destructive) {
                    deleteAtSource(detail, owned: owned)
                }
            }
        }
    }

    private func deleteAtSource(_ detail: Kopuz_V1_CatalogDetail, owned: Bool) {
        let service = daemon.activeSource?.service.name.string ?? ""
        let alert = NSAlert()
        if owned {
            alert.messageText = String(localized: "Delete This Playlist?")
            alert.informativeText = String(localized: "\u{201C}\(detail.title)\u{201D} will be deleted from \(service) for good.")
            alert.addButton(withTitle: String(localized: "Delete"))
        } else {
            alert.messageText = String(localized: "Remove from Your Library?")
            alert.informativeText = String(localized: "\u{201C}\(detail.title)\u{201D} leaves your \(service) library. The playlist itself stays on \(service).")
            alert.addButton(withTitle: String(localized: "Remove"))
        }
        alert.addButton(withTitle: String(localized: "Cancel"))
        alert.buttons.first?.hasDestructiveAction = true
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        guard owned else {
            CatalogMarks.shared.set(.save, detail.actions, on: false)
            return
        }
        let playlist = detail.id
        Task {
            guard await daemon.perform({ try await $0.deletePlaylist(.with { $0.id = playlist }) }) != nil else { return }
            await daemon.loadPlaylists()
            if shell.path.last == .catalog(kind: kind, id: id, title: title) { shell.path.removeLast() }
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
                        .accessibilityAddTraits(selected ? .isSelected : [])
                }
            }
            .padding(.vertical, 2)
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
            let loaded = try await api.getCatalogDetail(request)
            guard !Task.isCancelled else { return }
            detail = loaded
            error = nil
        } catch {
            guard !Task.isCancelled, !Daemon.cancelled(error) else { return }
            if detail == nil {
                self.error = Daemon.describe(error)
            } else {
                daemon.raise(Notice(level: .error, text: Daemon.describe(error)))
            }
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
            Text("Edit Details")
                .font(.headline)
            VStack(alignment: .leading, spacing: 6) {
                Text("Description")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                TextField("Description", text: $description, prompt: Text("Add a Description"), axis: .vertical)
                    .textFieldStyle(.roundedBorder)
                    .labelsHidden()
                    .lineLimit(3...6)
            }
            Picker("Who Can See It", selection: $privacy) {
                Text("Public").tag(Kopuz_V1_PlaylistPrivacy.public)
                Text("Unlisted").tag(Kopuz_V1_PlaylistPrivacy.unlisted)
                Text("Private").tag(Kopuz_V1_PlaylistPrivacy.private)
            }
            .pickerStyle(.radioGroup)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Save", action: save)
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

/// The source's home feed, one shelf after another, read further as it scrolls.
struct CatalogFeed: View {
    private var daemon: Daemon { .shared }
    @State private var shelves: [CatalogShelf] = []
    @State private var continuation: String?
    @State private var phase = Phase.loading
    @State private var moreFailed = false
    @State private var attempt = 0

    private enum Phase { case loading, loaded, failed }

    var body: some View {
        LazyVStack(alignment: .leading, spacing: 34) {
            ForEach(Array(shelves.enumerated()), id: \.offset) { _, shelf in
                CatalogShelfView(shelf: shelf)
            }
            if let continuation {
                if moreFailed {
                    Button("Try Again") {
                        moreFailed = false
                        Task { await load(after: continuation) }
                    }
                    .frame(maxWidth: .infinity)
                } else {
                    ProgressView()
                        .frame(maxWidth: .infinity)
                        .whileVisible(continuation) { await load(after: continuation) }
                }
            } else if shelves.isEmpty, phase == .loading {
                ProgressView()
                    .frame(maxWidth: .infinity, minHeight: 120)
            } else if shelves.isEmpty, phase == .failed {
                ContentUnavailableView {
                    Label("Couldn't Load", systemImage: "exclamationmark.triangle")
                } actions: {
                    Button("Try Again") { attempt += 1 }
                }
                .frame(maxWidth: .infinity, minHeight: 160)
            }
        }
        .task(id: "\(daemon.activeSource?.id ?? "")|\(attempt)") {
            shelves = []
            continuation = nil
            moreFailed = false
            phase = .loading
            await load(after: nil)
        }
    }

    /// The first page, or the one after `token` while it is still the next one to read.
    private func load(after token: String?) async {
        let request = Kopuz_V1_CatalogRequest.with { if let token { $0.continuation = token } }
        let page = await daemon.perform { try await $0.getCatalog(request) }
        guard !Task.isCancelled, token == continuation else { return }
        guard let page else {
            if token == nil { phase = .failed } else { moreFailed = true }
            return
        }
        moreFailed = false
        shelves = token == nil ? page.shelves : shelves + page.shelves
        continuation = page.hasContinuation ? page.continuation : nil
        phase = .loaded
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
    @State private var loadingPages = false
    @State private var pageRows: [String: CatalogShelf] = [:]

    var body: some View {
        let landingPages = pages.filter(\.landing)
        ScrollView {
            VStack(alignment: .leading, spacing: 34) {
                PageHeader(verbatim: fluent("discover")) {
                    Button { Task { await refresh() } } label: {
                        Label {
                            Text("Refresh")
                        } icon: {
                            if refreshing { PlayGlyph(state: .loading) } else { Image(systemName: "arrow.clockwise") }
                        }
                    }
                    .labelStyle(.iconOnly)
                    .disabled(refreshing)
                    .help("Refresh")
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
                } else if loadingPages && pageRows.isEmpty {
                    ProgressView()
                        .frame(maxWidth: .infinity, minHeight: 240)
                }
                ForEach(landingPages, id: \.id) { page in
                    if let shelf = pageRows[page.id] {
                        CatalogShelfView(shelf: shelf, compact: true)
                    }
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(fluent("discover"))
        .onChange(of: daemon.activeSource?.id) {
            rows = nil
            forYou = nil
            error = nil
            pageRows = [:]
        }
        .task(id: daemon.activeSource?.id) { await load() }
        .task(id: daemon.activeSource?.id) { await loadPageRows() }
    }

    /// Each page the source marks for the landing, previewed by its first shelf that holds
    /// anything under the page's own name; the heading opens the whole page.
    private func loadPageRows() async {
        let landing = pages.filter(\.landing)
        guard !landing.isEmpty else {
            pageRows = [:]
            return
        }
        loadingPages = true
        defer { loadingPages = false }
        for page in landing {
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
                            open: { shell.open(.album(id: album.id, title: album.title)) },
                            menu: AnyView(AlbumMenu(id: album.id, title: album.title))
                        )
                        .frame(width: 170)
                    }
                }
            }
            if !rows.forgottenFavorites.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeading(title: "Forgotten Favorites")
                        .padding(.horizontal, 28)
                    TrackRows(tracks: Array(rows.forgottenFavorites.prefix(20)), oneClick: true) {
                        Playback.shared.playSong(rows.forgottenFavorites[$0], radio: daemon.capabilities.trackRadio)
                    }
                    .padding(.horizontal, 18)
                }
            }
        }
    }

    private func load() async {
        guard daemon.capabilities.discover, let api = daemon.api else {
            rows = nil
            forYou = nil
            error = nil
            return
        }
        do {
            let loaded = try await api.getDiscoverRows(.init())
            guard !Task.isCancelled else { return }
            rows = loaded
            error = nil
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error), rows == nil {
                self.error = Daemon.describe(error)
            }
        }
        let mix = try? await api.getForYou(.init())
        if !Task.isCancelled { forYou = mix }
    }

    private func refresh() async {
        refreshing = true
        defer { refreshing = false }
        if daemon.capabilities.discover {
            if let fresh = await daemon.perform({ try await $0.refreshDiscoverRows(.init()) }) { rows = fresh }
            if let fresh = await daemon.perform({ try await $0.refreshForYou(.init()) }) { forYou = fresh }
        }
        await loadPageRows()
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
    @State private var width: CGFloat = 0

    var body: some View {
        HStack(spacing: 20) {
            if width >= 480 {
                ZStack {
                    ForEach(Array(tracks.prefix(3).enumerated().reversed()), id: \.offset) { index, track in
                        Artwork(ref: track.hasArtwork ? track.artwork : nil)
                            .cover(120, radius: 8)
                            .rotationEffect(.degrees(Double(index) * 6 - 6))
                            .offset(x: CGFloat(index - 1) * 14)
                            .shadow(radius: 4, y: 2)
                    }
                }
                .frame(width: 170, height: 140)
            }
            VStack(alignment: .leading, spacing: 6) {
                Text("Your Mix")
                    .font(.title.bold())
                Text("\(counted(tracks.count, "song")) picked from what you love.")
                    .foregroundStyle(.secondary)
                PlayButtons(target: .songs("mix")) {
                    Playback.shared.play(.songs("mix"), tracks: tracks)
                } shuffle: {
                    Playback.shared.play(.songs("mix"), tracks: tracks, shuffle: true)
                }
                .padding(.top, 6)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(22)
        .background(.quinary, in: .rect(cornerRadius: 14, style: .continuous))
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .padding(.horizontal, 28)
    }
}
