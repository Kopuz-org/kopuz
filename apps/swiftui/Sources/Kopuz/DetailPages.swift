import AppKit
import CoreImage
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
/// Pre-rendered once off the main thread into a tiny bitmap with its blur, color lift and fade-out
/// baked in, so scrolling never runs live blur or mask passes over a full-width header.
private struct HeaderWash: View {
    let artwork: Kopuz_V1_ArtworkRef?
    var mosaic: [Kopuz_V1_ArtworkRef] = []
    var symbol = "square.stack"
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @State private var wash: NSImage?

    private struct Key: Hashable {
        let refs: [Kopuz_V1_ArtworkRef]
        let light: Bool
    }

    private var refs: [Kopuz_V1_ArtworkRef] {
        if let artwork { return [artwork] }
        if mosaic.count >= 4 { return Array(mosaic.prefix(4)) }
        if let first = mosaic.first { return [first] }
        return []
    }

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    var body: some View {
        let light = scheme == .light
        let key = Key(refs: refs, light: light)
        let shown = wash ?? Self.cached(for: key)
        Group {
            if let shown {
                Image(nsImage: shown)
                    .resizable()
                    .interpolation(.high)
                    .opacity(light ? 0.36 : 0.42)
                    .transition(.opacity)
            }
        }
        .frame(height: 440 + Self.rise)
        .frame(maxWidth: .infinity)
        .extendedBehindChrome()
        .offset(y: -Self.rise)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
        .task(id: key) {
            if let hit = Self.cached(for: key) {
                wash = hit
                return
            }
            guard !key.refs.isEmpty else {
                wash = nil
                return
            }
            var images: [NSImage] = []
            for ref in key.refs {
                if let img = await ArtworkStore.shared.image(for: ref, hq: false, pixels: 64, scale: 1, api: Daemon.shared.api) {
                    images.append(img)
                }
                if Task.isCancelled { return }
            }
            guard !images.isEmpty else { return }
            let cgImages = images.compactMap { $0.cgImage(forProposedRect: nil, context: nil, hints: nil) }
            guard !cgImages.isEmpty else { return }
            let rendered = await Task.detached(priority: .userInitiated) {
                Self.render(cgImages, light: key.light)
            }.value
            guard !Task.isCancelled, let rendered else { return }
            let result = NSImage(cgImage: rendered, size: NSSize(width: rendered.width, height: rendered.height))
            Self.store(result, for: key)
            withAnimation(reduceMotion ? nil : .easeOut(duration: 0.3)) {
                wash = result
            }
        }
    }

    static let rise: CGFloat = 140

    @MainActor private static let cache: NSCache<NSString, NSImage> = {
        let cache = NSCache<NSString, NSImage>()
        cache.countLimit = 64
        return cache
    }()

    @MainActor private static func cacheKey(_ key: Key) -> NSString {
        let parts = key.refs.map { "\($0.target.entity.debugDescription)|\($0.version)" }.joined(separator: ",")
        return "\(key.light ? "L" : "D")|\(parts)" as NSString
    }

    @MainActor private static func cached(for key: Key) -> NSImage? {
        guard !key.refs.isEmpty else { return nil }
        return cache.object(forKey: cacheKey(key))
    }

    @MainActor private static func store(_ image: NSImage, for key: Key) {
        cache.setObject(image, forKey: cacheKey(key))
    }

    private nonisolated static let ciContext = CIContext(options: [.useSoftwareRenderer: false])

    private nonisolated static let fadeMask: CGImage? = {
        let height = 96
        guard let space = CGColorSpace(name: CGColorSpace.genericGrayGamma2_2),
              let ctx = CGContext(data: nil, width: 1, height: height, bitsPerComponent: 8, bytesPerRow: 1,
                                  space: space, bitmapInfo: CGImageAlphaInfo.none.rawValue),
              let gradient = CGGradient(
                  colorsSpace: space,
                  colors: [CGColor(gray: 1, alpha: 1), CGColor(gray: 0.7, alpha: 1), CGColor(gray: 0, alpha: 1)] as CFArray,
                  locations: [0, 0.45, 1]
              )
        else { return nil }
        ctx.drawLinearGradient(gradient, start: CGPoint(x: 0, y: CGFloat(height)), end: .zero, options: [])
        return ctx.makeImage()
    }()

