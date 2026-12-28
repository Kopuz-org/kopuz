import AppKit
import KopuzProto
import SwiftUI
import Synchronization

/// Covers from `GetArtwork` and remote HTTP thumbnails, cached by zero-allocation value keys in
/// bounded strong-reference LRU caches. ImageIO decodes run through a LIFO bounded utility queue
/// with synchronous lock-based cancellation so fast scrolling never stalls MainActor frames.
@MainActor
final class ArtworkStore {
    static let shared = ArtworkStore()

    /// The daemon's thumbnail edge; a cover drawn larger than this asks for the original.
    static let thumbnailPixels: CGFloat = 400
    /// Row and shelf covers bake rounded corners + hairline into the decoded CGImage and
    /// skip fade animations to eliminate per-row vector clipping and animation churn.
    static let bakedThumbnailMaxPoints: CGFloat = 150
    /// Covers this small appear without a fade.
    static let rowThumbnailMaxPoints: CGFloat = 48

    private static let missingTTL: Duration = .seconds(120)
    private static let maxMissingEntries = 512

    private nonisolated static let limiter = LIFODecodeLimiter(limit: 4)
    private nonisolated static let decodeQueue = DispatchQueue(
        label: "moe.kopuz.artwork.decode",
        qos: .utility,
        attributes: .concurrent
    )

    private enum EntityKey: Hashable, Sendable {
        case track(String)
        case album(String)
        case playlist(String)
        case catalog(String)
        case station(String)
        case artistKey(String)
        case account(String)
        case url(URL)
        case none

        init(_ target: Kopuz_V1_ArtworkTarget) {
            switch target.entity {
            case .track(let key): self = .track(key)
            case .album(let id): self = .album(id)
            case .playlist(let id): self = .playlist(id)
            case .catalog(let id): self = .catalog(id)
            case .station(let id): self = .station(id)
            case .artistKey(let key): self = .artistKey(key)
            case .account(let id): self = .account(id)
            case nil: self = .none
            }
        }
    }

    private struct SourceKey: Hashable, Sendable {
        let entity: EntityKey
        let version: UInt64
        let full: Bool
    }

    /// Zero-allocation hashable cache key for decoded bitmaps.
    /// `bakedStyle`: `0` = raw, `-2` = square aspect-fill crop (AppKit table cells),
    /// `-1` = pre-baked circle + hairline, `> 0` = corner radius in half-points + hairline.
    private struct ImageKey: Hashable, Sendable {
        let source: SourceKey
        let bucket: Int
        let scaleX10: Int
        let bakedStyle: Int
        let darkHairline: Bool
    }

    private enum BakeMode: Sendable {
        case none
        case squareCrop(pixels: Int)
        case rounded(pixels: Int, radiusPixels: CGFloat, circle: Bool, darkHairline: Bool)
    }

    private enum FetchOutcome: Sendable {
        case bytes(Data)
        case empty
        case failed
    }

    private final class AtomicFlag: Sendable {
        private let state = Mutex(false)

        func set() {
            state.withLock { $0 = true }
        }

        var isSet: Bool {
            state.withLock { $0 }
        }

        /// Sets the flag and returns true only on the first caller.
        func testAndSet() -> Bool {
            state.withLock { current in
                if current { return false }
                current = true
                return true
            }
        }
    }

    /// Thread-safe shared fetch handle: `release()` cancels synchronously without spawning a Task.
    private nonisolated final class Fetch: Sendable {
        let task: Task<FetchOutcome, Never>
        private let waiters = Mutex(0)

        init(task: Task<FetchOutcome, Never>) {
            self.task = task
        }

        func acquire() {
            waiters.withLock { $0 += 1 }
        }

        func release() {
            let shouldCancel = waiters.withLock { count -> Bool in
                count -= 1
                return count <= 0
            }
            if shouldCancel { task.cancel() }
        }
    }

    /// Bounded LIFO decode limiter with synchronous lock-based cancellation (zero cancellation Tasks).
    private final class LIFODecodeLimiter: Sendable {
        private struct State: Sendable {
            var running = 0
            var waiters: [(id: UInt64, continuation: CheckedContinuation<Bool, Never>)] = []
            var nextID: UInt64 = 1
        }

        private let limit: Int
        private let state = Mutex(State())

        init(limit: Int) { self.limit = limit }

