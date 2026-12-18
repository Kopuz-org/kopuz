import AppKit
import GRPCCore
import KopuzProto
import SwiftUI

/// A cover, or a 2x2 mosaic when `mosaic` holds four covers, for pages whose subject has no art of
/// its own.
struct HeaderCover: View {
    let artwork: Kopuz_V1_ArtworkRef?
    var mosaic: [Kopuz_V1_ArtworkRef] = []
    var symbol = "square.stack"
    var hq = false
    var showsPlaceholder = true

    var body: some View {
        if artwork == nil, mosaic.count >= 4 {
            Grid(horizontalSpacing: 0, verticalSpacing: 0) {
                GridRow {
                    Artwork(ref: mosaic[0], hq: hq, showsPlaceholder: showsPlaceholder)
                    Artwork(ref: mosaic[1], hq: hq, showsPlaceholder: showsPlaceholder)
                }
                GridRow {
                    Artwork(ref: mosaic[2], hq: hq, showsPlaceholder: showsPlaceholder)
                    Artwork(ref: mosaic[3], hq: hq, showsPlaceholder: showsPlaceholder)
                }
            }
        } else {
            Artwork(ref: artwork ?? mosaic.first, symbol: symbol, hq: hq, showsPlaceholder: showsPlaceholder)
        }
    }
}

/// A blurred wash of a cover's own colors that runs up under the toolbar and the floating sidebar.
private struct HeaderWash: View {
    let artwork: Kopuz_V1_ArtworkRef?
    var mosaic: [Kopuz_V1_ArtworkRef] = []
    var symbol = "square.stack"
    @Environment(\.colorScheme) private var scheme
    @State private var drawn = false

