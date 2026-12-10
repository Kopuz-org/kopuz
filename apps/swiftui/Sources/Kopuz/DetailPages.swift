import AppKit
import KopuzProto
import SwiftUI

/// A cover, or a 2x2 mosaic when `mosaic` holds four covers, for pages whose subject has no art of
/// its own.
struct HeaderCover: View {
    let artwork: Kopuz_V1_ArtworkRef?
    var mosaic: [Kopuz_V1_ArtworkRef] = []
    var symbol = "square.stack"
    var hq = false

    var body: some View {
        if artwork == nil, mosaic.count >= 4 {
            Grid(horizontalSpacing: 0, verticalSpacing: 0) {
                GridRow {
                    Artwork(ref: mosaic[0], hq: hq)
                    Artwork(ref: mosaic[1], hq: hq)
                }
                GridRow {
                    Artwork(ref: mosaic[2], hq: hq)
                    Artwork(ref: mosaic[3], hq: hq)
                }
            }
        } else {
            Artwork(ref: artwork ?? mosaic.first, symbol: symbol, hq: hq)
        }
    }
}

/// A blurred wash of a cover's own colors that runs up under the toolbar and the floating sidebar.
private struct HeaderWash: View {
    let artwork: Kopuz_V1_ArtworkRef?
    var mosaic: [Kopuz_V1_ArtworkRef] = []
    var symbol = "square.stack"
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let light = scheme == .light
        HeaderCover(artwork: artwork, mosaic: mosaic, symbol: symbol)
            .frame(height: 440 + Self.rise)
            .frame(maxWidth: .infinity)
            .blur(radius: 90, opaque: true)
            // Over white the blurred mix of a cover's hues turns grey-brown; lifting saturation and
            // brightness keeps it a tint of the cover instead.
            .saturation(light ? 1.5 : 1.15)
            .brightness(light ? 0.12 : -0.04)
            .opacity(light ? 0.42 : 0.6)
            .mask(LinearGradient(stops: [
                .init(color: .black, location: 0),
                .init(color: .black.opacity(0.7), location: 0.45),
                .init(color: .clear, location: 1),
            ], startPoint: .top, endPoint: .bottom))
            .extendedBehindChrome()
            // The scroll view hands the toolbar's height to its content as an inset rather than a
            // safe area, so ignoring the safe area alone leaves a flat band under the toolbar.
            .offset(y: -Self.rise)
            .allowsHitTesting(false)
    }

    static let rise: CGFloat = 140
}

extension View {
    /// Let a header wash show through the window toolbar, which keeps a soft scroll edge so its
    /// controls stay legible once content scrolls under it.
    @ViewBuilder
    func washedToolbar() -> some View {
        if #available(macOS 26.0, *) {
            scrollEdgeEffectStyle(.soft, for: .top)
                .toolbarBackgroundVisibility(.hidden, for: .windowToolbar)
        } else {
            self
        }
    }
}

/// The cover edge for a header `width` points wide: 270 on wide windows, down to 170 on narrow.
private func headerCoverSize(_ width: CGFloat) -> CGFloat {
    min(270, max(170, (width - 56) * 0.26))
}

/// Cover left, then title, byline, a small line of facts and the actions, the way Music heads an
/// album or a playlist.
struct DetailHeader<Byline: View, Actions: View>: View {
    let title: String
    let artwork: Kopuz_V1_ArtworkRef?
    var mosaic: [Kopuz_V1_ArtworkRef] = []
    var symbol = "square.stack"
    var facts = ""
    var summary = ""
    @ViewBuilder var byline: Byline
    @ViewBuilder var actions: Actions
    @State private var width: CGFloat = 900