        func acquire() async -> Bool {
            if Task.isCancelled { return false }
            let queuedID: UInt64? = state.withLock { s in
                if s.running < limit {
                    s.running += 1
                    return nil
                }
                let id = s.nextID
                s.nextID &+= 1
                return id
            }
            guard let id = queuedID else { return true }

            return await withTaskCancellationHandler {
                await withCheckedContinuation { continuation in
                    let immediate: Bool? = state.withLock { s in
                        if Task.isCancelled { return false }
                        if s.running < limit {
                            s.running += 1
                            return true
                        }
                        s.waiters.append((id, continuation))
                        return nil
                    }
                    if let immediate { continuation.resume(returning: immediate) }
                }
            } onCancel: {
                let cancelled = state.withLock { s -> CheckedContinuation<Bool, Never>? in
                    guard let index = s.waiters.firstIndex(where: { $0.id == id }) else { return nil }
                    return s.waiters.remove(at: index).continuation
                }
                cancelled?.resume(returning: false)
            }
        }

        func release() {
            let next = state.withLock { s -> CheckedContinuation<Bool, Never>? in
                if !s.waiters.isEmpty {
                    // LIFO: prioritize the most recently scrolled-in visible covers.
                    return s.waiters.removeLast().continuation
                }
                s.running = max(0, s.running - 1)
                return nil
            }
            next?.resume(returning: true)
        }
    }

    /// Bounded O(1) strong-reference LRU cache so long scrolls never flicker from premature eviction.
    private final class LRUCache<Key: Hashable, Value> {
        private final class Node {
            let key: Key
            var value: Value
            var cost: Int
            var prev: Node?
            var next: Node?

            init(key: Key, value: Value, cost: Int) {
                self.key = key
                self.value = value
                self.cost = cost
            }
        }

        private let countLimit: Int
        private let costLimit: Int
        private var map: [Key: Node] = [:]
        private var head: Node?
        private var tail: Node?
        private var totalCost = 0

        init(countLimit: Int, costLimit: Int) {
            self.countLimit = countLimit
            self.costLimit = costLimit
            map.reserveCapacity(min(countLimit, 256))
        }

        func object(forKey key: Key) -> Value? {
            guard let node = map[key] else { return nil }
            moveToHead(node)
            return node.value
        }

        func setObject(_ value: Value, forKey key: Key, cost: Int) {
            let clampedCost = max(0, cost)
            if let existing = map[key] {
                totalCost += clampedCost - existing.cost
                existing.value = value
                existing.cost = clampedCost
                moveToHead(existing)
            } else {
                let node = Node(key: key, value: value, cost: clampedCost)
                map[key] = node
                totalCost += clampedCost
                insertAtHead(node)
            }
            evictIfNeeded()
        }

        private func insertAtHead(_ node: Node) {
            node.prev = nil
            node.next = head
            head?.prev = node
            head = node
            if tail == nil { tail = node }
        }

        private func moveToHead(_ node: Node) {
            guard head !== node else { return }
            remove(node)
            insertAtHead(node)
        }

        private func remove(_ node: Node) {
            let prev = node.prev
            let next = node.next
            if let prev { prev.next = next } else { head = next }
            if let next { next.prev = prev } else { tail = prev }
            node.prev = nil
            node.next = nil
        }

        private func evictIfNeeded() {
            while (map.count > countLimit || totalCost > costLimit), let victim = tail {
                remove(victim)
                map.removeValue(forKey: victim.key)
                totalCost -= victim.cost
            }
        }
    }

    private let sources = LRUCache<SourceKey, Data>(countLimit: 400, costLimit: 96 << 20)
    private let images = LRUCache<ImageKey, NSImage>(countLimit: 1200, costLimit: 192 << 20)
    private var pending: [SourceKey: Fetch] = [:]
    /// Covers confirmed absent by the daemon or HTTP 404/410 (never transient transport errors).
    private var missing: [SourceKey: ContinuousClock.Instant] = [:]

    static func bucket(for pixels: CGFloat) -> Int {
        max(32, Int((pixels / 32).rounded(.up)) * 32)
    }

    private static var tableThumbnailScale: CGFloat {
        max(1, NSScreen.main?.backingScaleFactor ?? 2)
    }