    var body: some View {
        let light = scheme == .light
        HeaderCover(artwork: artwork, mosaic: mosaic, symbol: symbol, showsPlaceholder: false)
            .onPreferenceChange(ArtworkDrawn.self) { drawn = $0 }
            .frame(height: 440 + Self.rise)
            .frame(maxWidth: .infinity)
            .blur(radius: 90, opaque: true)
            // Over white the blurred mix of a cover's hues turns grey-brown; lifting saturation and
            // brightness keeps it a tint of the cover instead.
            .saturation(light ? 1.5 : 1.15)
            .brightness(light ? 0.12 : -0.04)
            // Flattened once into a bitmap; left as live filters, the 90 pt blur is recomputed on
            // every frame of a scroll.
            .drawingGroup()
            // A blurred placeholder is a grey blob on a dark square, so the wash waits for a cover.
            .opacity(drawn ? (light ? 0.42 : 0.6) : 0)
            .appAnimation(.easeOut(duration: 0.3), value: drawn)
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

/// Leave room for four icon buttons beside the cover when the inspector is open.
private func headerCoverSize(_ width: CGFloat) -> CGFloat {
    min(270, max(170, (width - 56) * 0.26), max(130, width - 236))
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
    /// The subject's menu, opened on the cover with the picture items after it.
    var coverMenu: AnyView?
    /// The suggested file name for Save Image, without its extension.
    var pictureName = ""
    /// Run by a click on the cover, where the subject's artwork can be replaced.
    var onCover: (() -> Void)?
    @ViewBuilder var byline: Byline
    @ViewBuilder var actions: Actions
    @Environment(\.pageContentWidth) private var width

    var body: some View {
        let cover = headerCoverSize(width)
        let large = cover >= 230
        let titleSize: CGFloat = large ? 30 : 25
        let spacing: CGFloat = large ? 30 : 22
        HStack(alignment: .bottom, spacing: spacing) {
            HeaderCover(artwork: artwork, mosaic: mosaic, symbol: symbol, hq: true)
                .cover(radius: 10)
                .modifier(HeaderCoverAction(action: onCover))
                .modifier(HeaderCoverMenu(menu: coverMenu, artwork: artwork, name: pictureName, plain: onCover == nil))
                .frame(width: cover)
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
                    .environment(\.actionRoom, width - 56 - cover - spacing)
                    .padding(.top, 16)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 28)
        .padding(.top, 24)
        .frame(minWidth: 0, maxWidth: .infinity)
        .background(alignment: .top) {
            HeaderWash(artwork: artwork, mosaic: mosaic, symbol: symbol)
        }
    }
}

private struct HeaderCoverAction: ViewModifier {
    let action: (() -> Void)?

    func body(content: Content) -> some View {
        if let action {
            Button(action: action) { content }
                .buttonStyle(.plain)
                .help(fluent("mac_choose_artwork") + "…")
                .accessibilityLabel(fluent("mac_choose_artwork") + "…")
        } else {
            content
        }
    }
}

private struct HeaderCoverMenu: ViewModifier {
    let menu: AnyView?
    let artwork: Kopuz_V1_ArtworkRef?
    let name: String
    /// False when the picture is already a button, which carries its own label.
    var plain = true

    func body(content: Content) -> some View {
        if let menu, plain {
            // A bare picture is no accessibility element, so VoiceOver and Show Menu would not
            // reach the menu on it.
            content
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(fluent("mac_artwork"))
                .accessibilityAddTraits(.isImage)
                .pictureMenu(artwork, name: name) { menu }
        } else if let menu {
            content.pictureMenu(artwork, name: name) { menu }
        } else {
            content
        }
    }
}

/// A round portrait beside the name, larger and centered on it, for artists.
struct ArtistHeader<Actions: View>: View {
    let name: String
    let artwork: Kopuz_V1_ArtworkRef?
    var facts = ""
    var summary = ""
    /// The artist's menu, opened on the photo with the picture items after it.
    var photoMenu: AnyView?
    /// Uploads a new photo from a click on the current one, where the source edits tags.
    var changePhoto: (() -> Void)?
    @ViewBuilder var actions: Actions
    @Environment(\.pageContentWidth) private var width

    var body: some View {
        let side = headerCoverSize(width) * 0.85
        let large = side >= 200
        let spacing: CGFloat = large ? 34 : 24
        HStack(alignment: .center, spacing: spacing) {
            photo
                .modifier(HeaderCoverMenu(menu: photoMenu, artwork: artwork, name: name, plain: changePhoto == nil))
                .frame(width: side)
                .shadow(color: .black.opacity(0.18), radius: 22, y: 10)
            VStack(alignment: .leading, spacing: 0) {
                Text(name)
                    .font(.system(size: large ? 44 : 34, weight: .bold))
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
                    .environment(\.actionRoom, width - 56 - side - spacing)
                    .padding(.top, 16)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 28)
        .padding(.top, 24)
        .frame(minWidth: 0, maxWidth: .infinity)
        .background(alignment: .top) {
            HeaderWash(artwork: artwork, symbol: "music.microphone")
        }
    }

    @ViewBuilder
    private var photo: some View {
        let picture = Artwork(ref: artwork, symbol: "music.microphone", hq: true).cover(radius: 135)
        if let changePhoto {
            Button(action: changePhoto) { picture.contentShape(.circle) }
                .buttonStyle(.plain)
                .help(fluent("change_photo"))
                .accessibilityLabel(fluent("change_photo"))
        } else {
            picture
        }
    }
}

/// A section title in the shelf style, with a See All link when it opens more.
struct SectionHeading: View {
    let title: Text
    var more: (() -> Void)?

    init(title: String, more: (() -> Void)? = nil) {
        self.title = Text(title)
        self.more = more
    }

    init(verbatim title: String, more: (() -> Void)? = nil) {
        self.title = Text(verbatim: title)
        self.more = more
    }

    var body: some View {
        SectionHeader(title: title, seeAll: more)
    }
}

/// "12 songs, 43 minutes", the line Music puts under a track list.
func songsAndLength(_ tracks: [Track]) -> String {
    var line = counted(tracks.count, .song)
    let total = tracks.reduce(UInt64(0)) { $0 + $1.durationMs }
    if total > 0 {
        // Under a minute, whole minutes would read "0 minutes".
        let units: Set<Duration.UnitsFormatStyle.Unit> = total < 60_000 ? [.seconds] : [.hours, .minutes]
        line += ", " + Duration.milliseconds(Int64(total)).formatted(.units(allowed: units, width: .wide).locale(Strings.locale))
    }
    return line
}

/// An artist's whole length as GPUI words it, "2 hr 5 min" or "43 min".
func totalDuration(ms: UInt64) -> String {
    let minutes = ms / 60_000
    if minutes >= 60 {
        return fluent("duration_hours_minutes", ["hours": String(minutes / 60), "minutes": String(minutes % 60)])
    }
    return fluent("duration_minutes", ["minutes": String(minutes)])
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
    @State private var missing = false

    @State private var catalog = false

    var body: some View {
        if catalog {
            CatalogDetailPage(kind: .album, id: id, title: title)
        } else if missing {
            ContentUnavailableView(fluent("album_not_found"), systemImage: "opticaldisc")
                .navigationTitle(title)
        } else {
            libraryAlbum
        }
    }

    private var libraryAlbum: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                DetailHeader(
                    title: album?.title ?? title,
                    artwork: album?.hasArtwork == true ? album?.artwork : nil,
                    facts: facts,
                    coverMenu: AnyView(AlbumMenu(id: id, title: album?.title ?? title, tracks: tracks)),
                    pictureName: album.map { "\($0.artist) - \($0.title)" } ?? title
                ) {
                    if let album {
                        if album.hasArtistKey, !album.artistKey.isEmpty {
                            Button(album.artist) { shell.open(.artist(key: album.artistKey, name: album.artist)) }
                                .buttonStyle(.plain)
                                .foregroundStyle(.tint)
                                .help(Strings.label("go_to_artist", "Go to Artist"))
                        } else {
                            Text(album.artist).foregroundStyle(.secondary)
                        }
                    }
                } actions: {
                    HStack(spacing: 10) {
                        PlayButtons(target: .album(id)) {
                            Playback.shared.play(.album(id))
                        } shuffle: {
                            Playback.shared.play(.album(id), shuffle: true)
                        }
                        if deletable { SelectAllSongs() }
                        if daemon.capabilities.ripAudio, let tracks, !tracks.isEmpty {
                            Button(fluent("cd_rip_flac") + "…", systemImage: "opticaldisc") { daemon.ripAudio(tracks.map(\.key)) }
                                .pageAction()
                        }
                        MoreActionsMenu { AlbumMenu(id: id, title: album?.title ?? title, tracks: tracks, playback: false) }
                    }
                }
                Loadable(value: tracks, error: error, isEmpty: \.isEmpty, empty: (fluent("mac_no_songs"), "music.note")) { tracks in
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
        .trackSelection(deletable ? tracks : nil, deletable: deletable) { index in
            if let tracks { Playback.shared.play(row: index, of: tracks, from: .album(id)) }
        }
        .navigationTitle(album?.title ?? title)
        .retryableLoad(id: "\(id)-\(daemon.generation(.tracks))-\(daemon.generation(.albums))-\(daemon.offlineReads)") {
            guard let api = daemon.api else { return }
            do {
                let answer = try await api.getAlbum(.with { $0.id = id })
                guard !Task.isCancelled else { return }
                if daemon.network.offlineMode == .off, !answer.hasAlbum || daemon.capabilities.albums == .remote {
                    catalog = true
                    return
                }
                missing = !answer.hasAlbum
                if missing { return }
                let loaded = try await readAll { page in
                    let answer = try await api.getAlbumTracks(.with {
                        $0.id = id
                        $0.page = page
                    })
                    return (answer.items, answer.total)
                }
                guard !Task.isCancelled else { return }
                album = answer.hasAlbum ? answer.album : nil
                tracks = daemon.playable(loaded)
                error = nil
            } catch {
                if (error as? RPCError)?.code == .notFound {
                    missing = true
                } else if tracks == nil, !Task.isCancelled {
                    self.error = Daemon.describe(error)
                }
            }
        }
    }

    /// The songs, under a heading per disc when the album spans more than one.
    @ViewBuilder
    private func discs(_ tracks: [Track]) -> some View {
        let groups = Self.discGroups(tracks)
        if groups.count > 1 {
            ForEach(groups, id: \.disc) { group in
                Text(fluent("mac_disc_arg1", ["v1": "\(group.disc)"]))
                    .font(.headline)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 28)
                    .padding(.top, group.disc == groups.first?.disc ? 0 : 18)
                    .padding(.bottom, 4)
                TrackRows(tracks: group.indices.map { tracks[$0] }, positions: group.indices, numbered: true, showsAlbum: false, separators: true, deletable: deletable) {
                    Playback.shared.play(row: group.indices[$0], of: tracks, from: .album(id))
                }
                .padding(.horizontal, 18)
            }
        } else {
            TrackRows(tracks: tracks, numbered: true, showsAlbum: false, separators: true, deletable: deletable) {
                Playback.shared.play(row: $0, of: tracks, from: .album(id))
            }
            .padding(.horizontal, 18)
        }
    }

    /// A source's own remote albums are not files on disk to delete.
    private var deletable: Bool { daemon.capabilities.albums != .remote }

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
    @State private var albums: [Album]?
    @State private var albumsError: String?
    @State private var tracks: [Track]?
    @State private var error: String?
    @State private var missing = false
    @State private var failure: String?
    @State private var allSongs = false
    @State private var wide = false
    @State private var remote: Kopuz_V1_CatalogDetail?
    @State private var songSort: SongField?
    @State private var songsDescending = false
    @State private var albumRead: Task<Void, Never>?
    @WindowSetting("artist.albums.list") private var albumList = false
    @WindowSetting("artist.albums.sort") private var albumSort: ArtistAlbumOrder = .year
    @WindowSetting("artist.albums.descending") private var albumsDescending = true

    /// The songs in the order the list shows them, which is the order they play in.
    private var songs: [Track]? {
        guard let tracks, let songSort, allSongs || tracks.count <= songLimit else { return tracks }
        return sortedSongs(tracks, by: songSort, descending: songsDescending)
    }

    private var songLimit: Int { (wide && (tracks?.count ?? 0) > 4 ? 2 : 1) * 4 }

    var body: some View {
        if daemon.capabilities.artists == .remote {
            CatalogDetailPage(kind: .artist, id: key, title: name)
        } else {
            libraryArtist
        }
    }

    private var libraryArtist: some View {
        let songs = songs
        return ScrollView {
            if missing {
                ContentUnavailableView(fluent("artist_not_found"), systemImage: "music.microphone")
                    .frame(maxWidth: .infinity, minHeight: 360)
            } else if let failure, artist == nil {
                Loadable(value: Optional<Artist>.none, error: failure, failure: { (fluent("artist_load_failed", ["error": $0]), nil) }) { _ in
                    EmptyView()
                }
            } else {
                page(songs)
            }
        }
        .trackSelection(songs, deletable: true) { index in
            if let songs { Playback.shared.play(row: index, of: songs, from: .artist(key)) }
        }
        .navigationTitle(artist?.name ?? name)
        .task(id: "\(key)-\(daemon.activeSource?.id ?? "")") {
            // The source's own profile of the artist carries its subscribe ref, mix and page.
            remote = nil
            let capabilities = daemon.capabilities
            guard capabilities.follow, let api = daemon.api else { return }
            remote = try? await api.getCatalogDetail(.with {
                $0.kind = .artist
                $0.id = key
            })
        }
        .retryableLoad(id: "\(key)-\(daemon.generation(.tracks))-\(daemon.generation(.artists))-\(daemon.offlineReads)") {
            await load()
        }
        .onChange(of: "\(albumSort)-\(albumsDescending)") {
            albumRead?.cancel()
            albumRead = Task { await readAlbums() }
        }
    }

    private func page(_ songs: [Track]?) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            ArtistHeader(
                name: artist?.name ?? name,
                artwork: artist?.hasArtwork == true ? artist?.artwork : nil,
                facts: facts,
                photoMenu: AnyView(ArtistMenu(key: key, name: artist?.name ?? name, tracks: tracks, remote: remote)),
                changePhoto: daemon.capabilities.editTags ? { [key] in ArtworkActions.choose(for: .with { $0.artistKey = key }) } : nil
            ) {
                HStack(spacing: 10) {
                    PlayButtons(target: .artist(key)) {
                        Playback.shared.play(.artist(key))
                    } shuffle: {
                        Playback.shared.play(.artist(key), shuffle: true)
                    }
                    SelectAllSongs()
                    if let remote, CatalogMarks.shared.offers(.follow, remote.actions) {
                        CatalogMarkButton(mark: .follow, actions: remote.actions)
                    }
                    MoreActionsMenu { ArtistMenu(key: key, name: artist?.name ?? name, tracks: tracks, remote: remote, playback: false) }
                }
            }
            VStack(alignment: .leading, spacing: 34) {
                Loadable(
                    value: songs, error: error, isEmpty: \.isEmpty,
                    empty: daemon.offlineReads ? (fluent("library_empty_offline"), "icloud.slash") : (fluent("mac_no_songs"), "music.note"),
                    emptyDescription: daemon.offlineReads ? fluent("library_empty_offline_detail") : nil,
                    emptyAction: daemon.offlineReads ? (fluent("offline_mode_turn_off"), { daemon.setOffline(false) }) : nil
                ) { tracks in
                    topSongs(tracks)
                }
                discography
                ArtistAboutView(key: key, name: artist?.name ?? name)
                PluginPanels(place: .artist, target: .artistKey(key))
            }
            .padding(.top, 30)
        }
        .padding(.bottom, 24)
        .onGeometryChange(for: Bool.self) { $0.size.width >= 1000 } action: { wide = $0 }
    }