    var body: some View {
        let size = headerCoverSize(width)
        let titleSize: CGFloat = size >= 230 ? 30 : 25
        HStack(alignment: .bottom, spacing: size >= 230 ? 30 : 22) {
            HeaderCover(artwork: artwork, mosaic: mosaic, symbol: symbol, hq: true)
                .cover(size, radius: 10)
                .shadow(color: .black.opacity(0.18), radius: 22, y: 10)
            VStack(alignment: .leading, spacing: 0) {
                Text(title)
                    .font(.system(size: titleSize, weight: .bold))
                    .lineLimit(2)
                    .textSelection(.enabled)
                    .accessibilityAddTraits(.isHeader)
                byline
                    .font(.system(size: titleSize))
                    .lineLimit(1)
                if !facts.isEmpty {
                    Text(facts)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .textCase(.uppercase)
                        .lineLimit(1)
                        .padding(.top, 6)
                }
                if !summary.isEmpty {
                    Text(summary)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .lineLimit(3)
                        .help(summary)
                        .padding(.top, 10)
                }
                actions
                    .padding(.top, 16)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 28)
        .padding(.top, 24)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .background(alignment: .top) {
            HeaderWash(artwork: artwork, mosaic: mosaic, symbol: symbol)
        }
    }
}

/// A round portrait beside the name, larger and centered on it, for artists.
struct ArtistHeader<Actions: View>: View {
    let name: String
    let artwork: Kopuz_V1_ArtworkRef?
    var facts = ""
    var summary = ""
    @ViewBuilder var actions: Actions
    @State private var width: CGFloat = 900

    var body: some View {
        let size = headerCoverSize(width) * 0.85
        HStack(alignment: .center, spacing: size >= 200 ? 34 : 24) {
            Artwork(ref: artwork, symbol: "music.microphone", hq: true)
                .cover(size, radius: size / 2)
                .shadow(color: .black.opacity(0.18), radius: 22, y: 10)
            VStack(alignment: .leading, spacing: 0) {
                Text(name)
                    .font(.system(size: size >= 200 ? 44 : 34, weight: .bold))
                    .lineLimit(2)
                    .minimumScaleFactor(0.8)
                    .textSelection(.enabled)
                    .accessibilityAddTraits(.isHeader)
                if !facts.isEmpty {
                    Text(facts)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .textCase(.uppercase)
                        .lineLimit(1)
                        .padding(.top, 4)
                }
                if !summary.isEmpty {
                    Text(summary)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .lineLimit(3)
                        .help(summary)
                        .padding(.top, 10)
                }
                actions
                    .padding(.top, 16)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 28)
        .padding(.top, 24)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .background(alignment: .top) {
            HeaderWash(artwork: artwork, symbol: "music.microphone")
        }
    }
}

/// A section title in the shelf style, with a chevron when it opens more.
struct SectionHeading: View {
    let title: Text
    var more: (() -> Void)?

    init(title: LocalizedStringKey, more: (() -> Void)? = nil) {
        self.title = Text(title)
        self.more = more
    }

    init(verbatim title: String, more: (() -> Void)? = nil) {
        self.title = Text(verbatim: title)
        self.more = more
    }