    /// Zero-allocation fast lookup for AppKit table cells (e.g. `SongsTable`), returning a square
    /// center-cropped Retina `NSImage` sized in points.
    func cachedNSImage(for ref: Kopuz_V1_ArtworkRef, pixels: Int) -> NSImage? {
        let px = CGFloat(max(1, pixels))
        let (_, imageKey, _) = Self.makeKeys(
            for: ref, hq: false, pixels: px, scale: Self.tableThumbnailScale,
            bakedRadius: nil, bakedCircle: false, squareCrop: true, darkHairline: false
        )
        return images.object(forKey: imageKey)
    }

    /// Async LIFO-prioritized square center-cropped Retina thumbnail fetch for AppKit table cells.
    func fetchNSImage(for ref: Kopuz_V1_ArtworkRef, pixels: Int) async -> NSImage? {
        guard !Task.isCancelled else { return nil }
        let px = CGFloat(max(1, pixels))
        let scale = Self.tableThumbnailScale
        let full = px > Self.thumbnailPixels
        let (sourceKey, imageKey, bucket) = Self.makeKeys(
            for: ref, hq: false, pixels: px, scale: scale,
            bakedRadius: nil, bakedCircle: false, squareCrop: true, darkHairline: false
        )
        if let image = images.object(forKey: imageKey) { return image }
        guard let data = await data(for: ref, full: full, key: sourceKey, api: Daemon.shared.api), !Task.isCancelled else { return nil }
        return await decodeAndCache(
            data: data,
            imageKey: imageKey,
            bucket: bucket,
            bakeMode: .squareCrop(pixels: Int(px.rounded())),
            scale: scale
        )
    }

    /// A daemon cover already decoded at this size, so a view coming back on screen draws at once.
    func cached(
        for ref: Kopuz_V1_ArtworkRef,
        hq: Bool,
        pixels: CGFloat,
        scale: CGFloat,
        bakedRadius: CGFloat? = nil,
        bakedCircle: Bool = false,
        darkHairline: Bool = false
    ) -> NSImage? {
        let (_, imageKey, _) = Self.makeKeys(
            for: ref, hq: hq, pixels: pixels, scale: scale,
            bakedRadius: bakedRadius, bakedCircle: bakedCircle, squareCrop: false, darkHairline: darkHairline
        )
        return images.object(forKey: imageKey)
    }

    /// An HTTP thumbnail already decoded at this size.
    func cached(
        for url: URL,
        pixels: CGFloat,
        scale: CGFloat,
        bakedRadius: CGFloat? = nil,
        bakedCircle: Bool = false,
        darkHairline: Bool = false
    ) -> NSImage? {
        let (_, imageKey, _) = Self.makeKeys(
            for: url, pixels: pixels, scale: scale,
            bakedRadius: bakedRadius, bakedCircle: bakedCircle, squareCrop: false, darkHairline: darkHairline
        )
        return images.object(forKey: imageKey)
    }

    func image(
        for ref: Kopuz_V1_ArtworkRef,
        hq: Bool,
        pixels: CGFloat,
        scale: CGFloat,
        api: KopuzClient?,
        bakedRadius: CGFloat? = nil,
        bakedCircle: Bool = false,
        darkHairline: Bool = false
    ) async -> NSImage? {
        let full = hq || pixels > Self.thumbnailPixels
        let (sourceKey, imageKey, bucket) = Self.makeKeys(
            for: ref, hq: hq, pixels: pixels, scale: scale,
            bakedRadius: bakedRadius, bakedCircle: bakedCircle, squareCrop: false, darkHairline: darkHairline
        )
        if let image = images.object(forKey: imageKey) { return image }
        guard let data = await data(for: ref, full: full, key: sourceKey, api: api), !Task.isCancelled else { return nil }
        let safeScale = max(1, scale)
        let mode: BakeMode = (bakedRadius != nil || bakedCircle)
            ? .rounded(
                pixels: Int(max(1, pixels.rounded())),
                radiusPixels: (bakedRadius ?? 0) * safeScale,
                circle: bakedCircle,
                darkHairline: darkHairline
            )
            : .none
        return await decodeAndCache(
            data: data,
            imageKey: imageKey,
            bucket: bucket,
            bakeMode: mode,
            scale: safeScale
        )
    }

