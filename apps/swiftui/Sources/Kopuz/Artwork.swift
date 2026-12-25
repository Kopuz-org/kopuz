import AppKit
import KopuzProto
import SwiftUI

/// Covers from `GetArtwork`, cached by target and version so a changed cover is fetched again and
/// an unchanged one never is. Concurrent asks for one cover share a single request. Each cover is
/// resampled once to the exact pixel size it is drawn at, so small art stays sharp instead of
/// being shrunk on the fly by the renderer.
@MainActor
final class ArtworkStore {
    static let shared = ArtworkStore()

    /// The daemon's thumbnail edge; a cover drawn larger than this asks for the original.
    static let thumbnailPixels: CGFloat = 400

    private let sources = NSCache<NSString, NSData>()
    private let images = NSCache<NSString, NSImage>()
    private var pending: [String: Fetch] = [:]
    /// Covers that came back empty, and when, so scrolling past them does not ask again at once.
    private var missing: [String: ContinuousClock.Instant] = [:]

    /// One request shared by every view waiting on a cover. Rows scrolled past give up on it, and
    /// once none is left waiting the request is cancelled so it does not hold up the visible ones.
    @MainActor
    private final class Fetch {
        let task: Task<Data?, Never>
        var waiters = 0

        init(task: Task<Data?, Never>) { self.task = task }

        func release() {
            waiters -= 1
            if waiters <= 0 { task.cancel() }
        }
    }

    init() {
        sources.countLimit = 400
        sources.totalCostLimit = 96 << 20
        images.countLimit = 1200
        images.totalCostLimit = 192 << 20
    }

    /// A cover already decoded at this size, so a view coming back on screen draws it at once.
    func cached(for ref: Kopuz_V1_ArtworkRef, hq: Bool, pixels: CGFloat, scale: CGFloat) -> NSImage? {
        images.object(forKey: Self.key(for: ref, hq: hq, pixels: pixels, scale: scale).image)
    }

    /// Built by hand: interpolating the protobuf message formats it as text, which is slow enough
    /// to show when every visible row asks for its cover on each redraw.
    private static func key(for ref: Kopuz_V1_ArtworkRef, hq: Bool, pixels: CGFloat, scale: CGFloat) -> (source: String, image: NSString, bucket: Int) {
        let full = hq || pixels > Self.thumbnailPixels
        let target = switch ref.target.entity {
        case .track(let key): "t:" + key
        case .album(let id): "a:" + id
        case .playlist(let id): "p:" + id
        case .catalog(let id): "c:" + id
        case .station(let id): "s:" + id
        case .artistKey(let key): "r:" + key
        case .account(let id): "u:" + id
        case nil: "-"
        }
        let source = "\(target)|\(ref.version)|\(full ? 1 : 0)"
        let bucket = Int((pixels / 32).rounded(.up)) * 32
        return (source, "\(source)|\(bucket)|\(scale)" as NSString, bucket)
    }

    func image(for ref: Kopuz_V1_ArtworkRef, hq: Bool, pixels: CGFloat, scale: CGFloat, api: KopuzClient?) async -> NSImage? {
        let full = hq || pixels > Self.thumbnailPixels
        let (source, key, bucket) = Self.key(for: ref, hq: hq, pixels: pixels, scale: scale)
        if let image = images.object(forKey: key) { return image }
        guard let data = await data(for: ref, full: full, key: source, api: api), !Task.isCancelled else { return nil }
        let image = await Task.detached(priority: .userInitiated) {
            Self.resample(data, pixels: CGFloat(bucket), scale: scale)
        }.value
        if let image {
            let cost = image.representations.first.map { $0.pixelsWide * $0.pixelsHigh * 4 } ?? 0
            images.setObject(image, forKey: key, cost: cost)
        }
        return image
    }

