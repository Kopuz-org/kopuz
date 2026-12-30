import AppKit
import CoreImage
import GRPCCore
import KopuzProto
import SwiftUI
import Synchronization
import UniformTypeIdentifiers

/// A cover, or a 2x2 mosaic when `mosaic` holds four covers, for pages whose subject has no art of
/// its own.
struct HeaderCover: View {
    let artwork: Kopuz_V1_ArtworkRef?
    var mosaic: [Kopuz_V1_ArtworkRef] = []
    var symbol = "square.stack"
    var hq = false
    var showsPlaceholder = true
    var size: CGFloat? = nil

    var body: some View {
        if artwork == nil, mosaic.count >= 4 {
            let half = size.map { $0 / 2 }
            Grid(horizontalSpacing: 0, verticalSpacing: 0) {
                GridRow {
                    Artwork(ref: mosaic[0], hq: hq, showsPlaceholder: showsPlaceholder, size: half)
                    Artwork(ref: mosaic[1], hq: hq, showsPlaceholder: showsPlaceholder, size: half)
                }
                GridRow {
                    Artwork(ref: mosaic[2], hq: hq, showsPlaceholder: showsPlaceholder, size: half)
                    Artwork(ref: mosaic[3], hq: hq, showsPlaceholder: showsPlaceholder, size: half)
                }
            }
        } else {
            Artwork(ref: artwork ?? mosaic.first, symbol: symbol, hq: hq, showsPlaceholder: showsPlaceholder, size: size)
        }
    }
}

/// A blurred wash of a cover's own colors that runs up under the toolbar and the floating sidebar.
/// Pre-rendered once off the main thread into a tiny bitmap with its blur, color lift and fade-out
/// baked in, so scrolling never runs live blur or mask passes over a full-width header.
private struct HeaderWash: View {
    let artwork: Kopuz_V1_ArtworkRef?
    var mosaic: [Kopuz_V1_ArtworkRef] = []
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
            guard !images.isEmpty else {
                wash = nil
                return
            }
            let cgImages = images.compactMap { $0.cgImage(forProposedRect: nil, context: nil, hints: nil) }
            guard !cgImages.isEmpty else {
                wash = nil
                return
            }
            let rendered = await Task.detached(priority: .utility) {
                Self.render(cgImages, light: key.light)
            }.value
            guard !Task.isCancelled else { return }
            guard let rendered else {
                wash = nil
                return
            }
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

    @MainActor private static func targetKey(_ ref: Kopuz_V1_ArtworkRef) -> String {
        switch ref.target.entity {
        case .track(let key): "t:" + key
        case .album(let id): "a:" + id
        case .playlist(let id): "p:" + id
        case .catalog(let id): "c:" + id
        case .station(let id): "s:" + id
        case .artistKey(let key): "r:" + key
        case .account(let id): "u:" + id
        case nil: "-"
        }
    }