    private nonisolated static func render(_ sources: [CGImage], light: Bool) -> CGImage? {
        let size = 96
        let rect = CGRect(x: 0, y: 0, width: size, height: size)
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let base = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                                   space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        base.interpolationQuality = .high
        if sources.count >= 4 {
            let half = CGFloat(size) / 2
            base.draw(sources[0], in: CGRect(x: 0, y: half, width: half, height: half))
            base.draw(sources[1], in: CGRect(x: half, y: half, width: half, height: half))
            base.draw(sources[2], in: CGRect(x: 0, y: 0, width: half, height: half))
            base.draw(sources[3], in: CGRect(x: half, y: 0, width: half, height: half))
        } else if let first = sources.first {
            base.draw(first, in: rect)
        }
        guard let raw = base.makeImage() else { return nil }
        var ci = CIImage(cgImage: raw).clampedToExtent()
        if let blur = CIFilter(name: "CIGaussianBlur") {
            blur.setValue(ci, forKey: kCIInputImageKey)
            blur.setValue(16.0, forKey: kCIInputRadiusKey)
            if let out = blur.outputImage { ci = out }
        }
        ci = ci.cropped(to: rect)
        if let controls = CIFilter(name: "CIColorControls") {
            controls.setValue(ci, forKey: kCIInputImageKey)
            controls.setValue(light ? 1.5 : 1.15, forKey: kCIInputSaturationKey)
            controls.setValue(light ? 0.12 : -0.20, forKey: kCIInputBrightnessKey)
            if let out = controls.outputImage { ci = out.cropped(to: rect) }
        }
        guard let blurred = ciContext.createCGImage(ci, from: rect),
              let out = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        if let mask = fadeMask {
            out.clip(to: rect, mask: mask)
        }
        out.draw(blurred, in: rect)
        return out.makeImage()
    }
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
    @ViewBuilder var byline: Byline
    @ViewBuilder var actions: Actions
    @State private var width: CGFloat = 440