    @ViewBuilder
    private var discography: some View {
        if let albums, !albums.isEmpty {
            if albumList {
                VStack(alignment: .leading, spacing: 10) {
                    SectionHeader(title: fluent("albums")) { albumOptions }
                        .padding(.horizontal, 28)
                    VStack(spacing: 2) {
                        ForEach(albums, id: \.id) { AlbumListRow(album: $0) }
                    }
                    .padding(.horizontal, 18)
                }
            } else {
                Shelf(title: fluent("albums"), accessory: AnyView(albumOptions)) {
                    ForEach(albums, id: \.id) { album in
                        Tile(
                            title: album.title,
                            subtitle: album.year > 0 ? String(album.year) : "",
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
        } else if tracks != nil {
            // The section waits for the songs, so a page that is still loading shows one spinner.
            VStack(alignment: .leading, spacing: 10) {
                SectionHeader(title: fluent("albums"))
                    .padding(.horizontal, 28)
                if let albumsError {
                    ContentUnavailableView {
                        Label(fluent("library_read_failed"), systemImage: "exclamationmark.triangle")
                    } description: {
                        Text(albumsError).textSelection(.enabled)
                    } actions: {
                        Button(Strings.label("retry_now", "Retry Now")) { Task { await readAlbums() } }
                    }
                } else if albums == nil {
                    ProgressView().frame(maxWidth: .infinity)
                } else {
                    ContentUnavailableView(fluent("mac_no_albums"), systemImage: "opticaldisc")
                }
            }
        }
    }

    private func load() async {
        guard let api = daemon.api else { return }
        do {
            artist = try await api.getArtist(.with { $0.key = key }).info
            missing = false
            failure = nil
        } catch {
            guard !Task.isCancelled else { return }
            if (error as? RPCError)?.code == .notFound {
                missing = true
            } else if artist == nil {
                failure = Daemon.describe(error)
            }
            return
        }
        async let discography: Void = readAlbums()
        do {
            let loaded = try await readAll { page in
                let answer = try await api.getArtistTracks(.with {
                    $0.key = key
                    $0.page = page
                })
                return (answer.items, answer.total)
            }
            tracks = daemon.playable(loaded)
            error = nil
        } catch {
            if tracks == nil, !Task.isCancelled { self.error = Daemon.describe(error) }
        }
        await discography
    }

    private func readAlbums() async {
        guard let api = daemon.api else { return }
        let order = Kopuz_V1_AlbumOrder.with {
            $0.field = albumSort.albumField
            $0.descending = albumsDescending
        }
        do {
            let read = try await api.getAlbums(.with {
                $0.query.artistKey = key
                $0.query.sort = [order]
                $0.page.limit = 200
            }).albums
            if Task.isCancelled { return }
            albums = read
            albumsError = nil
        } catch {
            if albums == nil, !Task.isCancelled { albumsError = Daemon.describe(error) }
        }
    }

    /// The first few songs, in two columns read top to bottom on a wide window, or all of them.
    private func topSongs(_ tracks: [Track]) -> some View {
        let columns = wide && tracks.count > 4 ? 2 : 1
        let limit = songLimit
        let shown = allSongs ? tracks : Array(tracks.prefix(limit))
        let perColumn = Int((Double(shown.count) / Double(columns)).rounded(.up))
        return VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                SectionHeading(title: fluent("mac_top_songs"))
                Spacer()
                if allSongs || tracks.count <= limit { songSortMenu }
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
                    let slice = Array(shown.dropFirst(start).prefix(perColumn))
                    TrackRows(tracks: slice, offset: start, showsAlbum: columns == 1, deletable: true) {
                        Playback.shared.play(row: start + $0, of: tracks, from: .artist(key))
                    }
                    .frame(maxWidth: .infinity, alignment: .top)
                }
            }
            .padding(.horizontal, 18)
        }
    }

    /// Sorts the whole list only, so the top few songs stay the daemon's own pick.
    private var songSortMenu: some View {
        Menu(Strings.label("sort_by", "Sort By"), systemImage: "arrow.up.arrow.down") {
            Picker(Strings.label("sort_by", "Sort By"), selection: $songSort) {
                Text(fluent("mac_unsorted")).tag(SongField?.none)
                ForEach([SongField.title, .artist, .album, .duration], id: \.self) { Text($0.displayName).tag(Optional($0)) }
            }
            if songSort != nil {
                Picker(fluent("mac_order"), selection: $songsDescending) {
                    Text(fluent("sort_ascending")).tag(false)
                    Text(fluent("sort_descending")).tag(true)
                }
            }
        }
        .labelStyle(.iconOnly)
        .fixedSize()
        .help(Strings.label("sort_by", "Sort By"))
    }

    /// Only the orders some album has data for.
    private var albumOptions: some View {
        let albums = albums ?? []
        var fields: [ArtistAlbumOrder] = [.title]
        // The chosen order keeps its entry so the picker always has a tag for it.
        if albumSort == .year || albums.contains(where: { $0.year > 0 }) { fields.append(.year) }
        if albumSort == .genre || albums.contains(where: { !$0.genre.trimmingCharacters(in: .whitespaces).isEmpty }) { fields.append(.genre) }
        let offered = fields
        return Menu(fluent("view"), systemImage: "slider.horizontal.3") {
            Picker(Strings.label("sort_by", "Sort By"), selection: $albumSort) {
                ForEach(offered, id: \.self) { Text($0.displayName).tag($0) }
            }
            Picker(fluent("mac_order"), selection: $albumsDescending) {
                Text(fluent("sort_ascending")).tag(false)
                Text(fluent("sort_descending")).tag(true)
            }
            Divider()
            Picker(fluent("view"), selection: $albumList) {
                Text(fluent("mac_grid")).tag(false)
                Text(fluent("layout_list")).tag(true)
            }
        }
        .labelStyle(.iconOnly)
        .fixedSize()
        .help(fluent("mac_view_options"))
    }

    private var facts: String {
        guard let artist else { return "" }
        var parts: [String] = []
        if artist.albumCount > 0 { parts.append(counted(artist.albumCount, .album)) }
        parts.append(counted(tracks?.count ?? Int(artist.trackCount), .song))
        if let tracks {
            let total = tracks.reduce(UInt64(0)) { $0 + $1.durationMs }
            if total > 0 { parts.append(totalDuration(ms: total)) }
        }
        return parts.joined(separator: " · ")
    }
}

enum ArtistAlbumOrder: String {
    case title, year, genre