    var body: some View {
        if let more {
            Button(action: more) {
                HStack(alignment: .firstTextBaseline, spacing: 4) {
                    title
                    Image(systemName: "chevron.forward")
                        .font(.title3.weight(.semibold))
                        .foregroundStyle(.secondary)
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .font(.title2.bold())
            .accessibilityAddTraits(.isHeader)
        } else {
            title
                .font(.title2.bold())
                .accessibilityAddTraits(.isHeader)
        }
    }
}

/// "12 songs, 43 minutes", the line Music puts under a track list.
func songsAndLength(_ tracks: [Track]) -> String {
    var line = counted(tracks.count, "song")
    let total = tracks.reduce(UInt64(0)) { $0 + $1.durationMs }
    if total > 0 {
        line += ", " + Duration.milliseconds(Int64(total)).formatted(.units(allowed: [.hours, .minutes], width: .wide))
    }
    return line
}

/// Up to four covers of different albums among `tracks`, for a mosaic.
func distinctCovers(_ tracks: [Track]) -> [Kopuz_V1_ArtworkRef] {
    var seen = Set<String>()
    var covers: [Kopuz_V1_ArtworkRef] = []
    for track in tracks where track.hasArtwork {
        let album = track.albumID.isEmpty ? track.key : track.albumID
        guard seen.insert(album).inserted else { continue }
        covers.append(track.artwork)
        if covers.count == 4 { break }
    }
    return covers
}

struct AlbumPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let id: String
    let title: String
    @State private var album: Album?
    @State private var tracks: [Track]?
    @State private var error: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                DetailHeader(
                    title: album?.title ?? title,
                    artwork: album?.hasArtwork == true ? album?.artwork : nil,
                    facts: facts
                ) {
                    if let album {
                        if album.hasArtistKey, !album.artistKey.isEmpty {
                            Button(album.artist) { shell.open(.artist(key: album.artistKey, name: album.artist)) }
                                .buttonStyle(.plain)
                                .foregroundStyle(.tint)
                                .help("Go to Artist")
                        } else {
                            Text(album.artist).foregroundStyle(.secondary)
                        }
                    }
                } actions: {
                    PlayButtons {
                        daemon.play(.album(id))
                    } shuffle: {
                        daemon.play(.album(id), shuffle: true)
                    }
                }
                Loadable(value: tracks, error: error, isEmpty: \.isEmpty) { tracks in
                    VStack(alignment: .leading, spacing: 0) {
                        discs(tracks)
                        Text(songsAndLength(tracks))
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 28)
                            .padding(.top, 14)
                    }
                }
                .padding(.top, 26)
                PluginPanels(place: .album, target: .albumID(id))
                    .padding(.top, 34)
            }
            .padding(.bottom, 24)
        }
        .washedToolbar()
        .navigationTitle(album?.title ?? title)
        .toolbar {
            ToolbarItem {
                Menu("More", systemImage: "ellipsis.circle") {
                    let keys = (tracks ?? []).map(\.key)
                    if daemon.capabilities.albumRadio {
                        Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.albumRadio(id)) }
                    }
                    Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
                        daemon.enqueue(tracks ?? [], next: false)
                    }
                    .disabled(keys.isEmpty)
                    if daemon.capabilities.playlists != .none {
                        Button("New Playlist from Album…", systemImage: "text.badge.plus") { shell.prompt = .newPlaylist(tracks ?? []) }
                            .disabled(keys.isEmpty)
                    }
                    if daemon.capabilities.downloads {
                        Divider()
                        Button("Download Album", systemImage: "arrow.down.circle") { daemon.download(keys) }
                            .disabled(keys.isEmpty)
                    }
                    if daemon.capabilities.ripAudio {
                        Button("Save Audio To…", systemImage: "square.and.arrow.down") { daemon.ripAudio(keys) }
                            .disabled(keys.isEmpty)
                    }
                    if Hub.shared.room != nil {
                        Button("Add to Jam", systemImage: "person.2.wave.2") { Hub.shared.enqueue(keys) }
                            .disabled(keys.isEmpty)
                    }
                    PluginActionItems(place: .album, tracks: keys, album: id)
                }
                .help("More")
            }
        }
        .task(id: "\(id)-\(daemon.generation(.tracks))") {
            guard let api = daemon.api else { return }
            do {
                async let info = api.getAlbum(.with { $0.id = id })
                let loaded = try await readAll { page in
                    let answer = try await api.getAlbumTracks(.with {
                        $0.id = id
                        $0.page = page
                    })
                    return (answer.items, answer.total)
                }
                let answer = try await info
                album = answer.hasAlbum ? answer.album : nil
                tracks = loaded
                error = nil
            } catch {
                if tracks == nil { self.error = String(describing: error) }
            }
        }
    }

    /// The songs, under a heading per disc when the album spans more than one.
    @ViewBuilder
    private func discs(_ tracks: [Track]) -> some View {
        let groups = Self.discGroups(tracks)
        if groups.count > 1 {
            ForEach(groups, id: \.disc) { group in
                Text("Disc \(group.disc)")
                    .font(.headline)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 28)
                    .padding(.top, group.disc == groups.first?.disc ? 0 : 18)
                    .padding(.bottom, 4)
                TrackRows(tracks: group.indices.map { tracks[$0] }, numbered: true, showsAlbum: false, separators: true) {
                    daemon.play(.album(id), at: group.indices[$0])
                }
                .padding(.horizontal, 18)
            }
        } else {
            TrackRows(tracks: tracks, numbered: true, showsAlbum: false, separators: true) {
                daemon.play(.album(id), at: $0)
            }
            .padding(.horizontal, 18)
        }
    }

    private static func discGroups(_ tracks: [Track]) -> [(disc: UInt32, indices: [Int])] {
        var groups: [(disc: UInt32, indices: [Int])] = []
        for (index, track) in tracks.enumerated() {
            let disc = track.hasDiscNumber && track.discNumber > 0 ? track.discNumber : 1
            if let at = groups.firstIndex(where: { $0.disc == disc }) {
                groups[at].indices.append(index)
            } else {
                groups.append((disc, [index]))
            }
        }
        return groups
    }

    private var facts: String {
        guard let album else { return "" }
        var parts: [String] = []
        if !album.genre.isEmpty { parts.append(album.genre) }
        if album.year > 0 { parts.append(String(album.year)) }
        return parts.joined(separator: " · ")
    }
}

