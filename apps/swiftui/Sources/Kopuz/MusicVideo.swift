import AppKit
import AVFoundation
import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

extension Track {
    var cut: Kopuz_V1_TrackVersion? {
        guard hasCounterpart else { return nil }
        switch counterpart.version {
        case .video: return .song
        case .song: return .video
        default: return nil
        }
    }
}

struct CutPicker: View {
    private var daemon: Daemon { .shared }

    var body: some View {
        if daemon.capabilities.musicVideos, let cut = daemon.track?.cut {
            Picker("Version", selection: Binding(get: { cut }, set: { daemon.setVersion($0) })) {
                Text(fluent("track_version_song")).tag(Kopuz_V1_TrackVersion.song)
                Text(fluent("track_version_video")).tag(Kopuz_V1_TrackVersion.video)
            }
            .labelsHidden()
            .pickerStyle(.segmented)
            .controlSize(.regular)
            .fixedSize()
            .disabled(daemon.loading)
            .overlay(alignment: .trailing) {
                if daemon.loading {
                    ProgressView()
                        .controlSize(.mini)
                        .offset(x: 22)
                }
            }
            .frame(height: 36)
            .help("Switch between song and video")
        }
    }
}

/// The player owns sound and transport. AVFoundation only displays the matching picture.
struct MusicVideo: View {
    let key: String
    let bounds: CGSize
    var artwork: Kopuz_V1_ArtworkRef? = nil
    @State private var pictureSize = CGSize(width: 16, height: 9)
    private var daemon: Daemon { .shared }
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @State private var player = AVQueuePlayer()
    @State private var layer = AVPlayerLayer()
    @State private var waitingForPicture = true
    @State private var failure: String?
    @State private var retry = 0

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    private struct LoadKey: Equatable {
        let key: String
        let connected: Bool
        let retry: Int
    }

    static func fittedSize(_ picture: CGSize, in bounds: CGSize) -> CGSize {
        AVMakeRect(aspectRatio: picture, insideRect: CGRect(origin: .zero, size: bounds)).size
    }

    var body: some View {
        let size = Self.fittedSize(pictureSize, in: bounds)
        let coverSide = min(bounds.width, bounds.height)
        let cornerRadius = min(max(coverSide * 0.025, 10), 16)
        ZStack {
            if waitingForPicture || failure != nil {
                Artwork(ref: artwork, hq: true, size: coverSide)
                    .cover(coverSide, radius: cornerRadius)
                    .overlay {
                        Color.black.opacity(0.48)
                            .clipShape(.rect(cornerRadius: cornerRadius, style: .continuous))
                    }
            }
            if let failure {
                VStack(spacing: 10) {
                    Image(systemName: "video.slash")
                        .font(.title2)
                        .foregroundStyle(.white.opacity(0.88))
                    Text(failure)
                        .font(.callout)
                        .foregroundStyle(.white)
                        .multilineTextAlignment(.center)
                        .lineLimit(3)
                    HStack(spacing: 8) {
                        Button("Retry") { retry += 1 }
                            .buttonStyle(.plain)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(Color.black.opacity(0.86))
                            .padding(.horizontal, 12)
                            .frame(height: 24)
                            .background(Color.white.opacity(0.92), in: .capsule)
                        Button("Switch to Song") { daemon.setVersion(.song) }
                            .chromeButton()
                            .controlSize(.regular)
                    }
                }
                .padding(16)
                .frame(maxWidth: max(bounds.width - 16, 220))
            } else {
                PictureLayer(layer: layer)
                    .frame(width: size.width, height: size.height)
                    .clipShape(.rect(cornerRadius: cornerRadius, style: .continuous))
                    .opacity(waitingForPicture ? 0 : 1)
                    .animation(reduceMotion ? nil : .easeOut(duration: 0.2), value: waitingForPicture)
                    .accessibilityLabel("Music video")
                if waitingForPicture {
                    VStack(spacing: 8) {
                        ProgressView()
                            .controlSize(.regular)
                            .tint(.white)
                        Text(daemon.connected ? "Loading video…" : "Waiting for connection…")
                            .font(.callout)
                            .foregroundStyle(.white.opacity(0.9))
                            .multilineTextAlignment(.center)
                            .lineLimit(2)
                    }
                    .padding(16)
                    .frame(maxWidth: max(coverSide - 16, 180))
                }
            }
        }
        .frame(width: bounds.width, height: bounds.height)
        .task(id: LoadKey(key: key, connected: daemon.connected, retry: retry)) {
            await follow()
        }
    }