    var displayName: String {
        switch self {
        case .title: fluent("sort_field_title")
        case .year: fluent("sort_field_year")
        case .genre: fluent("sort_field_genre")
        }
    }

    var albumField: Kopuz_V1_AlbumOrderField {
        switch self {
        case .title: .title
        case .year: .year
        case .genre: .genre
        }
    }
}

/// `tracks` by one of the song columns; an album keeps its own disc and track order inside it.
func sortedSongs(_ tracks: [Track], by field: SongField, descending: Bool) -> [Track] {
    func ascending(_ a: Track, _ b: Track) -> ComparisonResult {
        switch field {
        case .artist: a.artist.localizedStandardCompare(b.artist)
        case .album: a.album.localizedStandardCompare(b.album)
        case .duration: a.durationMs == b.durationMs ? .orderedSame : a.durationMs < b.durationMs ? .orderedAscending : .orderedDescending
        default: a.title.localizedStandardCompare(b.title)
        }
    }
    return tracks.sorted { a, b in
        let order = ascending(a, b)
        if order != .orderedSame { return order == (descending ? .orderedDescending : .orderedAscending) }
        guard field == .album else { return false }
        let left = (a.hasDiscNumber ? a.discNumber : 0, a.hasTrackNumber ? a.trackNumber : 0)
        let right = (b.hasDiscNumber ? b.discNumber : 0, b.hasTrackNumber ? b.trackNumber : 0)
        if left != right { return left < right }
        return a.title.localizedStandardCompare(b.title) == .orderedAscending
    }
}

/// An album as one row: cover, title, year and genre, for the artist page's list view.
private struct AlbumListRow: View {
    let album: Album
    @State private var hovering = false
    @Environment(\.themeColors) private var colors