    /// Fetches, downsamples, and caches a remote HTTP/HTTPS thumbnail without using `AsyncImage`.
    func image(
        for url: URL,
        pixels: CGFloat,
        scale: CGFloat,
        bakedRadius: CGFloat? = nil,
        bakedCircle: Bool = false,
        darkHairline: Bool = false
    ) async -> NSImage? {
        let (sourceKey, imageKey, bucket) = Self.makeKeys(
            for: url, pixels: pixels, scale: scale,
            bakedRadius: bakedRadius, bakedCircle: bakedCircle, squareCrop: false, darkHairline: darkHairline
        )
        if let image = images.object(forKey: imageKey) { return image }
        guard let data = await data(for: url, key: sourceKey), !Task.isCancelled else { return nil }
        let safeScale = max(1, scale)
        let mode: BakeMode = (bakedRadius != nil || bakedCircle)
            ? .rounded(
                pixels: Int(max(1, pixels.rounded())),
                radiusPixels: (bakedRadius ?? 0) * safeScale,
                circle: bakedCircle,
                darkHairline: darkHairline
            )
            : .none
        return await decodeAndCache(
            data: data,
            imageKey: imageKey,
            bucket: bucket,
            bakeMode: mode,
            scale: safeScale
        )
    }

    private static func makeKeys(
        for ref: Kopuz_V1_ArtworkRef,
        hq: Bool,
        pixels: CGFloat,
        scale: CGFloat,
        bakedRadius: CGFloat?,
        bakedCircle: Bool,
        squareCrop: Bool,
        darkHairline: Bool
    ) -> (source: SourceKey, image: ImageKey, bucket: Int) {
        let full = hq || pixels > Self.thumbnailPixels
        let source = SourceKey(entity: EntityKey(ref.target), version: ref.version, full: full)
        let bucket = Self.bucket(for: pixels)
        let bakedStyle = squareCrop ? -2 : (bakedCircle ? -1 : bakedRadius.map { max(1, Int(($0 * 2).rounded())) } ?? 0)
        let hasHairline = bakedStyle == -1 || bakedStyle > 0
        let imageKey = ImageKey(
            source: source,
            bucket: bakedStyle != 0 ? Int(max(1, pixels.rounded())) : bucket,
            scaleX10: Int((max(1, scale) * 10).rounded()),
            bakedStyle: bakedStyle,
            darkHairline: hasHairline ? darkHairline : false
        )
        return (source, imageKey, bucket)
    }

    private static func makeKeys(
        for url: URL,
        pixels: CGFloat,
        scale: CGFloat,
        bakedRadius: CGFloat?,
        bakedCircle: Bool,
        squareCrop: Bool,
        darkHairline: Bool
    ) -> (source: SourceKey, image: ImageKey, bucket: Int) {
        let source = SourceKey(entity: .url(url), version: 0, full: false)
        let bucket = Self.bucket(for: pixels)
        let bakedStyle = squareCrop ? -2 : (bakedCircle ? -1 : bakedRadius.map { max(1, Int(($0 * 2).rounded())) } ?? 0)
        let hasHairline = bakedStyle == -1 || bakedStyle > 0
        let imageKey = ImageKey(
            source: source,
            bucket: bakedStyle != 0 ? Int(max(1, pixels.rounded())) : bucket,
            scaleX10: Int((max(1, scale) * 10).rounded()),
            bakedStyle: bakedStyle,
            darkHairline: hasHairline ? darkHairline : false
        )
        return (source, imageKey, bucket)
    }

    private func decodeAndCache(
        data: Data,
        imageKey: ImageKey,
        bucket: Int,
        bakeMode: BakeMode,
        scale: CGFloat
    ) async -> NSImage? {
        let safeScale = max(1, scale)
        guard let cgImage = await Self.decode(
            data,
            pixels: CGFloat(bucket),
            bakeMode: bakeMode,
            scale: safeScale
        ), !Task.isCancelled else { return nil }
        let image = NSImage(
            cgImage: cgImage,
            size: NSSize(width: CGFloat(cgImage.width) / safeScale, height: CGFloat(cgImage.height) / safeScale)
        )
        let cost = cgImage.width * cgImage.height * 4
        images.setObject(image, forKey: imageKey, cost: cost)
        return image
    }