    var body: some View {
        let size = headerCoverSize(width)
        let titleSize: CGFloat = size >= 230 ? 30 : 25
        HStack(alignment: .bottom, spacing: size >= 230 ? 30 : 22) {
            HeaderCover(artwork: artwork, mosaic: mosaic, symbol: symbol, hq: true)
                .cover(size, radius: 10)
                .background {
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(.background)
                        .shadow(color: .black.opacity(0.18), radius: 22, y: 10)
                }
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
        .frame(minWidth: 0, maxWidth: .infinity)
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
    @State private var width: CGFloat = 440

    var body: some View {
        let size = headerCoverSize(width) * 0.85
        HStack(alignment: .center, spacing: size >= 200 ? 34 : 24) {
            Artwork(ref: artwork, symbol: "music.microphone", hq: true)
                .cover(size, radius: size / 2)
                .background {
                    Circle()
                        .fill(.background)
                        .shadow(color: .black.opacity(0.18), radius: 22, y: 10)
                }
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
        .frame(minWidth: 0, maxWidth: .infinity)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        .background(alignment: .top) {
            HeaderWash(artwork: artwork, symbol: "music.microphone")
        }
    }
}

/// A section title in the shelf style, with a See All link when it opens more.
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
        SectionHeader(title: title, seeAll: more)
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

    @State private var catalog = false

    var body: some View {
        Group {
            if catalog {
                CatalogDetailPage(kind: .album, id: id, title: title)
            } else {
                libraryAlbum
            }
        }
        .onChange(of: daemon.network.offlineMode) {
            if daemon.network.offlineMode != .off { catalog = false }
        }
    }

    private var libraryAlbum: some View {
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
                    HStack(spacing: ActionButtonStyle.spacing) {
                        PlayButtons(target: .album(id)) {
                            Playback.shared.play(.album(id))
                        } shuffle: {
                            Playback.shared.play(.album(id), shuffle: true)
                        }
                        MoreActionsMenu { AlbumMenu(id: id, title: album?.title ?? title, tracks: tracks, playback: false) }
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
        .navigationTitle(album?.title ?? title)
        .task(id: "\(id)-\(daemon.generation(.tracks))-\(daemon.generation(.albums))") {
            guard let api = daemon.api else { return }
            do {
                let answer = try await api.getAlbum(.with { $0.id = id })
                guard !Task.isCancelled else { return }
                if daemon.network.offlineMode == .off, !answer.hasAlbum || daemon.capabilities.albums == .remote {
                    catalog = true
                    return
                }
                let loaded = try await readAll { page in
                    let answer = try await api.getAlbumTracks(.with {
                        $0.id = id
                        $0.page = page
                    })
                    return (answer.items, answer.total)
                }
                guard !Task.isCancelled else { return }
                album = answer.hasAlbum ? answer.album : nil
                tracks = loaded
                error = nil
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error), tracks == nil {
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
                Text("Disc \(group.disc)")
                    .font(.headline)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 28)
                    .padding(.top, group.disc == groups.first?.disc ? 0 : 18)
                    .padding(.bottom, 4)
                TrackRows(tracks: group.indices.map { tracks[$0] }, numbered: true, showsAlbum: false, separators: true, deletable: deletable) {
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
    @State private var albums: [Album] = []
    @State private var tracks: [Track]?
    @State private var error: String?
    @State private var allSongs = false
    @State private var width: CGFloat = 900
    @State private var remote: Kopuz_V1_CatalogDetail?
    /// The library files no such artist, as with one a station played, so the source's page stands in.
    @State private var catalog = false

    var body: some View {
        if catalog {
            CatalogDetailPage(kind: .artist, id: key, title: name)
        } else {
            libraryArtist
        }
    }

    private var libraryArtist: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                ArtistHeader(
                    name: artist?.name ?? name,
                    artwork: artist?.hasArtwork == true ? artist?.artwork : nil,
                    facts: facts
                ) {
                    HStack(spacing: ActionButtonStyle.spacing) {
                        PlayButtons(target: .artist(key)) {
                            Playback.shared.play(.artist(key))
                        } shuffle: {
                            Playback.shared.play(.artist(key), shuffle: true)
                        }
                        if let remote, CatalogMarks.shared.offers(.follow, remote.actions) {
                            CatalogMarkButton(mark: .follow, actions: remote.actions)
                        }
                        MoreActionsMenu { ArtistMenu(key: key, name: artist?.name ?? name, tracks: tracks, remote: remote, playback: false) }
                    }
                }
                VStack(alignment: .leading, spacing: 34) {
                    Loadable(value: tracks, error: error, isEmpty: \.isEmpty) { tracks in
                        topSongs(tracks)
                    }
                    if !albums.isEmpty {
                        Shelf(title: LocalizedStringKey(fluent("albums"))) {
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
                    ArtistAboutView(key: key, name: artist?.name ?? name)
                    PluginPanels(place: .artist, target: .artistKey(key))
                }
                .padding(.top, 30)
            }
            .padding(.bottom, 24)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
        }
        .navigationTitle(artist?.name ?? name)
        .task(id: "\(key)-\(daemon.activeSource?.id ?? "")") {
            // The source's own profile of the artist carries its subscribe ref, mix and page.
            remote = nil
            let capabilities = daemon.capabilities
            guard capabilities.follow || capabilities.artists == .remote, let api = daemon.api else { return }
            remote = try? await api.getCatalogDetail(.with {
                $0.kind = .artist
                $0.id = key
            })
        }
        .task(id: "\(key)-\(daemon.generation(.tracks))-\(daemon.generation(.artists))") {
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
                let loadedArtist = try await detail.info
                let loadedAlbums = (try? await discography.albums) ?? []
                guard !Task.isCancelled else { return }
                artist = loadedArtist
                albums = loadedAlbums
                tracks = loaded
                error = nil
            } catch {
                if !Task.isCancelled, daemon.capabilities.artists == .remote, (error as? RPCError)?.code == .notFound {
                    catalog = true
                    return
                }
                if !Task.isCancelled, !Daemon.cancelled(error), tracks == nil {
                    self.error = Daemon.describe(error)
                }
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
                    let slice = Array(shown.dropFirst(start).prefix(perColumn))
                    TrackRows(tracks: slice, showsAlbum: columns == 1 && width >= 620, deletable: true) {
                        Playback.shared.play(row: start + $0, of: tracks, from: .artist(key))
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
    /// The source is being asked for the playlist's songs, so an empty one may just not have them yet.
    @State private var refreshing = false

    private var playlist: Playlist? { daemon.playlists.first { $0.id == id } }
    private var editable: Bool { daemon.capabilities.playlists != .none }

    private func remove(at row: Int) {
        guard positions.indices.contains(row) else { return }
        let index = positions[row]
        Task {
            _ = await daemon.perform { [id] in try await $0.removePlaylistTrack(.with {
                $0.id = id
                $0.index = UInt32(index)
            }) }
            await daemon.loadPlaylists()
        }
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
                    HStack(spacing: ActionButtonStyle.spacing) {
                        PlayButtons(target: .playlist(id)) {
                            Playback.shared.play(.playlist(id))
                        } shuffle: {
                            Playback.shared.play(.playlist(id), shuffle: true)
                        }
                        .disabled(tracks?.isEmpty ?? true)
                        if let playlist {
                            MoreActionsMenu {
                                PlaylistActions(playlist: playlist, tracks: tracks, playback: false)
                            }
                        }
                    }
                }
                Loadable(
                    value: refreshing && tracks?.isEmpty == true ? nil : tracks,
                    error: error,
                    isEmpty: \.isEmpty,
                    empty: ("This Playlist Is Empty", "music.note.list"),
                    emptyDescription: editable
                        ? "Add songs from their menu, or drag them onto the playlist in the sidebar."
                        : "Songs added to this playlist appear here."
                ) { tracks in
                    TrackRows(
                        tracks: tracks,
                        playlistID: id,
                        remove: editable ? { remove(at: $0) } : nil,
                        move: daemon.capabilities.playlists == .reorder ? { move(from: $0, to: $1) } : nil,
                        deletable: true
                    ) {
                        Playback.shared.play(row: $0, of: tracks, from: .playlist(id))
                    }
                    .padding(.horizontal, 18)
                }
                .padding(.top, 26)
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(playlist?.name ?? "")
        .task(id: daemon.capabilities.sync ? id : nil) {
            guard daemon.capabilities.sync else { return }
            refreshing = true
            defer { refreshing = false }
            _ = await daemon.perform { [id] in try await $0.refreshPlaylist(.with { $0.id = id }) }
        }
        .onChange(of: id) {
            tracks = nil
            positions = []
            error = nil
        }
        .task(id: [AnyHashable(playlist), AnyHashable(daemon.generation(.tracks))]) {
            guard let api = daemon.api else { return }
            guard let playlist else {
                tracks = []
                positions = []
                error = nil
                return
            }
            do {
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
                if !Task.isCancelled, !Daemon.cancelled(error), tracks == nil {
                    self.error = Daemon.describe(error)
                }
            }
        }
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
            Button("Play", systemImage: "play") { Playback.shared.play(.playlist(playlist.id)) }
                .disabled(empty)
            Button("Shuffle", systemImage: "shuffle") { Playback.shared.play(.playlist(playlist.id), shuffle: true) }
                .disabled(empty)
        }
        Button("Add to Queue", systemImage: "text.line.last.and.arrowtriangle.forward") {
            Task { daemon.enqueue(await songs(), next: false) }
        }
        .disabled(empty)
        if capabilities.playlistRadio {
            Button("Start Station", systemImage: "dot.radiowaves.left.and.right") { daemon.play(.playlistRadio(playlist.id)) }
        }
        PinItem(pin: .init(kind: .playlist, id: playlist.id, name: playlist.name))
        if editable {
            ArtworkActions(target: .with { $0.playlist = playlist.id }, removable: playlist.hasArtwork)
        }
        if let tracks, capabilities.downloads, !tracks.isEmpty {
            Divider()
            DownloadItems(tracks: tracks, title: "Download Playlist")
        }
        if capabilities.folders || holder != nil || !empty || editable {
            Divider()
        }
        if capabilities.folders {
            Menu("Move to Folder", systemImage: "folder") {
                ForEach(daemon.folders, id: \.id) { folder in
                    Toggle(folder.name, isOn: .init(
                        get: { folder.id == holder?.id },
                        set: { _ in if folder.id != holder?.id { move(to: folder.id) } }
                    ))
                }
                if !daemon.folders.isEmpty { Divider() }
                Button("New Folder…", systemImage: "folder.badge.plus") { daemon.newFolder(moving: playlist) }
            }
        }
        if holder != nil {
            Button("Remove from Folder", systemImage: "folder.badge.minus") { move(to: nil) }
        }
        if !empty {
            Button("Export as M3U…", systemImage: "square.and.arrow.up") { exportM3U() }
        }
        if editable {
            Button("Rename Playlist…", systemImage: "pencil") { shell.prompt = .rename(playlist) }
            Divider()
            Button("Delete Playlist…", systemImage: "trash", role: .destructive) {
                let alert = NSAlert()
                alert.messageText = String(localized: "Delete \u{201C}\(playlist.name)\u{201D}?")
                alert.informativeText = String(localized: "The songs stay in your library.")
                alert.addButton(withTitle: String(localized: "Delete"))
                alert.addButton(withTitle: String(localized: "Cancel"))
                alert.buttons.first?.hasDestructiveAction = true
                guard alert.runModal() == .alertFirstButtonReturn else { return }
                if shell.section == .playlist(playlist.id) { shell.section = .playlists }
                else if shell.path.last == .playlist(playlist.id) { shell.path.removeLast() }
                daemon.delete(playlist)
            }
        }
    }

    private func songs() async -> [Track] {
        if let tracks { return tracks }
        let keys = playlist.trackKeys
        guard let found = await daemon.perform({ try await $0.getTracksByKeys(.with { $0.keys = keys }) }) else { return [] }
        let byKey = Dictionary(found.items.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        return keys.compactMap { byKey[$0] }
    }

    /// Into `folder`, or out of every folder when it is nil.
    private func move(to folder: String?) {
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
    private func exportM3U() {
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
                daemon.raise(Notice(level: .info, text: String(localized: "Saved \(counted(answer.items.count, "song")) to the playlist file")))
            } catch {
                daemon.raise(Notice(level: .error, text: error.localizedDescription))
            }
        }
    }
}

extension Daemon {
    func newFolder(moving playlist: Playlist? = nil) {
        let alert = NSAlert()
        alert.messageText = String(localized: "New Folder")
        if let playlist { alert.informativeText = String(localized: "“\(playlist.name)” moves into it.") }
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 240, height: 24))
        field.placeholderString = String(localized: "Folder Name")
        alert.accessoryView = field
        alert.addButton(withTitle: String(localized: "Create"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        alert.window.initialFirstResponder = field
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        let name = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return }
        Task {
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