struct ArtistPage: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let key: String
    let name: String
    @State private var artist: Artist?
    @State private var albums: [Album] = []
    @State private var tracks: [Track]?
    @State private var error: String?
    @State private var allSongs = false
    @State private var width: CGFloat = 900

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                ArtistHeader(
                    name: artist?.name ?? name,
                    artwork: artist?.hasArtwork == true ? artist?.artwork : nil,
                    facts: facts
                ) {
                    HStack(spacing: 10) {
                        PlayButtons {
                            daemon.play(.artist(key))
                        } shuffle: {
                            daemon.play(.artist(key), shuffle: true)
                        }
                        if daemon.capabilities.artistRadio {
                            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.artistRadio(key)) }
                                .labelStyle(.iconOnly)
                                .glassButton()
                                .buttonBorderShape(.circle)
                                .controlSize(.large)
                                .help("Start Station")
                        }
                    }
                }
                VStack(alignment: .leading, spacing: 34) {
                    Loadable(value: tracks, error: error, isEmpty: \.isEmpty) { tracks in
                        topSongs(tracks)
                    }
                    if !albums.isEmpty {
                        Shelf(title: "Albums") {
                            ForEach(albums, id: \.id) { album in
                                Tile(
                                    title: album.title,
                                    subtitle: album.year > 0 ? String(album.year) : "",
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
                    ArtistAboutView(key: key, name: artist?.name ?? name)
                    PluginPanels(place: .artist, target: .artistKey(key))
                }
                .padding(.top, 30)
            }
            .padding(.bottom, 24)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        }
        .washedToolbar()
        .navigationTitle(artist?.name ?? name)
        .toolbar {
            if !Plugins.shared.actions(for: .artist).isEmpty || daemon.capabilities.artistRadio {
                ToolbarItem {
                    Menu("More", systemImage: "ellipsis.circle") {
                        if daemon.capabilities.artistRadio {
                            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.artistRadio(key)) }
                        }
                        PluginActionItems(place: .artist, tracks: (tracks ?? []).map(\.key), artist: key)
                    }
                    .help("More")
                }
            }
        }
        .task(id: "\(key)-\(daemon.generation(.tracks))") {
            guard let api = daemon.api else { return }
            do {
                async let detail = api.getArtist(.with { $0.key = key })
                async let discography = api.getAlbums(.with {
                    $0.query.artistKey = key
                    $0.query.sort = [.with {
                        $0.field = .year
                        $0.descending = true
                    }]
                    $0.page.limit = 200
                })
                let loaded = try await readAll { page in
                    let answer = try await api.getArtistTracks(.with {
                        $0.key = key
                        $0.page = page
                    })
                    return (answer.items, answer.total)
                }
                artist = try await detail.info
                albums = (try? await discography.albums) ?? []
                tracks = loaded
                error = nil
            } catch {
                if tracks == nil { self.error = String(describing: error) }
            }
        }
    }

    /// The first few songs, in two columns read top to bottom on a wide window, or all of them.
    private func topSongs(_ tracks: [Track]) -> some View {
        let columns = width >= 1000 && tracks.count > 4 ? 2 : 1
        let limit = columns * 4
        let shown = allSongs ? tracks : Array(tracks.prefix(limit))
        let perColumn = Int((Double(shown.count) / Double(columns)).rounded(.up))
        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                SectionHeading(title: "Top Songs")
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
                    let slice = Array(shown.dropFirst(start).prefix(perColumn))
                    TrackRows(tracks: slice, showsAlbum: columns == 1) {
                        daemon.play(.artist(key), at: start + $0)
                    }
                    .frame(maxWidth: .infinity, alignment: .top)
                }
            }
            .padding(.horizontal, 18)
        }
    }

    private var facts: String {
        guard let artist else { return "" }
        var parts: [String] = []
        if artist.albumCount > 0 { parts.append(counted(artist.albumCount, "album")) }
        parts.append(counted(artist.trackCount, "song"))
        return parts.joined(separator: " · ")
    }
}