    private func data(for ref: Kopuz_V1_ArtworkRef, full: Bool, key: SourceKey, api: KopuzClient?) async -> Data? {
        await sharedFetch(key: key) {
            guard let api, let request = Self.request(for: ref.target, hq: full) else { return nil }
            return Task<FetchOutcome, Never> {
                do {
                    let bytes = try await api.getArtwork(request) { response in
                        var data = Data()
                        for try await chunk in response.messages {
                            try Task.checkCancellation()
                            data.append(chunk.data)
                        }
                        return data
                    }
                    return bytes.isEmpty ? .empty : .bytes(bytes)
                } catch {
                    return .failed
                }
            }
        }
    }

    private func data(for url: URL, key: SourceKey) async -> Data? {
        guard let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https" else { return nil }
        return await sharedFetch(key: key) {
            Task<FetchOutcome, Never> {
                do {
                    let (data, response) = try await URLSession.shared.data(from: url)
                    if let http = response as? HTTPURLResponse {
                        if http.statusCode == 404 || http.statusCode == 410 { return .empty }
                        guard (200..<300).contains(http.statusCode) else { return .failed }
                    }
                    return data.isEmpty ? .empty : .bytes(data)
                } catch {
                    return .failed
                }
            }
        }
    }

    private func sharedFetch(key: SourceKey, makeTask: () -> Task<FetchOutcome, Never>?) async -> Data? {
        guard !Task.isCancelled else { return nil }
        if let cached = sources.object(forKey: key) { return cached }
        let fetch: Fetch
        if let shared = pending[key], !shared.task.isCancelled {
            fetch = shared
        } else {
            if let since = missing[key] {
                if since.duration(to: .now) < Self.missingTTL { return nil }
                missing[key] = nil
            }
            guard let task = makeTask() else { return nil }
            fetch = Fetch(task: task)
            pending[key] = fetch
            Task {
                let outcome = await fetch.task.value
                if pending[key] === fetch { pending[key] = nil }
                switch outcome {
                case .bytes(let data):
                    sources.setObject(data, forKey: key, cost: data.count)
                    missing[key] = nil
                case .empty:
                    if !fetch.task.isCancelled { recordMissing(key) }
                case .failed:
                    break
                }
            }
        }
        fetch.acquire()
        let released = AtomicFlag()
        let outcome = await withTaskCancellationHandler {
            await fetch.task.value
        } onCancel: {
            if released.testAndSet() { fetch.release() }
        }
        if released.testAndSet() { fetch.release() }
        if case .bytes(let data) = outcome { return data }
        return nil
    }

    private func recordMissing(_ key: SourceKey) {
        if missing.count >= Self.maxMissingEntries {
            let now = ContinuousClock.now
            missing = missing.filter { $0.value.duration(to: now) < Self.missingTTL }
            if missing.count >= Self.maxMissingEntries { missing.removeAll(keepingCapacity: true) }
        }
        missing[key] = .now
    }

    private nonisolated static func decode(
        _ data: Data,
        pixels: CGFloat,
        bakeMode: BakeMode,
        scale: CGFloat
    ) async -> CGImage? {
        guard await limiter.acquire() else { return nil }
        let cancelled = AtomicFlag()
        let image: CGImage?
        if Task.isCancelled {
            image = nil
        } else {
            image = await withTaskCancellationHandler {
                await withCheckedContinuation { continuation in
                    decodeQueue.async {
                        if cancelled.isSet {
                            continuation.resume(returning: nil)
                            return
                        }
                        let raw = Self.resample(data, pixels: pixels)
                        guard let raw else {
                            continuation.resume(returning: nil)
                            return
                        }
                        switch bakeMode {
                        case .none:
                            continuation.resume(returning: raw)
                        case .squareCrop(let size):
                            continuation.resume(returning: Self.bakeSquare(raw, size: size))
                        case .rounded(let size, let radiusPixels, let circle, let darkHairline):
                            continuation.resume(returning: Self.bakeThumbnail(
                                raw,
                                size: size,
                                cornerRadius: radiusPixels,
                                circle: circle,
                                darkHairline: darkHairline,
                                scale: scale
                            ))
                        }
                    }
                }
            } onCancel: {
                cancelled.set()
            }
        }
        limiter.release()
        return image
    }

