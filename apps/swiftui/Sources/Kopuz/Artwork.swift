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
    private var pending: [String: Task<Data?, Never>] = [:]
    /// Covers that came back empty, and when, so scrolling past them does not ask again at once.
    private var missing: [String: ContinuousClock.Instant] = [:]

    init() {
        sources.countLimit = 400
        images.countLimit = 800
    }

    /// A cover already decoded at this size, so a view coming back on screen draws it at once.
    func cached(for ref: Kopuz_V1_ArtworkRef, hq: Bool, pixels: CGFloat, scale: CGFloat) -> NSImage? {
        images.object(forKey: Self.key(for: ref, hq: hq, pixels: pixels, scale: scale).image)
    }

    private static func key(for ref: Kopuz_V1_ArtworkRef, hq: Bool, pixels: CGFloat, scale: CGFloat) -> (source: String, image: NSString, bucket: Int) {
        let full = hq || pixels > Self.thumbnailPixels
        let source = "\(ref.target)|\(ref.version)|\(full)"
        let bucket = Int((pixels / 32).rounded(.up)) * 32
        return (source, "\(source)|\(bucket)|\(scale)" as NSString, bucket)
    }

    func image(for ref: Kopuz_V1_ArtworkRef, hq: Bool, pixels: CGFloat, scale: CGFloat, api: KopuzClient?) async -> NSImage? {
        let full = hq || pixels > Self.thumbnailPixels
        let (source, key, bucket) = Self.key(for: ref, hq: hq, pixels: pixels, scale: scale)
        if let image = images.object(forKey: key) { return image }
        guard let data = await data(for: ref, full: full, key: source, api: api) else { return nil }
        let image = await Task.detached(priority: .userInitiated) {
            Self.resample(data, pixels: CGFloat(bucket), scale: scale)
        }.value
        if let image { images.setObject(image, forKey: key) }
        return image
    }

    private func data(for ref: Kopuz_V1_ArtworkRef, full: Bool, key: String, api: KopuzClient?) async -> Data? {
        if let data = sources.object(forKey: key as NSString) { return data as Data }
        if let task = pending[key] { return await task.value }
        if let since = missing[key], since.duration(to: .now) < .seconds(120) { return nil }
        guard let api, let request = Self.request(for: ref.target, hq: full) else { return nil }
        let task = Task<Data?, Never> {
            try? await api.getArtwork(request) { response in
                var data = Data()
                for try await chunk in response.messages {
                    data.append(chunk.data)
                }
                return data
            }
        }
        pending[key] = task
        let data = await task.value
        pending[key] = nil
        if let data, !data.isEmpty {
            sources.setObject(data as NSData, forKey: key as NSString)
            missing[key] = nil
        } else {
            missing[key] = .now
        }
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
    @State private var image: NSImage?
    @State private var shown: Kopuz_V1_ArtworkRef?
    @State private var pixels: CGFloat = 0

    var body: some View {
        GeometryReader { proxy in
            let needed = max(proxy.size.width, proxy.size.height) * scale
            let drawn = (shown == ref ? image : nil) ?? ref.flatMap {
                ArtworkStore.shared.cached(for: $0, hq: hq, pixels: max(needed, pixels), scale: scale)
            }
            ZStack {
                placeholder(size: proxy.size)
                if let drawn {
                    Image(nsImage: drawn)
                        .resizable()
                        .interpolation(.high)
                        .antialiased(true)
                        .scaledToFill()
                        .frame(width: proxy.size.width, height: proxy.size.height)
                        .transition(.opacity)
                }
            }
            .onChange(of: proxy.size, initial: true) { _, size in
                let needed = max(size.width, size.height) * scale
                if needed > pixels { pixels = needed }
            }
        }
        .clipped()
        .task(id: Load(ref: ref, bucket: Int(pixels / 32), scale: scale)) {
            guard let ref else {
                image = nil
                shown = nil
                return
            }
            guard pixels > 0 else { return }
            let wasDrawn = shown == ref && image != nil
                || ArtworkStore.shared.cached(for: ref, hq: hq, pixels: pixels, scale: scale) != nil
            let loaded = await ArtworkStore.shared.image(for: ref, hq: hq, pixels: pixels, scale: scale, api: daemon.api)
            guard !Task.isCancelled else { return }
            if loaded != nil || shown != ref {
                // Only a cover that arrives over the placeholder fades in; a cached or resized
                // one swaps without a flash.
                let fade = !wasDrawn && loaded != nil && !reduceMotion
                withAnimation(fade ? .easeOut(duration: 0.22) : nil) {
                    image = loaded
                    shown = ref
                }
            }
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

extension View {
    /// A square cover with the continuous corners and hairline edge macOS uses for album art.
    func cover(_ size: CGFloat? = nil, radius: CGFloat = 8) -> some View {
        self
            .aspectRatio(1, contentMode: .fit)
            .frame(width: size, height: size)
            .clipShape(.rect(cornerRadius: radius, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: radius, style: .continuous)
                    .strokeBorder(.primary.opacity(0.08), lineWidth: 0.5)
            }
    }
}