    @MainActor private static func cacheKey(_ key: Key) -> NSString {
        let parts = key.refs.map { "\(targetKey($0))|\($0.version)" }.joined(separator: ",")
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
                  colors: [
                      CGColor(gray: 1.0, alpha: 1),
                      CGColor(gray: 0.78, alpha: 1),
                      CGColor(gray: 0.42, alpha: 1),
                      CGColor(gray: 0.14, alpha: 1),
                      CGColor(gray: 0.0, alpha: 1),
                  ] as CFArray,
                  locations: [0, 0.32, 0.60, 0.82, 1]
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

private let narrowHeaderBreakpoint: CGFloat = 480

/// An even size, so a mosaic divides into whole points.
private func headerCoverSize(_ width: CGFloat) -> CGFloat {
    let raw: CGFloat = if width < narrowHeaderBreakpoint {
        min(180, max(120, width - 80))
    } else {
        min(260, max(164, (width - 56) * 0.25))
    }
    return (raw / 2).rounded() * 2
}

/// Cover left, then title, byline, a small line of facts and the actions. Stacked and centered below
/// 480 points.
struct DetailHeader<Byline: View, Actions: View>: View {
    let title: String
    let artwork: Kopuz_V1_ArtworkRef?
    var mosaic: [Kopuz_V1_ArtworkRef] = []
    var symbol = "square.stack"
    var facts = ""
    var summary = ""
    @ViewBuilder var byline: Byline
    @ViewBuilder var actions: Actions
    @State private var width: CGFloat = 760

    var body: some View {
        let narrow = width < narrowHeaderBreakpoint
        let size = headerCoverSize(width)
        let titleSize: CGFloat = narrow ? 22 : (size >= 220 ? 28 : 24)

        Group {
            if narrow {
                VStack(alignment: .center, spacing: 14) {
                    cover(size: size)
                    metadata(titleSize: titleSize, centered: true)
                }
                .frame(maxWidth: .infinity)
            } else {
                HStack(alignment: .bottom, spacing: size >= 220 ? 28 : 22) {
                    cover(size: size)
                    metadata(titleSize: titleSize, centered: false)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .padding(.horizontal, 28)
        .padding(.top, 24)
        .frame(minWidth: 0, maxWidth: .infinity)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { if $0 > 0 { width = $0 } }
        .background(alignment: .top) {
            HeaderWash(artwork: artwork, mosaic: mosaic)
        }
    }

    private func cover(size: CGFloat) -> some View {
        HeaderCover(artwork: artwork, mosaic: mosaic, symbol: symbol, hq: true, size: size)
            .coverFrame(size, radius: 10)
            .shadow(color: .black.opacity(0.14), radius: 8, y: 4)
    }

    private func metadata(titleSize: CGFloat, centered: Bool) -> some View {
        VStack(alignment: centered ? .center : .leading, spacing: 0) {
            Text(title)
                .font(.system(size: titleSize, weight: .bold))
                .lineLimit(2)
                .multilineTextAlignment(centered ? .center : .leading)
                .textSelection(.enabled)
                .accessibilityAddTraits(.isHeader)
            byline
                .font(.title3)
                .lineLimit(1)
                .padding(.top, 2)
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
                    .multilineTextAlignment(centered ? .center : .leading)
                    .help(summary)
                    .padding(.top, 8)
            }
            actions
                .padding(.top, 14)
        }
    }
}

/// A round portrait beside the name, stacked below 480 points.
struct ArtistHeader<Actions: View>: View {
    let name: String
    let artwork: Kopuz_V1_ArtworkRef?
    var facts = ""
    var summary = ""
    @ViewBuilder var actions: Actions
    @State private var width: CGFloat = 760

    var body: some View {
        let narrow = width < narrowHeaderBreakpoint
        let size = headerCoverSize(width) * (narrow ? 0.9 : 0.84)

        Group {
            if narrow {
                VStack(alignment: .center, spacing: 14) {
                    portrait(size: size)
                    metadata(size: size, centered: true)
                }
                .frame(maxWidth: .infinity)
            } else {
                HStack(alignment: .center, spacing: size >= 190 ? 32 : 24) {
                    portrait(size: size)
                    metadata(size: size, centered: false)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .padding(.horizontal, 28)
        .padding(.top, 24)
        .frame(minWidth: 0, maxWidth: .infinity)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { if $0 > 0 { width = $0 } }
        .background(alignment: .top) {
            HeaderWash(artwork: artwork)
        }
    }

    private func portrait(size: CGFloat) -> some View {
        Artwork(ref: artwork, symbol: "music.microphone", hq: true, size: size)
            .cover(size, circle: true)
            .shadow(color: .black.opacity(0.14), radius: 8, y: 4)
    }

    private func metadata(size: CGFloat, centered: Bool) -> some View {
        VStack(alignment: centered ? .center : .leading, spacing: 0) {
            Text(name)
                .font(.system(size: centered ? 26 : (size >= 190 ? 40 : 32), weight: .bold))
                .lineLimit(2)
                .minimumScaleFactor(0.8)
                .multilineTextAlignment(centered ? .center : .leading)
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
                    .multilineTextAlignment(centered ? .center : .leading)
                    .help(summary)
                    .padding(.top, 8)
            }
            actions
                .padding(.top, 14)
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
    @State private var groups: [(disc: UInt32, indices: [Int])] = []
    @State private var summaryLine = ""
    @State private var error: String?
    @State private var catalog = false
    @State private var attempt = 0

    private var useCatalog: Bool {
        daemon.network.offlineMode == .off && (catalog || daemon.capabilities.albums == .remote)
    }

    var body: some View {
        Group {
            if useCatalog {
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
                    HStack(spacing: ActionMetrics.spacing) {
                        PlayButtons(target: .album(id)) {
                            Playback.shared.play(.album(id))
                        } shuffle: {
                            Playback.shared.play(.album(id), shuffle: true)
                        }
                        .disabled(tracks?.isEmpty ?? true)
                        MoreActionsMenu { AlbumMenu(id: id, title: album?.title ?? title, tracks: tracks, playback: false) }
                    }
                }
                Loadable(
                    value: tracks,
                    error: error,
                    isEmpty: \.isEmpty,
                    retry: {
                        error = nil
                        attempt += 1
                    }
                ) { tracks in
                    VStack(alignment: .leading, spacing: 0) {
                        discs(tracks)
                        if !summaryLine.isEmpty {
                            Text(summaryLine)
                                .font(.callout)
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 28)
                                .padding(.top, 14)
                        }
                    }
                }
                .padding(.top, 26)
                PluginPanels(place: .album, target: .albumID(id))
                    .padding(.top, 34)
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(album?.title ?? title)
        .task(id: "\(id)-\(daemon.generation(.tracks))-\(daemon.generation(.albums))-\(daemon.network.offlineMode.rawValue)-\(attempt)") {
            guard !useCatalog, let api = daemon.api else { return }
            do {
                let answer = try await api.getAlbum(.with { $0.id = id })
                guard !Task.isCancelled else { return }
                if daemon.network.offlineMode == .off, !answer.hasAlbum {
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
                groups = Self.discGroups(loaded)
                summaryLine = songsAndLength(loaded)
                error = nil
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error), tracks == nil {
                    self.error = Daemon.describe(error)
                }
            }
        }
    }

    @ViewBuilder
    private func discs(_ tracks: [Track]) -> some View {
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

    private var deletable: Bool { daemon.capabilities.albums != .remote && daemon.capabilities.deleteFromDisk }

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
    @State private var catalog = false
    @State private var attempt = 0
    @State private var albumsHover = ShelfHover()

    var body: some View {
        Group {
            if catalog && daemon.network.offlineMode == .off {
                CatalogDetailPage(kind: .artist, id: key, title: name)
            } else {
                libraryArtist
            }
        }
        .onChange(of: daemon.network.offlineMode) {
            if daemon.network.offlineMode != .off { catalog = false }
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
                    HStack(spacing: ActionMetrics.spacing) {
                        PlayButtons(target: .artist(key)) {
                            Playback.shared.play(.artist(key))
                        } shuffle: {
                            Playback.shared.play(.artist(key), shuffle: true)
                        }
                        .disabled(tracks?.isEmpty ?? true)
                        if let remote, CatalogMarks.shared.offers(.follow, remote.actions) {
                            CatalogMarkButton(mark: .follow, actions: remote.actions)
                        }
                        MoreActionsMenu { ArtistMenu(key: key, name: artist?.name ?? name, tracks: tracks, remote: remote, playback: false) }
                    }
                }
                VStack(alignment: .leading, spacing: 34) {
                    Loadable(
                        value: tracks,
                        error: error,
                        isEmpty: \.isEmpty,
                        retry: {
                            error = nil
                            attempt += 1
                        }
                    ) { tracks in
                        topSongs(tracks)
                    }
                    if !albums.isEmpty {
                        Shelf(
                            verbatim: fluent("albums"),
                            tileWidth: 170,
                            hover: albumsHover,
                            itemCount: albums.count,
                            onTap: { index in
                                guard albums.indices.contains(index) else { return }
                                let album = albums[index]
                                shell.open(.album(id: album.id, title: album.title))
                            },
                            contextMenu: { index in
                                guard albums.indices.contains(index) else { return (nil, nil, "") }
                                let album = albums[index]
                                return (AnyView(AlbumMenu(id: album.id, title: album.title)), album.hasArtwork ? album.artwork : nil, album.title)
                            }
                        ) {
                            ForEach(Array(albums.enumerated()), id: \.element.id) { index, album in
                                Tile(
                                    title: album.title,
                                    subtitle: album.year > 0 ? String(album.year) : "",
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
                    ArtistAboutView(key: key, name: artist?.name ?? name)
                    PluginPanels(place: .artist, target: .artistKey(key))
                }
                .padding(.top, 30)
            }
            .padding(.bottom, 24)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { if $0 > 0 { width = $0 } }
        }
        .navigationTitle(artist?.name ?? name)
        .task(id: "\(key)-\(daemon.activeSource?.id ?? "")-\(daemon.network.offlineMode.rawValue)") {
            remote = nil
            guard daemon.network.offlineMode == .off else { return }
            let capabilities = daemon.capabilities
            guard capabilities.follow || capabilities.artists == .remote, let api = daemon.api else { return }
            remote = try? await api.getCatalogDetail(.with {
                $0.kind = .artist
                $0.id = key
            })
        }
        .task(id: "\(key)-\(daemon.generation(.tracks))-\(daemon.generation(.artists))-\(daemon.network.offlineMode.rawValue)-\(attempt)") {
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
                if !Task.isCancelled, daemon.network.offlineMode == .off,
                   daemon.capabilities.artists == .remote, (error as? RPCError)?.code == .notFound {
                    catalog = true
                    return
                }
                if !Task.isCancelled, !Daemon.cancelled(error), tracks == nil {
                    self.error = Daemon.describe(error)
                }
            }
        }
    }

    private func topSongs(_ tracks: [Track]) -> some View {
        let columns = width >= 1000 && tracks.count > 4 ? 2 : 1
        let limit = columns * 4
        let shown = allSongs ? tracks : Array(tracks.prefix(limit))
        let perColumn = Int((Double(shown.count) / Double(columns)).rounded(.up))
        return VStack(alignment: .leading, spacing: 10) {
            SectionHeader(verbatim: fluent("search_filter_songs")) {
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
                    TrackRows(
                        tracks: slice,
                        showsAlbum: columns == 1 && width >= 620,
                        deletable: daemon.capabilities.deleteFromDisk
                    ) {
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
    @State private var mosaicCovers: [Kopuz_V1_ArtworkRef] = []
    @State private var summaryLine = ""
    @State private var error: String?
    @State private var refreshing = false
    @State private var attempt = 0
    @State private var editChain: Task<Void, Never>?
    @State private var pendingEdits = 0
    /// Counts the times every edit had finished, when the page reads the playlist again.
    @State private var settledEdits = 0
    /// An edit was refused, so the rows no longer match the playlist until it is read again.
    @State private var stale = false
    /// The playlist was edited since `daemon.playlists` was last read.
    @State private var unread = false

    private var playlist: Playlist? { daemon.playlists.first { $0.id == id } }
    private var editable: Bool { daemon.capabilities.playlists != .none }
    private var reorderable: Bool { daemon.capabilities.playlists == .reorder }

    /// Edits run one after another, as each works on the `positions` the last one left. Once one is
    /// refused the rest are dropped, since their positions count on it.
    private func enqueueEdit(_ work: @escaping @MainActor () async -> Bool) {
        let previous = editChain
        pendingEdits += 1
        editChain = Task {
            await previous?.value
            if !stale, await !work() { stale = true }
            unread = true
            pendingEdits -= 1
            if pendingEdits == 0 { settledEdits += 1 }
        }
    }

    /// Reads the playlists again when another read, such as the one an edit sets off, takes over.
    private func readPlaylists() async -> Bool {
        for _ in 0..<3 {
            if await daemon.loadPlaylists() { return true }
            if Task.isCancelled { break }
        }
        return false
    }

    private func remove(at row: Int) {
        guard !stale, var currentTracks = tracks,
              currentTracks.indices.contains(row),
              positions.indices.contains(row) else { return }
        let removedIndex = positions[row]
        currentTracks.remove(at: row)
        positions.remove(at: row)
        for i in positions.indices where positions[i] > removedIndex {
            positions[i] -= 1
        }
        applyTracks(currentTracks)

        enqueueEdit {
            await daemon.perform { [id] in
                try await $0.removePlaylistTrack(.with {
                    $0.id = id
                    $0.index = UInt32(removedIndex)
                })
            } != nil
        }
    }

    private func move(from row: Int, to target: Int) {
        guard !stale, row != target,
              var currentTracks = tracks,
              currentTracks.indices.contains(row),
              currentTracks.indices.contains(target),
              positions.indices.contains(row),
              positions.indices.contains(target) else { return }
        let fromIndex = positions[row]
        let toIndex = positions[target]

        let movedTrack = currentTracks.remove(at: row)
        currentTracks.insert(movedTrack, at: target)
        var updatedPositions = positions
        updatedPositions.remove(at: row)
        if fromIndex < toIndex {
            for i in updatedPositions.indices where updatedPositions[i] > fromIndex && updatedPositions[i] <= toIndex {
                updatedPositions[i] -= 1
            }
        } else {
            for i in updatedPositions.indices where updatedPositions[i] >= toIndex && updatedPositions[i] < fromIndex {
                updatedPositions[i] += 1
            }
        }
        updatedPositions.insert(toIndex, at: target)
        positions = updatedPositions
        applyTracks(currentTracks)

        enqueueEdit {
            await daemon.perform { [id] in
                try await $0.reorderPlaylist(.with {
                    $0.id = id
                    $0.from = UInt32(fromIndex)
                    $0.to = UInt32(toIndex)
                })
            } != nil
        }
    }

    private func applyTracks(_ loaded: [Track]) {
        tracks = loaded
        mosaicCovers = distinctCovers(loaded)
        summaryLine = songsAndLength(loaded)
    }

    private var displayedTracks: [Track]? {
        if playlist == nil && !daemon.sourcesLoaded { return nil }
        if refreshing && (tracks?.isEmpty ?? true) { return nil }
        return tracks
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                DetailHeader(
                    title: playlist?.name ?? "",
                    artwork: playlist?.hasArtwork == true ? playlist?.artwork : nil,
                    mosaic: mosaicCovers,
                    symbol: "music.note.list",
                    facts: summaryLine
                ) {
                    EmptyView()
                } actions: {
                    HStack(spacing: ActionMetrics.spacing) {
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
                    value: displayedTracks,
                    error: error,
                    isEmpty: \.isEmpty,
                    empty: ("This Playlist Is Empty", "music.note.list"),
                    emptyDescription: editable
                        ? "Add songs from their menu, or drag them onto this playlist."
                        : "Songs added to this playlist appear here.",
                    retry: {
                        error = nil
                        attempt += 1
                    }
                ) { currentTracks in
                    if reorderable {
                        ReorderablePlaylistTracks(
                            tracks: currentTracks,
                            playlistID: id,
                            deletable: daemon.capabilities.deleteFromDisk,
                            remove: editable ? { remove(at: $0) } : nil,
                            move: { move(from: $0, to: $1) },
                            addExternalKeys: { keys in addExternal(keys) }
                        ) {
                            play($0, of: currentTracks)
                        }
                        .padding(.horizontal, 18)
                    } else {
                        TrackRows(
                            tracks: currentTracks,
                            playlistID: id,
                            remove: editable ? { remove(at: $0) } : nil,
                            move: nil,
                            deletable: daemon.capabilities.deleteFromDisk
                        ) {
                            play($0, of: currentTracks)
                        }
                        .padding(.horizontal, 18)
                    }
                }
                .padding(.top, 26)
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(playlist?.name ?? "")
        .dropDestination(for: String.self) { items, _ in
            guard editable, !items.isEmpty else { return false }
            if PlaylistDragTracker.shared.consumeIfActive(playlistID: id, key: items.first) != nil {
                return false
            }
            addExternal(items)
            return true
        }
        .task(id: daemon.capabilities.sync ? id : nil) {
            guard daemon.capabilities.sync else { return }
            refreshing = true
            defer { refreshing = false }
            _ = await daemon.perform { [id] in try await $0.refreshPlaylist(.with { $0.id = id }) }
        }
        .onChange(of: id) {
            tracks = nil
            positions = []
            mosaicCovers = []
            summaryLine = ""
            error = nil
        }
        .task(id: [AnyHashable(playlist), AnyHashable(daemon.generation(.tracks)), AnyHashable(daemon.sourcesLoaded), AnyHashable(attempt), AnyHashable(settledEdits)]) {
            guard pendingEdits == 0, let api = daemon.api else { return }
            let settled = settledEdits
            if unread {
                let read = await readPlaylists()
                guard pendingEdits == 0, settled == settledEdits else { return }
                if read { unread = false }
                guard !Task.isCancelled else { return }
                guard read else {
                    tracks = nil
                    error = fluent("daemon_unreachable")
                    return
                }
            }
            guard let playlist else {
                if daemon.sourcesLoaded {
                    stale = false
                    positions = []
                    applyTracks([])
                    error = nil
                }
                return
            }
            do {
                let resolved = try await api.getTracksByKeys(.with { $0.keys = playlist.trackKeys }).items
                guard !Task.isCancelled, pendingEdits == 0, settled == settledEdits else { return }
                stale = false
                let byKey = Dictionary(resolved.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
                let found = playlist.trackKeys.enumerated().compactMap { position, key in
                    byKey[key].map { (position, $0) }
                }
                positions = found.map(\.0)
                applyTracks(found.map(\.1))
                error = nil
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error), tracks == nil || stale {
                    tracks = nil
                    self.error = Daemon.describe(error)
                }
            }
        }
    }

    private func addExternal(_ keys: [String]) {
        guard let playlist else { return }
        daemon.drop(keys, on: playlist)
    }

    /// The daemon plays its own copy of the playlist, so a row waits for the edits before it.
    private func play(_ row: Int, of rows: [Track]) {
        let edits = pendingEdits > 0 ? editChain : nil
        let source = daemon.sourceMark
        Playback.shared.play(row: row, of: rows, from: .playlist(id)) {
            await edits?.value
            return !stale && daemon.sourceMark == source
        }
    }
}

/// The row being dragged. The drag itself carries only the track's key, which a playlist can hold twice.
private final class PlaylistDragTracker: Sendable {
    static let shared = PlaylistDragTracker()
    private let active = Mutex<(playlistID: String, index: Int, key: String, drag: UUID)?>(nil)

    /// SwiftUI doesn't say when a drag is cancelled, so the row is forgotten once the button is up
    /// and a drop has had time to arrive.
    func begin(playlistID: String, index: Int, key: String) -> String {
        let drag = UUID()
        active.withLock { $0 = (playlistID, index, key, drag) }
        Task { @MainActor in
            repeat { try? await Task.sleep(for: .milliseconds(500)) } while NSEvent.pressedMouseButtons & 1 != 0
            active.withLock { if $0?.drag == drag { $0 = nil } }
        }
        return key
    }

    func peekIndex(playlistID: String) -> Int? {
        active.withLock { state in
            guard let current = state, current.playlistID == playlistID else { return nil }
            return current.index
        }
    }

    func consumeIfActive(playlistID: String, key: String?) -> Int? {
        guard let key else { return nil }
        return active.withLock { state in
            guard let current = state, current.playlistID == playlistID, current.key == key else { return nil }
            state = nil
            return current.index
        }
    }

    func clear() {
        active.withLock { $0 = nil }
    }
}

/// The songs of a playlist that can be reordered by dragging or with Move Up and Move Down.
private struct ReorderablePlaylistTracks: View {
    let tracks: [Track]
    let playlistID: String
    let deletable: Bool
    var remove: ((Int) -> Void)?
    var move: (Int, Int) -> Void
    var addExternalKeys: ([String]) -> Void
    var play: (Int) -> Void

    private let entries: [Entry]
    /// Songs the playlist holds more than once.
    private let repeated: Set<String>
    @State private var listHover = TrackListHover()
    @State private var queuedRow: Int?
    @State private var dropTarget: (index: Int, edge: VerticalAlignment)?

    private struct Entry: Identifiable {
        let id: String
        let index: Int
        let track: Track
    }

    init(
        tracks: [Track],
        playlistID: String,
        deletable: Bool,
        remove: ((Int) -> Void)?,
        move: @escaping (Int, Int) -> Void,
        addExternalKeys: @escaping ([String]) -> Void,
        play: @escaping (Int) -> Void
    ) {
        self.tracks = tracks
        self.playlistID = playlistID
        self.deletable = deletable
        self.remove = remove
        self.move = move
        self.addExternalKeys = addExternalKeys
        self.play = play
        var counts: [String: Int] = [:]
        counts.reserveCapacity(tracks.count)
        self.entries = tracks.enumerated().map { index, track in
            let seen = counts[track.key, default: 0]
            counts[track.key] = seen + 1
            let id = seen == 0 ? track.key : "\(track.key)#\(seen)"
            return Entry(id: id, index: index, track: track)
        }
        repeated = Set(counts.lazy.filter { $0.value > 1 }.map(\.key))
    }

    /// Whether the row is the one playing, if its song is. Once the playlist and the queue differ
    /// only a song it holds once can be told.
    private func isQueued(_ entry: Entry) -> Bool {
        queuedRow.map { $0 == entry.index } ?? !repeated.contains(entry.track.key)
    }

    private func edits(for index: Int) -> RowEdits {
        RowEdits(
            moveUp: index > 0 ? { move(index, index - 1) } : nil,
            moveDown: index + 1 < tracks.count ? { move(index, index + 1) } : nil,
            remove: remove.map { action in { action(index) } },
            delete: deletable
        )
    }

    var body: some View {
        LazyVStack(spacing: 0) {
            ForEach(entries) { entry in
                TrackRow(
                    track: entry.track,
                    index: entry.index,
                    inPlayingList: isQueued(entry),
                    separator: entry.index < tracks.count - 1,
                    edits: edits(for: entry.index),
                    listHover: listHover,
                    play: { play(entry.index) }
                )
                .draggable(DraggedSongs.shared.begin(
                    PlaylistDragTracker.shared.begin(playlistID: playlistID, index: entry.index, key: entry.track.key)
                ))
                .overlay(alignment: .top) {
                    if let target = dropTarget, target.index == entry.index, target.edge == .top {
                        insertionLine
                    }
                }
                .overlay(alignment: .bottom) {
                    if let target = dropTarget, target.index == entry.index, target.edge == .bottom {
                        insertionLine
                    }
                }
                .dropDestination(for: String.self) { items, _ in
                    dropTarget = nil
                    guard let first = items.first else { return false }
                    if let sourceIndex = PlaylistDragTracker.shared.consumeIfActive(playlistID: playlistID, key: first) {
                        guard sourceIndex != entry.index else { return false }
                        move(sourceIndex, entry.index)
                        return true
                    }
                    addExternalKeys(items)
                    return true
                } isTargeted: { targeted in
                    if targeted {
                        let source = PlaylistDragTracker.shared.peekIndex(playlistID: playlistID)
                        if source == entry.index {
                            dropTarget = nil
                        } else if let source, source < entry.index {
                            dropTarget = (entry.index, .bottom)
                        } else {
                            dropTarget = (entry.index, .top)
                        }
                    } else if dropTarget?.index == entry.index {
                        dropTarget = nil
                    }
                }
            }
        }
        .background { TrackListAnchor(hover: listHover) }
        .queuedRow($queuedRow, playlistID: playlistID, tracks: tracks)
        .onChange(of: tracks.count) {
            dropTarget = nil
        }
        .contentShape(.rect)
        .onContinuousHover(coordinateSpace: .local) { phase in
            switch phase {
            case .active(let point):
                listHover.update(y: point.y, count: tracks.count)
            case .ended:
                listHover.end()
            }
        }
        .onDisappear {
            listHover.end()
            PlaylistDragTracker.shared.clear()
        }
        .contextMenu {
            if let index = listHover.contextIndex(count: tracks.count), tracks.indices.contains(index) {
                let track = tracks[index]
                TrackMenu(track: track, play: { play(index) }, edits: edits(for: index))
                if track.hasArtwork {
                    PictureItems(ref: track.artwork, name: "\(track.artist) - \(track.title)")
                }
            }
        }
        .focusable()
        .focusEffectDisabled()
        .onKeyPress(.downArrow) {
            guard !tracks.isEmpty else { return .ignored }
            listHover.step(1, count: tracks.count)
            return .handled
        }
        .onKeyPress(.upArrow) {
            guard !tracks.isEmpty else { return .ignored }
            listHover.step(-1, count: tracks.count)
            return .handled
        }
        .onKeyPress(.return) {
            guard let index = listHover.selectedIndex, tracks.indices.contains(index) else { return .ignored }
            play(index)
            return .handled
        }
    }

    private var insertionLine: some View {
        HStack(spacing: 0) {
            Circle()
                .fill(.tint)
                .frame(width: 6, height: 6)
            Capsule()
                .fill(.tint)
                .frame(height: 2)
        }
        .padding(.horizontal, 8)
        .allowsHitTesting(false)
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
                Button("New Folder…", systemImage: "folder.badge.plus") {
                    shell.folderPrompt = .new(moving: playlist)
                }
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
                ConfirmCenter.shared.ask(
                    String(localized: "Delete \u{201C}\(playlist.name)\u{201D}?"),
                    message: String(localized: "The songs stay in your library."),
                    confirmTitle: String(localized: "Delete"),
                    destructive: true,
                    in: .main
                ) {
                    Shell.shared.leavePlaylist(id: playlist.id)
                    Daemon.shared.delete(playlist)
                }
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

    private func exportM3U() {
        let unsafe = CharacterSet(charactersIn: "/\\:*?\"<>|")
        let cleaned = playlist.name.unicodeScalars.map { unsafe.contains($0) ? "_" : String($0) }.joined()
            .trimmingCharacters(in: .whitespaces)
        let suggested = (cleaned.isEmpty ? "playlist" : cleaned) + ".m3u8"
        let keys = playlist.trackKeys
        let m3uType = UTType(filenameExtension: "m3u8") ?? .plainText
        Task {
            guard let url = await pickSaveLocation(types: [m3uType, .plainText], suggestedName: suggested) else { return }
            await writeM3U(keys: keys, to: url)
        }
    }

    private func writeM3U(keys: [String], to url: URL) async {
        guard let answer = await daemon.perform({ try await $0.getTracksByKeys(.with { $0.keys = keys }) }) else { return }
        let byKey = Dictionary(answer.items.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        let ordered = keys.compactMap { byKey[$0] }
        var text = "#EXTM3U\n"
        for track in ordered {
            let seconds = track.hasDurationMs ? Int64(track.durationMs / 1000) : -1
            text += "#EXTINF:\(seconds),\(track.artist) - \(track.title)\n"
            text += track.key.hasPrefix("/") ? track.key : "# \(track.key)"
            text += "\n"
        }
        do {
            try text.write(to: url, atomically: true, encoding: .utf8)
            daemon.raise(Notice(level: .info, text: String(localized: "Saved \(counted(ordered.count, "song")) to the playlist file")))
        } catch {
            daemon.raise(Notice(level: .error, text: error.localizedDescription))
        }
    }
}