    private func data(for ref: Kopuz_V1_ArtworkRef, full: Bool, key: String, api: KopuzClient?) async -> Data? {
        if let data = sources.object(forKey: key as NSString) { return data as Data }
        let fetch: Fetch
        if let shared = pending[key], !shared.task.isCancelled {
            fetch = shared
        } else {
            if let since = missing[key], since.duration(to: .now) < .seconds(120) { return nil }
            guard let api, let request = Self.request(for: ref.target, hq: full) else { return nil }
            fetch = Fetch(task: Task<Data?, Never> {
                try? await api.getArtwork(request) { response in
                    var data = Data()
                    for try await chunk in response.messages {
                        data.append(chunk.data)
                    }
                    return data
                }
            })
            pending[key] = fetch
            Task {
                let data = await fetch.task.value
                if pending[key] === fetch { pending[key] = nil }
                if let data, !data.isEmpty {
                    sources.setObject(data as NSData, forKey: key as NSString, cost: data.count)
                    missing[key] = nil
                } else if !fetch.task.isCancelled {
                    missing[key] = .now
                }
            }
        }
        fetch.waiters += 1
        let data = await withTaskCancellationHandler {
            await fetch.task.value
        } onCancel: {
            Task { @MainActor in fetch.release() }
        }
        if !Task.isCancelled { fetch.waiters -= 1 }
        return data
    }

    /// Decode and shrink with ImageIO so the short edge covers `pixels`, keeping the image's own
    /// orientation, then hand SwiftUI a bitmap it can draw one to one.
    private nonisolated static func resample(_ data: Data, pixels: CGFloat, scale: CGFloat) -> NSImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary) else { return nil }
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let width = (properties?[kCGImagePropertyPixelWidth] as? CGFloat) ?? pixels
        let height = (properties?[kCGImagePropertyPixelHeight] as? CGFloat) ?? pixels
        let short = max(1, min(width, height))
        let long = max(width, height)
        let edge = min(long, ceil(pixels * long / short))
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: Int(edge),
        ]
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else {
            return NSImage(data: data)
        }
        return NSImage(cgImage: image, size: NSSize(width: CGFloat(image.width) / scale, height: CGFloat(image.height) / scale))
    }

    private static func request(for target: Kopuz_V1_ArtworkTarget, hq: Bool) -> Kopuz_V1_ArtworkRequest? {
        var request = Kopuz_V1_ArtworkRequest()
        request.hq = hq
        switch target.entity {
        case .track(let key): request.track = key
        case .album(let id): request.album = id
        case .playlist(let id): request.playlist = id
        case .catalog(let id): request.catalog = id
        case .station(let id): request.station = id
        case .artistKey(let key): request.artistKey = key
        case .account(let id): request.account = id
        case nil: return nil
        }
        return request
    }
}

/// A cover, or a placeholder with `symbol` while it loads or when there is none.
struct Artwork: View {
    /// What a load depends on; hashing the ref directly is far cheaper than describing it.
    private struct Load: Hashable {
        let ref: Kopuz_V1_ArtworkRef?
        let bucket: Int
        let scale: CGFloat
    }

    private var daemon: Daemon { .shared }
    @Environment(\.displayScale) private var scale
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    let ref: Kopuz_V1_ArtworkRef?
    var symbol = "music.note"
    var hq = false
    /// Off where the cover is only a source of color, so a missing one draws nothing.
    var showsPlaceholder = true
    /// The square edge it is drawn at, where known: a flexible cover has to measure itself, which
    /// costs a second layout for every cover a scroll brings in.
    var size: CGFloat?
    @State private var image: NSImage?
    @State private var shown: Kopuz_V1_ArtworkRef?
    @State private var pixels: CGFloat = 0
    @State private var held = Held()
    /// Set while a cover fades in over its placeholder.
    @State private var fading = false
    @State private var visible = true

    var body: some View {
        if let size {
            drawing(CGSize(width: size, height: size))
                .clipped()
        } else {
            GeometryReader { proxy in drawing(proxy.size) }
                .clipped()
        }
    }

    private func drawing(_ size: CGSize) -> some View {
        let targetPixels = max(max(size.width, size.height) * scale, pixels)
        let drawn = (shown == ref ? image : nil) ?? ref.flatMap {
            ArtworkStore.shared.cached(for: $0, hq: hq, pixels: targetPixels, scale: scale)
        }
        // Only spawn a load task when the image is missing, needs a larger bucket, or is mid-fade:
        // a cached cover scrolling back in skips structured-concurrency task setup entirely.
        let needsTask = fading || (ref != nil && (drawn == nil || (shown == ref && pixels < targetPixels)))
        // The image is always there and only the placeholder comes and goes, so a list of loaded
        // covers carries no conditional layer, transition or hidden placeholder per cover.
        return Image(nsImage: drawn.map(held.keep) ?? Self.blank)
            .resizable()
            .interpolation(.medium)
            .scaledToFill()
            .frame(width: size.width, height: size.height)
            .opacity(visible || shown != ref ? 1 : 0)
            .background {
                if drawn == nil || fading, showsPlaceholder { placeholder(size: size) }
                if needsTask {
                    Color.clear
                        .task(id: Load(ref: ref, bucket: Int((targetPixels / 32).rounded(.up)), scale: scale)) {
                            await load(targetPixels)
                        }
                }
            }
    }