    private func follow() async {
        failure = nil
        waitingForPicture = true
        guard daemon.connected, let api = daemon.api else { return }
        layer.player = player
        layer.videoGravity = .resizeAspect
        let session = VideoSession(api: api, key: key, player: player)
        defer { session.close() }
        do {
            try await session.prepare()
            while !Task.isCancelled {
                if layer.isReadyForDisplay {
                    let native = player.currentItem?.presentationSize ?? .zero
                    let resolved = (native.width > 0 && native.height > 0) ? native : layer.videoRect.size
                    if resolved.width > 0, resolved.height > 0 {
                        let oldAspect = pictureSize.width / max(pictureSize.height, 1)
                        let newAspect = resolved.width / resolved.height
                        if waitingForPicture || abs(oldAspect - newAspect) > 0.01 {
                            pictureSize = resolved
                        }
                        if waitingForPicture { waitingForPicture = false }
                    }
                }
                let playing = daemon.playing && !daemon.loading && Shell.shared.onScreen
                let latency = Double(daemon.outputLatencyMs) / 1000
                try await session.follow(
                    position: max(0, daemon.position() - latency),
                    rate: playing ? Float(daemon.speed) : 0
                )
                try await Task.sleep(for: .milliseconds(100))
            }
        } catch {
            if !Task.isCancelled { failure = Daemon.describe(error) }
        }
    }
}

private struct PictureLayer: NSViewRepresentable {
    let layer: AVPlayerLayer

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        view.layer = layer
        view.wantsLayer = true
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        if view.layer !== layer { view.layer = layer }
    }
}

/// DASH MP4s have a segment index near the front. Giving AVFoundation the whole
/// file makes it probe every fragment before it displays even the first picture.
struct VideoIndex {
    struct Segment {
        let start: Double
        let duration: Double
        let offset: UInt64
        let length: UInt64
    }

    let initialization: Data
    let segments: [Segment]

    func index(at time: Double) -> Int {
        segments.lastIndex { $0.start <= time } ?? 0
    }

    init?(_ bytes: Data, total: UInt64) {
        var needsMore = false
        self.init(bytes, total: total, needsMore: &needsMore)
    }

    init?(_ bytes: Data, total: UInt64, needsMore: inout Bool) {
        needsMore = false
        var cursor = 0
        func integer(_ width: Int) -> UInt64 {
            defer { cursor += width }
            return bytes[cursor..<(cursor + width)].reduce(0) { $0 << 8 | UInt64($1) }
        }
        var sawMovie = false
        while cursor + 8 <= bytes.count {
            let start = cursor
            var size = integer(4)
            let type = integer(4)
            if type == 0x6d646174 { return nil } // mdat, fall back to the whole file
            if size == 1 {
                guard cursor + 8 <= bytes.count else { needsMore = true; return nil }
                size = integer(8)
            }
            guard size >= UInt64(cursor - start), UInt64(start) <= total, size <= total - UInt64(start) else { return nil }
            guard size <= UInt64(bytes.count - start) else { needsMore = true; return nil }
            let end = start + Int(size)
            if type == 0x6d6f6f76 { sawMovie = true } // moov
            guard type == 0x73696478 else { cursor = end; continue } // sidx
            guard sawMovie, end - cursor >= 24 else { return nil }
            let version = integer(4) >> 24
            guard version <= 1, version == 0 || end - cursor >= 28 else { return nil }
            cursor += 4 // reference ID
            let scale = Double(integer(4))
            let width = version == 0 ? 4 : 8
            let earliest = integer(width)
            let skip = integer(width)
            guard scale > 0, total >= UInt64(end), skip <= total - UInt64(end) else { return nil }
            var offset = UInt64(end) + skip
            let count = Int(integer(4) & 0xffff)
            guard count > 0, count <= (end - cursor) / 12 else { return nil }
            var entries: [Segment] = []
            var time = Double(earliest) / scale
            for _ in 0..<count {
                let length = integer(4)
                let duration = Double(integer(4)) / scale
                let flags = integer(4)
                // Only independent, direct references can be presented as separate clips.
                guard flags & 0x80000000 != 0, length > 0, length <= 16 * 1024 * 1024,
                      length <= total - offset, duration > 0 else { return nil }
                entries.append(Segment(start: time, duration: duration, offset: offset, length: length))
                time += duration
                offset += length
            }
            initialization = Data(bytes.prefix(start))
            segments = entries
            return
        }
        needsMore = UInt64(bytes.count) < total
        return nil
    }
}