struct PlaylistPage: View {
    private var daemon: Daemon { .shared }
    let id: String
    @State private var tracks: [Track]?
    /// Where each shown song sits in the playlist, which differs from its row when a key in the
    /// playlist no longer resolves to a song.
    @State private var positions: [Int] = []
    @State private var error: String?

    private var playlist: Playlist? { daemon.playlists.first { $0.id == id } }
    private var editable: Bool { daemon.capabilities.playlists != .none }

    private func remove(at row: Int) {
        guard positions.indices.contains(row) else { return }
        let index = positions[row]
        tracks?.remove(at: row)
        positions = positions.enumerated().compactMap { offset, position in
            offset == row ? nil : (position > index ? position - 1 : position)
        }
        Task {
            _ = await daemon.perform { [id] in try await $0.removePlaylistTrack(.with {
                $0.id = id
                $0.index = UInt32(index)
            }) }
            await daemon.loadPlaylists()
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                DetailHeader(
                    title: playlist?.name ?? "",
                    artwork: playlist?.hasArtwork == true ? playlist?.artwork : nil,
                    mosaic: distinctCovers(tracks ?? []),
                    symbol: "music.note.list",
                    facts: tracks.map(songsAndLength) ?? ""
                ) {
                    EmptyView()
                } actions: {
                    PlayButtons {
                        daemon.play(.playlist(id))
                    } shuffle: {
                        daemon.play(.playlist(id), shuffle: true)
                    }
                    .disabled(tracks?.isEmpty ?? true)
                }
                Loadable(
                    value: tracks,
                    error: error,
                    isEmpty: \.isEmpty,
                    empty: ("This Playlist Is Empty", "music.note.list"),
                    emptyDescription: editable
                        ? "Add songs from their menu, or drag them onto the playlist in the sidebar."
                        : "Songs added to this playlist appear here."
                ) { tracks in
                    TrackRows(tracks: tracks, remove: editable ? { remove(at: $0) } : nil) {
                        daemon.play(.playlist(id), at: $0)
                    }
                    .padding(.horizontal, 18)
                }
                .padding(.top, 26)
            }
            .padding(.bottom, 24)
        }
        .washedToolbar()
        .navigationTitle(playlist?.name ?? "")
        .toolbar {
            if let playlist {
                ToolbarItem {
                    PlaylistMenu(playlist: playlist)
                }
            }
        }
        .task(id: playlist?.trackKeys) {
            guard let api = daemon.api, let playlist else { return }
            do {
                let resolved = try await api.getTracksByKeys(.with { $0.keys = playlist.trackKeys }).items
                let byKey = Dictionary(resolved.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
                let found = playlist.trackKeys.enumerated().compactMap { position, key in
                    byKey[key].map { (position, $0) }
                }
                positions = found.map(\.0)
                tracks = found.map(\.1)
                error = nil
            } catch {
                if tracks == nil { self.error = String(describing: error) }
            }
        }
    }
}

/// Play, rename and delete for a playlist, in the toolbar and the sidebar's context menu.
struct PlaylistMenu: View {
    let playlist: Playlist

    var body: some View {
        Menu {
            PlaylistActions(playlist: playlist)
        } label: {
            Label("Playlist", systemImage: "ellipsis.circle")
        }
        .menuIndicator(.hidden)
    }
}

struct PlaylistActions: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let playlist: Playlist

    var body: some View {
        Button("Play", systemImage: "play") { daemon.play(.playlist(playlist.id)) }
        Button("Shuffle", systemImage: "shuffle") { daemon.play(.playlist(playlist.id), shuffle: true) }
        if daemon.capabilities.playlistRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(playlist.id)) }
        }
        Divider()
        Button("Rename…", systemImage: "pencil") { shell.prompt = .rename(playlist) }
        Button("Delete Playlist…", systemImage: "trash", role: .destructive) {
            let alert = NSAlert()
            alert.messageText = String(localized: "Delete \u{201C}\(playlist.name)\u{201D}?")
            alert.informativeText = String(localized: "The songs stay in your library.")
            alert.addButton(withTitle: String(localized: "Delete"))
            alert.addButton(withTitle: String(localized: "Cancel"))
            alert.buttons.first?.hasDestructiveAction = true
            guard alert.runModal() == .alertFirstButtonReturn else { return }
            if shell.section == .playlist(playlist.id) { shell.section = .playlists }
            daemon.delete(playlist)
        }
    }
}