    private func load(_ target: CGFloat) async {
        // A load cancelled in the middle of its fade leaves its cover hidden.
        if fading || !visible {
            fading = false
            visible = true
        }
        guard let ref else {
            if image != nil || shown != nil {
                image = nil
                shown = nil
            }
            return
        }
        guard target > 0, ArtworkStore.shared.cached(for: ref, hq: hq, pixels: target, scale: scale) == nil else { return }
        let wasDrawn = shown == ref && image != nil
        let loaded = await ArtworkStore.shared.image(for: ref, hq: hq, pixels: target, scale: scale, api: daemon.api)
        guard !Task.isCancelled, loaded != nil || shown != ref else { return }
        // Only a cover that arrives over the placeholder fades in; a cached or resized one swaps
        // without a flash, and one landing mid-scroll without keeping the page animating.
        let fade = !wasDrawn && loaded != nil && !reduceMotion && !ScrollActivity.active
        image = loaded
        shown = ref
        pixels = target
        fading = fade
        visible = !fade
        guard fade else { return }
        // The hidden cover has to be drawn once before showing it can animate.
        guard (try? await Task.sleep(for: .milliseconds(20))) != nil else { return }
        withAnimation(.easeOut(duration: 0.22)) { visible = true }
        guard (try? await Task.sleep(for: .milliseconds(240))) != nil else { return }
        fading = false
    }

    private static let blank = NSImage(size: NSSize(width: 1, height: 1))

    /// Keeps a cover drawn straight from the cache alive while it is on screen, so the cache
    /// dropping it does not blank the view. Not observed: holding it must not redraw anything.
    private final class Held {
        private var image: NSImage?
        func keep(_ image: NSImage) -> NSImage {
            self.image = image
            return image
        }
    }

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    /// A soft grey wash with the glyph, reading as a deliberate blank cover in light and dark.
    private func placeholder(size: CGSize) -> some View {
        LinearGradient(
            colors: [Color(nsColor: .systemGray).opacity(0.22), Color(nsColor: .systemGray).opacity(0.38)],
            startPoint: .top,
            endPoint: .bottom
        )
        .overlay {
            Image(systemName: symbol)
                .font(.system(size: max(10, min(size.width, size.height) * 0.32), weight: .medium))
                .foregroundStyle(.white.opacity(0.85))
                .shadow(color: .black.opacity(0.08), radius: 1, y: 0.5)
        }
    }
}

extension Artwork {
    /// `cover`, telling the artwork its size so it does not have to measure it.
    func cover(_ size: CGFloat? = nil, radius: CGFloat = 8) -> some View {
        var sized = self
        sized.size = size
        return sized.modifier(CoverShape(size: size, radius: radius))
    }
}

extension View {
    /// A square cover with the continuous corners and hairline edge macOS uses for album art.
    func cover(_ size: CGFloat? = nil, radius: CGFloat = 8) -> some View {
        modifier(CoverShape(size: size, radius: radius))
    }
}

private struct CoverShape: ViewModifier {
    let size: CGFloat?
    let radius: CGFloat

    @ViewBuilder
    func body(content: Content) -> some View {
        if let size {
            shaped(content.frame(width: size, height: size))
        } else {
            shaped(content.aspectRatio(1, contentMode: .fit))
        }
    }

    @ViewBuilder
    private func shaped<C: View>(_ square: C) -> some View {
        if radius >= 500 {
            square
                .clipShape(.circle)
                .overlay {
                    Circle().strokeBorder(.primary.opacity(0.08), lineWidth: 0.5)
                }
        } else {
            square
                .clipShape(.rect(cornerRadius: radius, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: radius, style: .continuous)
                        .strokeBorder(.primary.opacity(0.08), lineWidth: 0.5)
                }
        }
    }
}