    var body: some View {
        Button {
            Shell.shared.open(.album(id: album.id, title: album.title))
        } label: {
            HStack(spacing: 12) {
                Artwork(ref: album.hasArtwork ? album.artwork : nil, symbol: "square.stack")
                    .cover(40, radius: 5)
                Text(album.title).lineLimit(1)
                Spacer(minLength: 12)
                Text(album.genre).foregroundStyle(.secondary).lineLimit(1)
                Text(album.year > 0 ? String(album.year) : "")
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
                    .frame(minWidth: 40, alignment: .trailing)
            }
            .padding(6)
            .background {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(hovering ? colors["raised"].map(AnyShapeStyle.init) ?? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear))
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .overlay(alignment: .leading) {
            if hovering {
                Button(fluent("play"), systemImage: "play.fill") { Playback.shared.play(.album(album.id)) }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.plain)
                    .foregroundStyle(.white)
                    .frame(width: 40, height: 40)
                    .background(.black.opacity(0.35), in: .rect(cornerRadius: 5))
                    .padding(.leading, 6)
            }
        }
        .scrollQuietHover($hovering)
        .pictureMenu(album.hasArtwork ? album.artwork : nil, name: "\(album.artist) - \(album.title)") {
            AlbumMenu(id: album.id, title: album.title)
        }
    }
}

struct PlaylistPage: View {
    let id: String
    var daemon: Daemon = .shared
    @State private var tracks: [Track]?
    /// Where each shown song sits in the playlist, which differs from its row when a key in the
    /// playlist no longer resolves to a song.
    @State private var positions: [Int] = []
    @State private var error: String?
    @State private var narrow = false

    private var playlist: Playlist? { daemon.playlists.first { $0.id == id } }
    private var editable: Bool { daemon.capabilities.playlists != .none }

    private func remove(at rows: IndexSet) {
        guard let playlist, let tracks, rows.allSatisfy({ row in
            positions.indices.contains(row) && playlist.trackKeys.indices.contains(positions[row])
                && tracks.indices.contains(row) && playlist.trackKeys[positions[row]] == tracks[row].key
        }) else { return }
        let indexes = rows.map { positions[$0] }
        Task { await daemon.removeRows(indexes, from: playlist) }
    }