@MainActor
final class VideoSession {
    private let api: KopuzClient
    private let key: String
    private let player: AVQueuePlayer
    private var index: VideoIndex?
    private var queue: [(number: Int, item: AVPlayerItem, feed: VideoFeed)] = []
    private var lastSeek: ContinuousClock.Instant?
    private var lead = 0.0
    private var sleepActivity: NSObjectProtocol?

    init(api: KopuzClient, key: String, player: AVQueuePlayer) {
        self.api = api
        self.key = key
        self.player = player
        player.isMuted = true
        player.preventsDisplaySleepDuringVideoPlayback = true
    }

    private func setDisplayAwake(_ awake: Bool) {
        if awake {
            if sleepActivity == nil {
                sleepActivity = ProcessInfo.processInfo.beginActivity(
                    options: .idleDisplaySleepDisabled,
                    reason: "Playing music video"
                )
            }
        } else if let activity = sleepActivity {
            ProcessInfo.processInfo.endActivity(activity)
            sleepActivity = nil
        }
    }

    func prepare() async throws {
        var header = Data()
        var limit: UInt64 = 2 * 1024 * 1024
        var length: UInt64 = 65536
        // A non-indexed file or a source returning tiny ranges must not delay playback indefinitely.
        for _ in 0..<8 {
            guard header.count < limit else { return }
            let start = UInt64(header.count)
            let chunk = try await api.getVideo(.with {
                $0.key = key
                $0.start = start
                $0.length = min(length, limit - start)
            })
            try Task.checkCancellation()
            guard chunk.hasTotal, chunk.start == start, !chunk.data.isEmpty,
                  chunk.data.count <= limit - start else { return }
            limit = min(limit, chunk.total)
            header.append(chunk.data)
            var needsMore = false
            index = VideoIndex(header, total: chunk.total, needsMore: &needsMore)
            if !needsMore { return }
            length = min(limit, length * 2)
        }
    }

    func close() {
        setDisplayAwake(false)
        player.pause()
        player.removeAllItems()
        for entry in queue { entry.feed.cancel() }
        queue.removeAll()
    }

    private func append(_ number: Int) throws {
        guard let url = URL(string: "kopuz-video://picture/\(number).mp4") else { throw URLError(.badURL) }
        let segment = index?.segments[number]
        let feed = VideoFeed(api: api, key: key, initialization: index?.initialization, segment: segment)
        let asset = AVURLAsset(url: url)
        asset.resourceLoader.setDelegate(feed, queue: .main)
        let item = AVPlayerItem(asset: asset)
        if let segment {
            item.forwardPlaybackEndTime = CMTime(seconds: segment.duration, preferredTimescale: 60000)
        }
        player.insert(item, after: queue.last?.item)
        queue.append((number, item, feed))
    }

    func follow(position: Double, rate: Float) async throws {
        setDisplayAwake(rate > 0)
        let desired = index?.index(at: position) ?? 0
        while let first = queue.first, first.item !== player.currentItem {
            first.feed.cancel()
            queue.removeFirst()
        }
        if let current = queue.first, current.number != desired {
            let start = index?.segments[current.number].start ?? 0
            if current.number == desired + 1, start - position < 0.2 { return }
            if queue.dropFirst().first?.number == desired {
                player.advanceToNextItem()
                queue.removeFirst().feed.cancel()
            } else {
                close()
                setDisplayAwake(rate > 0)
            }
            lastSeek = nil
            lead = 0
        }
        if queue.isEmpty {
            // The sound can run a little past the picture; the last segment is not loaded again for it.
            if let last = index?.segments.last, position >= last.start + last.duration - 0.5 { return }
            try append(desired)
        }
        if let index, queue.count == 1, desired + 1 < index.segments.count {
            try append(desired + 1)
        }
        guard let current = queue.first else { return }
        if let error = current.feed.failure { throw error }
        let item = current.item
        if item.status == .failed { throw item.error ?? URLError(.cannotDecodeContentData) }
        if let index, position < index.segments[desired].start {
            player.pause()
            return
        }
        if player.rate != rate { player.rate = rate }
        guard item.status == .readyToPlay else { return }
        let local = position - (index?.segments[current.number].start ?? 0)
        let drift = item.currentTime().seconds - local
        guard abs(drift) > (rate > 0 ? 0.15 : 0.05) else { return }
        if rate > 0, let lastSeek, lastSeek.duration(to: .now) < .seconds(4), abs(drift) < 5 {
            lead = min(1, max(0, lead - drift))
        }
        lastSeek = .now
        let target = local + (rate > 0 ? lead : 0)
        let time = CMTime(seconds: target, preferredTimescale: 600)
        _ = await item.seek(to: time, toleranceBefore: .zero, toleranceAfter: .zero)
    }
}