    /// Decode and shrink with ImageIO so the short edge covers `pixels`, preserving orientation.
    private nonisolated static func resample(_ data: Data, pixels: CGFloat) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(
            data as CFData,
            [kCGImageSourceShouldCache: false] as CFDictionary
        ) else { return nil }
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let width = (properties?[kCGImagePropertyPixelWidth] as? CGFloat) ?? pixels
        let height = (properties?[kCGImagePropertyPixelHeight] as? CGFloat) ?? pixels
        let short = max(1, min(width, height))
        let long = max(width, height)
        let edge = max(1, min(long, ceil(pixels * long / short)))
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: Int(edge),
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }

    /// Aspect-fill center-crops any landscape/portrait cover (e.g. 16:9 YouTube Music thumbnails)
    /// into an exact square bitmap for AppKit table cells that apply their own layer mask.
    private nonisolated static func bakeSquare(_ source: CGImage, size: Int) -> CGImage? {
        let edge = max(1, size)
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let ctx = CGContext(
                  data: nil,
                  width: edge,
                  height: edge,
                  bitsPerComponent: 8,
                  bytesPerRow: 0,
                  space: space,
                  bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
              ) else { return source }
        ctx.interpolationQuality = .high
        drawAspectFill(source, in: ctx, edge: CGFloat(edge))
        return ctx.makeImage() ?? source
    }

    /// Bakes square aspect-fill crop, Apple continuous rounded corners (or circle), and a
    /// Light/Dark-adaptive 0.5pt hairline into the decoded thumbnail bitmap.
    private nonisolated static func bakeThumbnail(
        _ source: CGImage,
        size: Int,
        cornerRadius: CGFloat,
        circle: Bool,
        darkHairline: Bool,
        scale: CGFloat
    ) -> CGImage? {
        let edge = max(1, size)
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let ctx = CGContext(
                  data: nil,
                  width: edge,
                  height: edge,
                  bitsPerComponent: 8,
                  bytesPerRow: 0,
                  space: space,
                  bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
              ) else { return source }

        let bounds = CGRect(x: 0, y: 0, width: edge, height: edge)
        let r = min(cornerRadius, CGFloat(edge) * 0.5)
        let clipPath: CGPath = circle
            ? CGPath(ellipseIn: bounds, transform: nil)
            : Path(roundedRect: bounds, cornerRadius: r, style: .continuous).cgPath

        ctx.addPath(clipPath)
        ctx.clip()
        ctx.interpolationQuality = .high
        drawAspectFill(source, in: ctx, edge: CGFloat(edge))

        let strokeWidth = max(0.5, 0.5 * scale)
        let insetRect = bounds.insetBy(dx: strokeWidth * 0.5, dy: strokeWidth * 0.5)
        let insetRadius = max(0, r - strokeWidth * 0.5)
        let strokePath: CGPath = circle
            ? CGPath(ellipseIn: insetRect, transform: nil)
            : Path(roundedRect: insetRect, cornerRadius: insetRadius, style: .continuous).cgPath
        ctx.addPath(strokePath)
        let strokeColor = darkHairline
            ? CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.10)
            : CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.09)
        ctx.setStrokeColor(strokeColor)
        ctx.setLineWidth(strokeWidth)
        ctx.strokePath()

        return ctx.makeImage() ?? source
    }

    private nonisolated static func drawAspectFill(_ source: CGImage, in ctx: CGContext, edge: CGFloat) {
        let srcW = CGFloat(source.width)
        let srcH = CGFloat(source.height)
        let fillScale = max(edge / max(1, srcW), edge / max(1, srcH))
        let drawW = srcW * fillScale
        let drawH = srcH * fillScale
        let drawRect = CGRect(
            x: (edge - drawW) * 0.5,
            y: (edge - drawH) * 0.5,
            width: drawW,
            height: drawH
        )
        ctx.draw(source, in: drawRect)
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

/// A cover (from daemon `ArtworkRef` or remote HTTP `URL`), or a native placeholder while loading.
struct Artwork: View {
    private enum Source: Hashable {
        case ref(Kopuz_V1_ArtworkRef, hq: Bool)
        case url(URL)
    }

    private struct LoadKey: Hashable {
        let source: Source?
        let bucket: Int
        let scale: CGFloat
        let darkHairline: Bool
    }

    private var daemon: Daemon { .shared }
    @Environment(\.displayScale) private var scale
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private let source: Source?
    let symbol: String
    let showsPlaceholder: Bool
    var size: CGFloat?
    /// Set by `Artwork.cover` for small thumbnails (`<= 48pt`) to pre-bake corners + hairline.
    fileprivate var bakedRadius: CGFloat?
    fileprivate var bakedCircle = false

    @State private var image: NSImage?
    @State private var shown: Source?
    @State private var imageBucket: Int = 0
    @State private var imageDarkHairline: Bool = false
    @State private var fading = false
    @State private var visible = true

    init(
        ref: Kopuz_V1_ArtworkRef?,
        symbol: String = "music.note",
        hq: Bool = false,
        showsPlaceholder: Bool = true,
        size: CGFloat? = nil
    ) {
        self.source = ref.map { .ref($0, hq: hq) }
        self.symbol = symbol
        self.showsPlaceholder = showsPlaceholder
        self.size = size
    }

    init(
        url: URL?,
        symbol: String = "music.note",
        showsPlaceholder: Bool = true,
        size: CGFloat? = nil
    ) {
        self.source = url.map(Source.url)
        self.symbol = symbol
        self.showsPlaceholder = showsPlaceholder
        self.size = size
    }

    private var isBakedThumbnail: Bool {
        bakedRadius != nil || bakedCircle
    }

    private var isSmallThumbnail: Bool {
        size.map { $0 <= ArtworkStore.rowThumbnailMaxPoints } ?? false
    }

    var body: some View {
        if let size {
            if isBakedThumbnail {
                drawing(CGSize(width: size, height: size))
            } else {
                drawing(CGSize(width: size, height: size))
                    .clipped()
            }
        } else {
            GeometryReader { proxy in drawing(proxy.size) }
                .clipped()
        }
    }

    private var darkHairline: Bool {
        isBakedThumbnail && colorScheme == .dark
    }

    private func drawing(_ size: CGSize) -> some View {
        let targetPixels = max(size.width, size.height) * scale
        let bucket = isBakedThumbnail ? Int(max(1, targetPixels.rounded())) : ArtworkStore.bucket(for: targetPixels)
        let dark = darkHairline
        let cached = source.flatMap { cachedImage(for: $0, pixels: targetPixels, darkHairline: dark) }
        let stateMatch = shown == source && image != nil && (!isBakedThumbnail || imageDarkHairline == dark)
        let drawn: NSImage? = if stateMatch && imageBucket >= bucket {
            image
        } else {
            cached ?? (shown == source ? image : nil)
        }
        let needsSync = (image != nil || shown != nil)
            && (shown != source || imageBucket < bucket || (isBakedThumbnail && imageDarkHairline != dark))
        let needsTask = fading || needsSync || (source != nil && drawn == nil)

        return Image(nsImage: drawn ?? Self.blank)
            .resizable()
            .interpolation(.medium)
            .scaledToFill()
            .frame(width: size.width, height: size.height)
            .opacity(visible || shown != source ? 1 : 0)
            .background {
                if drawn == nil || fading, showsPlaceholder {
                    placeholder(size: size)
                }
                if needsTask {
                    Color.clear
                        .task(id: LoadKey(source: source, bucket: bucket, scale: scale, darkHairline: dark)) {
                            await load(targetPixels: targetPixels, bucket: bucket, darkHairline: dark)
                        }
                }
            }
    }

    private func cachedImage(for source: Source, pixels: CGFloat, darkHairline: Bool) -> NSImage? {
        switch source {
        case .ref(let ref, let hq):
            ArtworkStore.shared.cached(
                for: ref, hq: hq, pixels: pixels, scale: scale,
                bakedRadius: bakedRadius, bakedCircle: bakedCircle, darkHairline: darkHairline
            )
        case .url(let url):
            ArtworkStore.shared.cached(
                for: url, pixels: pixels, scale: scale,
                bakedRadius: bakedRadius, bakedCircle: bakedCircle, darkHairline: darkHairline
            )
        }
    }

    private func load(targetPixels: CGFloat, bucket: Int, darkHairline: Bool) async {
        if fading || !visible {
            fading = false
            visible = true
        }
        guard let source else {
            if image != nil || shown != nil || imageBucket != 0 {
                image = nil
                shown = nil
                imageBucket = 0
                imageDarkHairline = false
            }
            return
        }
        guard targetPixels > 0 else { return }

        if let cached = cachedImage(for: source, pixels: targetPixels, darkHairline: darkHairline) {
            image = cached
            shown = source
            imageBucket = bucket
            imageDarkHairline = darkHairline
            return
        }

        let wasDrawn = shown == source && image != nil
        if shown != source {
            image = nil
            shown = nil
            imageBucket = 0
            imageDarkHairline = false
        }

        let loaded: NSImage? = switch source {
        case .ref(let ref, let hq):
            await ArtworkStore.shared.image(
                for: ref, hq: hq, pixels: targetPixels, scale: scale, api: daemon.api,
                bakedRadius: bakedRadius, bakedCircle: bakedCircle, darkHairline: darkHairline
            )
        case .url(let url):
            await ArtworkStore.shared.image(
                for: url, pixels: targetPixels, scale: scale,
                bakedRadius: bakedRadius, bakedCircle: bakedCircle, darkHairline: darkHairline
            )
        }
        guard !Task.isCancelled else { return }
        guard loaded != nil || shown != source else { return }

        // Skip fade animations for small row thumbnails (<= 48pt) to keep fast scrolling snappy.
        let fade = !isSmallThumbnail && !wasDrawn && loaded != nil && !reduceMotion && !ScrollActivity.active
        image = loaded
        shown = source
        imageBucket = loaded != nil ? bucket : 0
        imageDarkHairline = darkHairline
        fading = fade
        visible = !fade
        guard fade else { return }
        guard (try? await Task.sleep(for: .milliseconds(20))) != nil else {
            fading = false
            visible = true
            return
        }
        withAnimation(.easeOut(duration: 0.2)) { visible = true }
        guard (try? await Task.sleep(for: .milliseconds(220))) != nil else {
            fading = false
            visible = true
            return
        }
        fading = false
    }

    private static let blank = NSImage(size: NSSize(width: 1, height: 1))

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    @ViewBuilder
    private func placeholder(size: CGSize) -> some View {
        let glyph = Image(systemName: symbol)
            .font(.system(size: max(10, min(size.width, size.height) * 0.32), weight: .medium))
            .foregroundStyle(.secondary)
        if bakedCircle {
            Circle()
                .fill(.quaternary)
                .overlay { glyph }
                .overlay { Circle().strokeBorder(.primary.opacity(0.08), lineWidth: 0.5) }
        } else if let bakedRadius {
            RoundedRectangle(cornerRadius: bakedRadius, style: .continuous)
                .fill(.quaternary)
                .overlay { glyph }
                .overlay {
                    RoundedRectangle(cornerRadius: bakedRadius, style: .continuous)
                        .strokeBorder(.primary.opacity(0.08), lineWidth: 0.5)
                }
        } else {
            Rectangle().fill(.quaternary).overlay { glyph }
        }
    }
}

extension Artwork {
    private func withLayout(size: CGFloat?, bakedRadius: CGFloat?, bakedCircle: Bool) -> Artwork {
        var copy = self
        copy.size = size
        copy.bakedRadius = bakedRadius
        copy.bakedCircle = bakedCircle
        return copy
    }

    /// Applies explicit cover sizing and corner/hairline chrome. For small thumbnails (`<= 48pt`),
    /// corners and the 0.5pt hairline are baked directly into the decoded `CGImage`, eliminating
    /// per-row vector `.clipShape` and `.strokeBorder` layers.
    @ViewBuilder
    func cover(_ size: CGFloat? = nil, radius: CGFloat = 8, circle: Bool = false) -> some View {
        let resolvedSize = size ?? self.size
        if let resolvedSize, resolvedSize <= ArtworkStore.bakedThumbnailMaxPoints {
            withLayout(size: resolvedSize, bakedRadius: circle ? nil : radius, bakedCircle: circle)
                .frame(width: resolvedSize, height: resolvedSize)
        } else {
            withLayout(size: resolvedSize, bakedRadius: nil, bakedCircle: false)
                .modifier(CoverShape(size: resolvedSize, radius: radius, circle: circle))
        }
    }
}

extension View {
    /// Frames and clips a non-`Artwork` cover view (such as a mosaic) with matching cover chrome.
    /// Deliberately named `coverFrame` so placing `.overlay` before `.cover` on `Artwork` cannot
    /// silently fall back to `GeometryReader`.
    func coverFrame(_ size: CGFloat? = nil, radius: CGFloat = 8, circle: Bool = false) -> some View {
        modifier(CoverShape(size: size, radius: radius, circle: circle))
    }
}

private struct CoverShape: ViewModifier {
    let size: CGFloat?
    let radius: CGFloat
    let circle: Bool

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
        if circle {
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