    private var reorder: ((Int, Int) -> Void)? {
        daemon.capabilities.playlists == .reorder ? { move(from: $0, to: $1) } : nil
    }

    private func move(from row: Int, to target: Int) {
        guard positions.indices.contains(row), positions.indices.contains(target) else { return }
        let from = positions[row], to = positions[target]
        Task {
            _ = await daemon.perform { [id] in try await $0.reorderPlaylist(.with {
                $0.id = id
                $0.from = UInt32(from)
                $0.to = UInt32(to)
            }) }
            await daemon.loadPlaylists()
        }
    }

    private func refresh() async {
        _ = await daemon.perform { [id] in try await $0.refreshPlaylist(.with { $0.id = id }) }
    }

    var body: some View {
        Group {
            if let playlist {
                page(playlist)
            } else {
                PlaylistCatalogGap(missing: fluent("playlist_not_found"), symbol: "music.note.list")
            }
        }
        .navigationTitle(playlist?.name ?? "")
        .task(id: daemon.capabilities.sync ? id : nil) {
            guard daemon.capabilities.sync else { return }
            await refresh()
        }
    }

    /// Listed keys that resolve to no song can be a server playlist the library has not caught
    /// up with, so a syncing source offers to ask for it again.
    private func refreshAction(_ playlist: Playlist) -> (title: String, perform: () -> Void)? {
        guard !playlist.trackKeys.isEmpty, daemon.capabilities.sync else { return nil }
        return (fluent("refresh"), { Task { await refresh(); await daemon.loadPlaylists() } })
    }

    private func page(_ playlist: Playlist) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                DetailHeader(
                    title: playlist.name,
                    artwork: playlist.hasArtwork ? playlist.artwork : nil,
                    mosaic: distinctCovers(tracks ?? []),
                    symbol: "music.note.list",
                    facts: tracks.map(songsAndLength) ?? "",
                    coverMenu: AnyView(PlaylistActions(playlist: playlist, tracks: tracks)),
                    pictureName: playlist.name,
                    onCover: editable ? { ArtworkActions.choose(for: .with { $0.playlist = playlist.id }) } : nil
                ) {
                    EmptyView()
                } actions: {
                    HStack(spacing: 10) {
                        PlayButtons(target: .playlist(id)) {
                            Playback.shared.play(.playlist(id))
                        } shuffle: {
                            Playback.shared.play(.playlist(id), shuffle: true)
                        }
                        .disabled(tracks?.isEmpty ?? true)
                        SelectAllSongs()
                        MoreActionsMenu {
                            PlaylistActions(playlist: playlist, tracks: tracks, playback: false)
                        }
                    }
                }
                Loadable(
                    value: tracks,
                    error: error,
                    isEmpty: \.isEmpty,
                    empty: playlist.trackKeys.isEmpty
                        ? (fluent("playlist_empty"), "music.note.list")
                        : (fluent("playlist_tracks_unavailable"), "music.note.list"),
                    emptyDescription: playlist.trackKeys.isEmpty
                        ? (editable ? fluent("playlist_empty_detail") : fluent("mac_songs_added_to_this_playlist_appear_here"))
                        : fluent("playlist_tracks_unavailable_detail"),
                    emptyAction: refreshAction(playlist)
                ) { tracks in
                    VStack(spacing: 0) {
                        if !narrow { TrackColumnHeader(numbered: !Preferences.shared.window.showRowImages) }
                        TrackRows(
                            tracks: tracks,
                            playlistID: id,
                            showsAlbum: !narrow,
                            remove: editable ? { remove(at: $0) } : nil,
                            move: reorder,
                            deletable: true
                        ) {
                            Playback.shared.play(row: $0, of: tracks, from: .playlist(id))
                        }
                    }
                    .padding(.horizontal, 18)
                }
                .padding(.top, 26)
            }
            .padding(.bottom, 24)
        }
        .onGeometryChange(for: Bool.self) { $0.size.width < 520 } action: { narrow = $0 }
        .trackSelection(tracks, remove: editable ? { remove(at: $0) } : nil, move: reorder) { index in
            if let tracks { Playback.shared.play(row: index, of: tracks, from: .playlist(id)) }
        }
        .retryableLoad(id: playlist) {
            do {
                guard let api = daemon.api else { return }
                let resolved = try await api.getTracksByKeys(.with { $0.keys = playlist.trackKeys }).items
                guard !Task.isCancelled else { return }
                let byKey = Dictionary(resolved.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
                let found = playlist.trackKeys.enumerated().compactMap { position, key in
                    byKey[key].map { (position, $0) }
                }
                positions = found.map(\.0)
                tracks = found.map(\.1)
                error = nil
            } catch {
                if tracks == nil, !Daemon.cancelled(error) { self.error = Daemon.describe(error) }
            }
        }
    }
}

/// A playlist or folder page whose subject is not in the catalog: still loading, the catalog
/// could not be read, or it was read and the subject is gone.
struct PlaylistCatalogGap: View {
    private var daemon: Daemon { .shared }
    let missing: String
    let symbol: String
    var action: (title: String, perform: () -> Void)?