/// AVFoundation can request the MP4 index at the end of a file before its first frame.
/// Keep each read bounded, even for a request through the end of the stream.
@MainActor
final class VideoFeed: NSObject, @preconcurrency AVAssetResourceLoaderDelegate {
    private let api: KopuzClient
    private let key: String
    private var reads: [ObjectIdentifier: Task<Void, Never>] = [:]

    private var clip: Task<Data, Error>?
    private(set) var failure: Error?

    init(api: KopuzClient, key: String, initialization: Data? = nil, segment: VideoIndex.Segment? = nil) {
        self.api = api
        self.key = key
        if let initialization, let segment {
            // The player can probe multiple ranges of one fragment. Fetch it only once.
            clip = Task {
                var bytes = initialization
                var offset = segment.offset
                let end = segment.offset + segment.length
                while offset < end {
                    try Task.checkCancellation()
                    let chunk = try await api.getVideo(.with {
                        $0.key = key
                        $0.start = offset
                        $0.length = Self.length(at: offset, end: end)
                    })
                    guard chunk.start == offset, !chunk.data.isEmpty,
                          UInt64(chunk.data.count) <= end - offset else { throw URLError(.badServerResponse) }
                    bytes.append(chunk.data)
                    offset += UInt64(chunk.data.count)
                }
                return bytes
            }
        }
    }

    func resourceLoader(_ loader: AVAssetResourceLoader, shouldWaitForLoadingOfRequestedResource request: AVAssetResourceLoadingRequest) -> Bool {
        let id = ObjectIdentifier(request)
        reads[id] = Task {
            defer { reads[id] = nil }
            do {
                try await serve(request)
                if !Task.isCancelled, !request.isCancelled { request.finishLoading() }
            } catch {
                if !Task.isCancelled, !request.isCancelled {
                    failure = error
                    request.finishLoading(with: error)
                }
            }
        }
        return true
    }

    func resourceLoader(_ loader: AVAssetResourceLoader, didCancel request: AVAssetResourceLoadingRequest) {
        reads.removeValue(forKey: ObjectIdentifier(request))?.cancel()
    }

    func cancel() {
        clip?.cancel()
        for read in reads.values { read.cancel() }
        reads.removeAll()
    }

    static func length(at offset: UInt64, end: UInt64) -> UInt64 {
        offset < end ? min(2 * 1024 * 1024, end - offset) : 0
    }

    private func serve(_ request: AVAssetResourceLoadingRequest) async throws {
        let data = request.dataRequest
        let info = request.contentInformationRequest
        var offset = UInt64(clamping: data?.currentOffset ?? 0)
        var end = data?.requestsAllDataToEndOfResource == true ? UInt64.max :
            UInt64(clamping: data?.requestedOffset ?? 0) + UInt64(clamping: data?.requestedLength ?? 1)
        if let clip {
            let bytes = try await clip.value
            try Task.checkCancellation()
            guard !request.isCancelled else { return }
            info?.contentType = UTType.mpeg4Movie.identifier
            info?.isByteRangeAccessSupported = true
            info?.contentLength = Int64(bytes.count)
            end = min(end, UInt64(bytes.count))
            if let data, offset < end { data.respond(with: bytes.subdata(in: Int(offset)..<Int(end))) }
            return
        }
        var described = info == nil
        while offset < end || !described {
            try Task.checkCancellation()
            let chunk = try await api.getVideo(.with {
                $0.key = key
                $0.start = offset
                $0.length = max(1, Self.length(at: offset, end: end))
            })
            try Task.checkCancellation()
            guard !request.isCancelled else { return }
            if let info, !described {
                let mime = String(chunk.contentType.prefix { $0 != ";" })
                info.contentType = (UTType(mimeType: mime) ?? .mpeg4Movie).identifier
                info.isByteRangeAccessSupported = true
                if chunk.hasTotal { info.contentLength = Int64(clamping: chunk.total) }
                described = true
            }
            if chunk.hasTotal { end = min(end, chunk.total) }
            guard let data, !chunk.data.isEmpty, offset < end else { break }
            guard chunk.start == offset else { throw URLError(.badServerResponse) }
            let bytes = chunk.data.prefix(Int(clamping: end - offset))
            data.respond(with: bytes)
            offset += UInt64(bytes.count)
        }
    }
}