    var body: some View {
        Group {
            if let failure = daemon.playlistsFailure, !daemon.playlistsLoaded {
                ContentUnavailableView {
                    Label(fluent("library_read_failed"), systemImage: "exclamationmark.triangle")
                } description: {
                    Text(failure).textSelection(.enabled)
                } actions: {
                    Button(Strings.label("retry_now", "Retry Now")) { Task { await daemon.loadPlaylists() } }
                }
            } else if daemon.playlistsLoaded {
                ContentUnavailableView {
                    Label(missing, systemImage: symbol)
                } actions: {
                    if let action { Button(action.title, action: action.perform) }
                }
            } else {
                ProgressView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// The labels over a playlist's rows, lined up with `TrackRow`'s columns.
struct TrackColumnHeader: View {
    var numbered = false

    var body: some View {
        HStack(spacing: 12) {
            Text(numbered ? "#" : "").frame(width: TrackRow.leadingWidth)
            Text(fluent("title")).frame(maxWidth: .infinity, alignment: .leading)
            Text(fluent("album")).frame(maxWidth: .infinity, alignment: .leading)
            Image(systemName: "clock")
                .accessibilityLabel(fluent("duration"))
                .help(fluent("duration"))
                .frame(minWidth: 22 + 12 + 40, alignment: .trailing)
            Color.clear.frame(width: 22, height: 1)
        }
        .font(.caption.weight(.medium))
        .foregroundStyle(.secondary)
        .padding(.horizontal, 10)
        .padding(.bottom, 6)
        .overlay(alignment: .bottom) { Divider() }
        .accessibilityElement(children: .contain)
    }
}

/// Play, rename and delete for a playlist, in its page's action row and the sidebar's context menu.
struct PlaylistActions: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let playlist: Playlist
    /// The playlist's songs, when its page has them loaded; a tile or the sidebar leaves them out.
    var tracks: [Track]?
    /// Off where Play and Shuffle already sit beside the menu as buttons.
    var playback = true

    var body: some View {
        let capabilities = daemon.capabilities
        let empty = playlist.trackKeys.isEmpty
        let editable = capabilities.playlists != .none
        let holder = daemon.folders.first { $0.playlistIds.contains(playlist.id) }
        if playback {
            Button(fluent("play"), systemImage: "play") { Playback.shared.play(.playlist(playlist.id)) }
                .disabled(empty)
            Button(fluent("shuffle"), systemImage: "shuffle") { Playback.shared.play(.playlist(playlist.id), shuffle: true) }
                .disabled(empty)
        }
        Button(fluent("add_to_queue"), systemImage: "text.line.last.and.arrowtriangle.forward") {
            Task { daemon.enqueue(await songs(), next: false) }
        }
        .disabled(empty)
        if capabilities.playlistRadio {
            Button(fluent("mac_start_station"), systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(playlist.id)) }
        }
        PinItem(pin: .init(kind: .playlist, id: playlist.id, name: playlist.name))
        if editable {
            ArtworkActions(target: .with { $0.playlist = playlist.id }, removable: playlist.hasArtwork)
        }
        if let tracks, capabilities.downloads, !tracks.isEmpty {
            Divider()
            DownloadItems(tracks: tracks, title: fluent("mac_download_playlist"))
        }
        if capabilities.folders || holder != nil || !empty || editable {
            Divider()
        }
        if capabilities.folders {
            Menu(fluent("move_to_folder"), systemImage: "folder") {
                ForEach(daemon.folders, id: \.id) { folder in
                    Toggle(folder.name, isOn: .init(
                        get: { folder.id == holder?.id },
                        set: { _ in if folder.id != holder?.id { move(to: folder.id) } }
                    ))
                }
                if !daemon.folders.isEmpty { Divider() }
                Button(fluent("new_folder") + "…", systemImage: "folder.badge.plus") { daemon.newFolder(moving: playlist) }
            }
        }
        if holder != nil {
            Button(fluent("remove_from_folder"), systemImage: "folder.badge.minus") { move(to: nil) }
        }
        if !empty {
            Button(fluent("export_m3u") + "…", systemImage: "square.and.arrow.up") { exportM3U() }
        }
        if editable {
            Button(fluent("rename_playlist") + "…", systemImage: "pencil") { shell.prompt = .rename(playlist) }
            Divider()
            Button(fluent("delete_playlist") + "…", systemImage: "trash", role: .destructive) {
                confirmDelete()
            }
        }
    }

    func confirmDelete() {
        let alert = NSAlert()
        alert.messageText = fluent("mac_delete_named_arg1_question", ["v1": playlist.name])
        alert.informativeText = fluent("mac_the_songs_stay_in_your_library")
        alert.addButton(withTitle: fluent("delete"))
        alert.addButton(withTitle: fluent("cancel"))
        alert.buttons.first?.hasDestructiveAction = true
        Task {
            guard await alert.confirmed() else { return }
            if shell.section == .playlist(playlist.id) { shell.section = .playlists }
            daemon.delete(playlist)
        }
    }

    func songs() async -> [Track] {
        if let tracks { return tracks }
        let keys = playlist.trackKeys
        guard let found = await daemon.perform({ try await $0.getTracksByKeys(.with { $0.keys = keys }) }) else { return [] }
        let byKey = Dictionary(found.items.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        return keys.compactMap { byKey[$0] }
    }

    /// Into `folder`, or out of every folder when it is nil.
    func move(to folder: String?) {
        let id = playlist.id
        Task {
            _ = await daemon.perform { try await $0.movePlaylist(.with {
                $0.playlistID = id
                if let folder { $0.folderID = folder }
            }) }
            await daemon.loadPlaylists()
        }
    }

    /// An `.m3u8` of the playlist: a local song by its path, any other as a comment with its key.
    func exportM3U() {
        let panel = NSSavePanel()
        let unsafe = CharacterSet(charactersIn: "/\\:*?\"<>|")
        let cleaned = playlist.name.unicodeScalars.map { unsafe.contains($0) ? "_" : String($0) }.joined()
            .trimmingCharacters(in: .whitespaces)
        panel.nameFieldStringValue = (cleaned.isEmpty ? "playlist" : cleaned) + ".m3u8"
        panel.directoryURL = FileManager.default.homeDirectoryForCurrentUser
        guard panel.runModal() == .OK, let url = panel.url else { return }
        writeM3U(to: url)
    }

    private func writeM3U(to url: URL) {
        let keys = playlist.trackKeys
        Task {
            guard let answer = await daemon.perform({ try await $0.getTracksByKeys(.with { $0.keys = keys }) }) else { return }
            var text = "#EXTM3U\n"
            for track in answer.items {
                let seconds = track.hasDurationMs ? Int64(track.durationMs / 1000) : -1
                text += "#EXTINF:\(seconds),\(track.artist) - \(track.title)\n"
                text += track.key.hasPrefix("/") ? track.key : "# \(track.key)"
                text += "\n"
            }
            do {
                try text.write(to: url, atomically: true, encoding: .utf8)
                daemon.raise(Notice(level: .info, text: fluent("mac_saved_arg1_to_the_playlist_file", ["v1": counted(answer.items.count, .song)])))
            } catch {
                daemon.raise(Notice(level: .error, text: error.localizedDescription))
            }
        }
    }
}

extension Daemon {
    func newFolder(moving playlist: Playlist? = nil) {
        let alert = NSAlert()
        alert.messageText = fluent("new_folder")
        if let playlist { alert.informativeText = fluent("mac_named_arg1_moves_into_it", ["v1": playlist.name]) }
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 240, height: 24))
        field.placeholderString = fluent("mac_folder_name")
        alert.accessoryView = field
        alert.addButton(withTitle: fluent("create"))
        alert.addButton(withTitle: fluent("cancel"))
        alert.window.initialFirstResponder = field
        Task {
            guard await alert.confirmed() else { return }
            let name = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !name.isEmpty else { return }
            guard let folder = await perform({ try await $0.createPlaylistFolder(.with { $0.name = name }) }) else { return }
            if let playlist {
                _ = await perform { try await $0.movePlaylist(.with {
                    $0.playlistID = playlist.id
                    $0.folderID = folder.id
                }) }
            }
            await loadPlaylists()
        }
    }
}

extension Daemon {
    func removeRows(_ indexes: [Int], from playlist: Playlist) async {
        let id = playlist.id
        guard !indexes.isEmpty, indexes.allSatisfy({ playlist.trackKeys.indices.contains($0) }) else { return }
        let removed = indexes.map { playlist.trackKeys[$0] }
        let canReorder = capabilities.playlists == .reorder
        for index in indexes.reversed() {
            guard await perform({ try await $0.removePlaylistTrack(.with {
                $0.id = id
                $0.index = UInt32(index)
            }) }) != nil else {
                await loadPlaylists()
                return
            }
        }
        await loadPlaylists()
        let remaining = playlists.first { $0.id == id }?.trackKeys
        let removedText = indexes.count == 1 ? fluent("track_removed_from_playlist")
            : fluent("tracks_removed_from_playlist", ["count": "\(indexes.count)"])
        raise(.init(level: .info, text: removedText) { [weak self] in
            guard let self else { return }
            Task {
                guard let current = self.playlists.first(where: { $0.id == id }) else { return }
                guard await self.perform({ try await $0.addPlaylistTracks(.with {
                    $0.id = id
                    $0.keys = removed
                }) }) != nil else { return }
                await self.loadPlaylists()
                // A server can deduplicate additions or change the order independently.
                guard canReorder, current.trackKeys == remaining,
                      self.playlists.first(where: { $0.id == id })?.trackKeys == current.trackKeys + removed else { return }
                for (offset, index) in indexes.enumerated() {
                    let from = current.trackKeys.count + offset
                    if from == index { continue }
                    guard await self.perform({ try await $0.reorderPlaylist(.with {
                        $0.id = id
                        $0.from = UInt32(from)
                        $0.to = UInt32(index)
                    }) }) != nil else { break }
                }
                await self.loadPlaylists()
            }
        })
    }
}

/// A row of an editable playlist takes a dragged row of the same playlist above or below itself,
/// whichever half the pointer is over, and shows the line where it would land.
struct PlaylistDrop: ViewModifier {
    let id: String?
    let index: Int
    let move: ((Int, Int) -> Void)?
    @State private var targeted: Edge?

    /// The move a drop makes: from the dragged row to the slot before `insertion`, nil if it stays put.
    static func move(from: Int, insertion: Int) -> (Int, Int)? {
        let to = insertion > from ? insertion - 1 : insertion
        return from == to ? nil : (from, to)
    }

    @ViewBuilder func body(content: Content) -> some View {
        if let id, let move {
            content
                .background {
                    VStack(spacing: 0) {
                        half(.top, id: id, move: move)
                        half(.bottom, id: id, move: move)
                    }
                }
                .overlay(alignment: targeted == .bottom ? .bottom : .top) {
                    if targeted != nil { Rectangle().fill(.tint).frame(height: 2) }
                }
        } else {
            content
        }
    }

    private func half(_ edge: Edge, id: String, move: @escaping (Int, Int) -> Void) -> some View {
        Color.clear.contentShape(.rect)
            .dropDestination(for: SongDragPayload.self) { items, _ in
                guard let item = items.first, item.playlistID == id, let from = item.row,
                      item.keys.count == 1 else { return false }
                if let (from, to) = Self.move(from: from, insertion: index + (edge == .bottom ? 1 : 0)) { move(from, to) }
                return true
            } isTargeted: { over in
                if over { targeted = edge } else if targeted == edge { targeted = nil }
            }
    }
}
