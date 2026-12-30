import KopuzProto
import SwiftUI

/// What a play button plays, so it can tell whether that is what the player is on.
enum PlayTarget: Hashable {
    case album(String)
    case playlist(String)
    case artist(String)
    case genre(String)
    case station(String)
    case track(String)
    /// Songs the daemon gets as a plain list, so it names no container: a page's songs, a
    /// source's own album or playlist. Named by the page that plays them.
    case songs(String)
    case library(Kopuz_V1_TrackFilter)

    static func catalog(_ kind: Kopuz_V1_CatalogItemKind, _ id: String) -> Self {
        .songs("catalog\u{1F}\(kind.rawValue)\u{1F}\(id)")
    }
}

/// Which play button started what, and whether the player has caught up with it yet.
/// Views read `state(of:)`, which observes only the current song, the playing and loading flags,
/// the queue's context and the request in flight; nothing here follows the playhead.
@MainActor @Observable
final class Playback {
    static let shared = Playback()

    enum State { case idle, loading, playing, paused }

    private struct Request: Equatable {
        let id = UUID()
        let target: PlayTarget
        let shuffle: Bool
        let startQueueRevision: UInt64
        let startPlayerRev: UInt64
        var started = false
    }

    /// The click the daemon has not answered yet, or has answered but not started sound for.
    private var pending: Request?
    @ObservationIgnored private var replacements = 0
    /// The last plain list this app started, with its songs, so its page still knows it is playing.
    private(set) var list: (target: PlayTarget, keys: Set<String>)?
    @ObservationIgnored private var continuationTask: Task<Void, Never>?
    @ObservationIgnored private var pendingTimeout: Task<Void, Never>?
    private var daemon: Daemon { .shared }

    func isCurrent(_ target: PlayTarget) -> Bool {
        let context = daemon.context?.kind
        switch target {
        case .album(let id):
            if case .album(let album)? = context { return album.id == id }
            return false
        case .playlist(let id):
            if case .playlist(let playlist)? = context { return playlist.id == id }
            return false
        case .artist(let key):
            if case .artistKey(let artist)? = context { return artist == key }
            return false
        case .genre(let name):
            if case .genre(let genre)? = context { return genre.name == name }
            return false
        case .station(let id):
            if case .radio(let radio)? = context { return radio.stationID == id }
            return false
        case .track(let key):
            return !key.isEmpty && daemon.track?.key == key
        case .library(let filter):
            if case .filter(let active)? = context { return active == filter }
            return false
        case .songs:
            guard context == nil, let list, list.target == target, let key = daemon.track?.key else { return false }
            return list.keys.contains(key)
        }
    }

    /// The song a click is starting, for a table that reads its state once for every cell.
    var startingTrack: String? {
        if case .track(let key)? = pending?.target { return key }
        return nil
    }

    /// What `target`'s play button shows. A shuffle button only ever shows its own request.
    func state(of target: PlayTarget, shuffle: Bool = false) -> State {
        if let pending, pending.target == target {
            return pending.shuffle == shuffle ? .loading : .idle
        }
        guard !shuffle, isCurrent(target) else { return .idle }
        return daemon.playing ? .playing : .paused
    }

    /// Pause or resume `target` when the player is on it, else start it with `start`.
    func press(_ target: PlayTarget, start: () -> Void) {
        let resumable = daemon.state.phase == .playing || daemon.state.phase == .paused || daemon.loading
        if pending?.target != target, resumable, isCurrent(target), daemon.track != nil {
            daemon.toggle()
        } else {
            start()
        }
    }

    /// Something else replaced the queue, so a catalog page still loading must not add to it.
    /// Returns which replacement this is, for `restore`.
    @discardableResult
    func notifyQueueReplaced(by requestID: UUID? = nil) -> Int {
        replacements += 1
        let replacement = replacements
        guard requestID == nil || pending?.id != requestID else { return replacement }
        dropPending()
        list = nil
        return replacement
    }

    /// The daemon went away. It may still be playing `list`, so that waits for `revalidate`.
    func disconnected() {
        replacements += 1
        dropPending()
    }

    /// Forgets the list when the queue was replaced while the daemon was out of reach.
    func revalidate(_ queue: Kopuz_V1_QueueSnapshot?) {
        guard let list else { return }
        if queue?.stillHolds(list.keys) != true { self.list = nil }
    }

    private func dropPending() {
        continuationTask?.cancel()
        continuationTask = nil
        pending = nil
        pendingTimeout?.cancel()
        pendingTimeout = nil
    }

    /// The daemon refused `replacement`, so the page behind the old queue is still the one playing,
    /// unless something was started since.
    func restore(_ list: (target: PlayTarget, keys: Set<String>)?, after replacement: Int) {
        if replacements == replacement, self.list == nil, pending == nil { self.list = list }
    }

    /// Whether nothing else was started while `requestID` was loading what it plays.
    private func isLatest(_ requestID: UUID) -> Bool { pending?.id == requestID }

    func notifyDaemonStateChanged() {
        reconcilePending()
    }

    /// Play an album, playlist, artist or genre from the top.
    func play(_ target: PlayTarget, shuffle: Bool = false) {
        let context: Kopuz_V1_QueueContext
        switch target {
        case .album(let id): context = .album(id)
        case .playlist(let id): context = .playlist(id)
        case .artist(let key): context = .artist(key)
        case .genre(let name): context = .genre(name)
        case .library(let filter): context = .with { $0.filter = filter }
        case .station, .track, .songs: return
        }
        play(target, context, shuffle: shuffle)
    }

    func play(_ target: PlayTarget, _ context: Kopuz_V1_QueueContext, at index: Int? = nil, shuffle: Bool = false) {
        run(target, shuffle: shuffle) { [daemon] requestID in
            guard await daemon.start(context, at: index, shuffle: shuffle ? true : nil, playbackRequestID: requestID) else { return nil }
            if case .tracks(let tracks) = context.kind { return tracks.keys }
            return []
        }
    }

    /// A Shuffle button that plays a mix the source shuffles itself, so the queue is not shuffled again.
    func shuffle(_ target: PlayTarget, _ context: Kopuz_V1_QueueContext) {
        run(target, shuffle: true) { [daemon] requestID in
            await daemon.start(context, playbackRequestID: requestID) ? [] : nil
        }
    }

    /// Play `tracks` from `index`. `list` names the page they came from when `target` is one of
    /// its songs, so that page's own Play button follows too.
    /// With no `index` the daemon picks the row: the first, or a random one while shuffle is on.
    func play(_ target: PlayTarget, tracks: [Track], at index: Int? = nil, shuffle: Bool = false, list: PlayTarget? = nil) {
        let keys = tracks.map(\.key)
        run(target, shuffle: shuffle, list: list) { [daemon] requestID in
            await daemon.start(.tracks(tracks), at: index, shuffle: shuffle ? true : nil, playbackRequestID: requestID) ? keys : nil
        }
    }

    /// Play the songs of `list` from the row at `index`, spinning on that row until it sounds.
    /// When the queue already is this listing the row is jumped to, so shuffle re-pins around it
    /// instead of the queue starting over.
    func play(row index: Int, of tracks: [Track], in list: PlayTarget) {
        guard tracks.indices.contains(index) else { return }
        play(list, from: (index, tracks[index].key)) { tracks }
    }

    /// Play every song `load` reads for `list`, for a page that shows only the first of them: from
    /// `row`, or from the top.
    func play(
        _ list: PlayTarget,
        from row: (index: Int, key: String)? = nil,
        shuffle: Bool = false,
        load: @escaping @MainActor () async -> [Track]?
    ) {
        run(row.map { .track($0.key) } ?? list, shuffle: shuffle, list: list) { [weak self, daemon] requestID in
            guard let tracks = await load(), !tracks.isEmpty, self?.isLatest(requestID) == true else { return nil }
            let keys = tracks.map(\.key)
            guard let row else {
                return await daemon.start(.tracks(tracks), shuffle: shuffle ? true : nil, playbackRequestID: requestID) ? keys : nil
            }
            let same = keys.indices.contains(row.index) && keys[row.index] == row.key
            guard let index = same ? row.index : keys.firstIndex(of: row.key) else { return nil }
            let queue = try? await daemon.api?.getQueueSnapshot(.init())
            guard self?.isLatest(requestID) == true else { return nil }
            if let queue, queue.holds(keys) {
                let done = await daemon.perform { try await $0.editQueue(.with {
                    $0.jumpPhysical = .with { $0.index = UInt32(index) }
                }) }
                return done == nil ? nil : keys
            }
            return await daemon.start(.tracks(tracks), at: index, playbackRequestID: requestID) ? keys : nil
        }
    }

    /// A song a source lists: its station where the source mixes one, though never from an episode.
    func playSong(_ item: Kopuz_V1_CatalogItem) {
        guard item.hasTrack else { return }
        playSong(item.track, radio: daemon.capabilities.trackRadio && item.kind != .episode)
    }

    /// One song from a source's shelf or a search: the station the source mixes from it when
    /// `radio` says it does, else the song alone.
    func playSong(_ track: Track, radio: Bool) {
        let target = PlayTarget.track(track.key)
        press(target) {
            run(target, shuffle: false) { [daemon] requestID in
                await daemon.start(radio ? .trackRadio(track.key) : .tracks([track]), at: 0, playbackRequestID: requestID) ? [] : nil
            }
        }
    }

    /// Play an album, playlist, artist or genre from its song at `index`, one of `tracks`. A playlist
    /// waits for `ready`, which says whether the daemon has it as `tracks` lists it.
    func play(
        row index: Int,
        of tracks: [Track],
        from context: Kopuz_V1_QueueContext,
        at position: Int? = nil,
        ready: @escaping @MainActor () async -> Bool = { true }
    ) {
        guard tracks.indices.contains(index) else { return }
        guard case .playlist = context.kind else {
            play(.track(tracks[index].key), context, at: position ?? index)
            return
        }
        run(.track(tracks[index].key), shuffle: false) { [weak self, daemon] requestID in
            guard await ready(), self?.isLatest(requestID) == true else { return nil }
            let queue = daemon.context == context ? try? await daemon.api?.getQueueSnapshot(.init()) : nil
            guard self?.isLatest(requestID) == true else { return nil }
            if let queue, queue.matches(context, tracks: tracks) {
                let done = await daemon.perform { try await $0.editQueue(.with {
                    $0.jumpPhysical = .with { $0.index = UInt32(index) }
                }) }
                return done == nil ? nil : []
            }
            return await daemon.start(context, at: position ?? index, playbackRequestID: requestID) ? [] : nil
        }
    }

    /// Play a source's album or playlist: its songs as the source lists them.
    func playCatalog(kind: Kopuz_V1_CatalogItemKind, id: String, shuffle: Bool = false) {
        let target = PlayTarget.catalog(kind, id)
        continuationTask?.cancel()
        continuationTask = nil
        run(target, shuffle: shuffle) { [weak self, daemon] requestID in
            guard let detail = await daemon.perform({ try await $0.getCatalogDetail(.with {
                $0.kind = kind
                $0.id = id
            }) }), self?.isLatest(requestID) == true else { return nil }
            guard !detail.tracks.isEmpty else {
                daemon.raise(Notice(level: .error, text: String(localized: "Nothing to Play")))
                return nil
            }
            guard await daemon.start(.tracks(detail.tracks), shuffle: shuffle ? true : nil, playbackRequestID: requestID) else { return nil }
            guard self?.isLatest(requestID) == true else { return nil }
            let keys = detail.tracks.map(\.key)
            self?.list = (target, Set(keys))
            // The rest of a long album or playlist follows in the background while page 1 plays.
            if detail.hasContinuation, !detail.continuation.isEmpty {
                let firstToken = detail.continuation
                self?.continuationTask = Task { [weak self] in
                    var continuation: String? = firstToken
                    while let token = continuation, !Task.isCancelled {
                        guard let self, self.list?.target == target else { return }
                        guard let next = await daemon.perform({ try await $0.getCatalogDetail(.with {
                            $0.kind = kind
                            $0.id = id
                            $0.continuation = token
                        }) }), !Task.isCancelled else { break }
                        guard self.list?.target == target else { return }
                        if !next.tracks.isEmpty {
                            _ = await daemon.perform { try await $0.setQueue(.with {
                                $0.mode = .append
                                $0.context = .tracks(next.tracks)
                            }) }
                            if self.list?.target == target {
                                self.list?.keys.formUnion(next.tracks.map(\.key))
                            }
                        }
                        continuation = next.hasContinuation && next.continuation != token ? next.continuation : nil
                    }
                }
            }
            return keys
        }
    }

    /// Show `target` as loading until the player changes, the daemon refuses, or it times out.
    private func run(
        _ target: PlayTarget,
        shuffle: Bool,
        list: PlayTarget? = nil,
        _ start: @escaping @MainActor (UUID) async -> [String]?
    ) {
        continuationTask?.cancel()
        continuationTask = nil
        pendingTimeout?.cancel()
        pendingTimeout = nil
        let request = Request(
            target: target,
            shuffle: shuffle,
            startQueueRevision: daemon.queueRevision,
            startPlayerRev: daemon.state.rev
        )
        pending = request
        replacements += 1
        let listTarget = list ?? target
        Task {
            let keys = await start(request.id)
            guard pending?.id == request.id else { return }
            guard let keys else {
                pending = nil
                return
            }
            if !keys.isEmpty {
                if self.list?.target == listTarget {
                    self.list?.keys.formUnion(keys)
                } else {
                    self.list = (listTarget, Set(keys))
                }
            } else {
                self.list = nil
            }
            pending?.started = true
            reconcilePending()
            guard pending?.id == request.id else { return }
            armTimeout(for: request.id)
        }
    }

    private func armTimeout(for requestID: UUID) {
        pendingTimeout?.cancel()
        pendingTimeout = Task { [weak self] in
            try? await Task.sleep(for: .seconds(20))
            guard let self, !Task.isCancelled, self.pending?.id == requestID else { return }
            self.pending = nil
            self.pendingTimeout = nil
        }
    }

    private func reconcilePending() {
        guard let request = pending, request.started else { return }
        let advanced = daemon.state.rev > request.startPlayerRev
        let queueMoved = daemon.queueRevision != request.startQueueRevision
        if (advanced || isCurrent(request.target) || (queueMoved && daemon.track != nil)) && !daemon.loading {
            pending = nil
            pendingTimeout?.cancel()
            pendingTimeout = nil
        }
    }
}

/// The glyph a play button shows: a spinner while its target starts, pause while it plays.
struct PlayGlyph: View {
    let state: Playback.State
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    var body: some View {
        if state == .loading {
            Image(systemName: "progress.indicator")
                .symbolEffect(.variableColor.iterative, isActive: !reduceMotion)
                .accessibilityLabel("Loading")
        } else {
            Image(systemName: state == .playing ? "pause.fill" : "play.fill")
                .contentTransition(reduceMotion ? .identity : .symbolEffect(.replace))
        }
    }

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }
}

/// The moving bars on the song or station that plays. Core Animation runs them in the render
/// server; a repeating symbol effect redraws on the main thread every frame, and scrolling
/// stutters for as long as music plays.
struct PlayingBars: NSViewRepresentable {
    let animating: Bool
    var color: Color = .white
    var size: CGFloat = 13

    func makeNSView(context: Context) -> BarsView { BarsView() }

    func updateNSView(_ view: BarsView, context: Context) {
        view.update(color: color.resolve(in: context.environment).cgColor, animating: animating)
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: BarsView, context: Context) -> CGSize? {
        CGSize(width: size, height: size)
    }

    final class BarsView: NSView {
        private static let rest: [CGFloat] = [0.45, 0.9, 0.6, 0.75]
        private static let periods: [Double] = [0.52, 0.44, 0.61, 0.48]
        private let bars = rest.map { _ in CALayer() }
        private var animating = false

        override init(frame: NSRect) {
            super.init(frame: frame)
            wantsLayer = true
            for bar in bars { layer?.addSublayer(bar) }
            setAccessibilityHidden(true)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) { nil }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        func update(color: CGColor, animating: Bool) {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            for bar in bars { bar.backgroundColor = color }
            CATransaction.commit()
            guard animating != self.animating else { return }
            self.animating = animating
            animate()
        }

        override func layout() {
            super.layout()
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            let slot = bounds.width / CGFloat(bars.count)
            for (index, bar) in bars.enumerated() {
                bar.bounds = CGRect(x: 0, y: 0, width: slot * 0.6, height: bounds.height * Self.rest[index])
                bar.position = CGPoint(x: slot * (CGFloat(index) + 0.5), y: bounds.midY)
                bar.cornerRadius = slot * 0.3
            }
            CATransaction.commit()
        }

        /// Leaving the window drops a layer's animations.
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            animate()
        }

        private func animate() {
            for (index, bar) in bars.enumerated() {
                bar.removeAnimation(forKey: "bars")
                guard animating, window != nil else { continue }
                let animation = CABasicAnimation(keyPath: "transform.scale.y")
                animation.fromValue = 0.4
                animation.toValue = 1 / Self.rest[index]
                animation.duration = Self.periods[index]
                animation.autoreverses = true
                animation.repeatCount = .infinity
                animation.isRemovedOnCompletion = false
                animation.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
                animation.preferredFrameRateRange = CAFrameRateRange(minimum: 15, maximum: 30, preferred: 30)
                bar.add(animation, forKey: "bars")
            }
        }
    }
}

/// "Play", "Pause" or "Play" with a spinner, for a labelled play button.
struct PlayLabel: View {
    let state: Playback.State

    var body: some View {
        Label {
            Text(state == .playing ? "Pause" : "Play")
        } icon: {
            PlayGlyph(state: state)
        }
    }
}

extension Playback.State {
    var help: LocalizedStringKey {
        switch self {
        case .playing: "Pause"
        case .paused: "Resume"
        case .loading: "Loading"
        case .idle: "Play"
        }
    }
}

extension Kopuz_V1_QueueSnapshot {
    func matches(_ source: Kopuz_V1_QueueContext, tracks: [Track]) -> Bool {
        hasContext && context == source && holds(tracks.map(\.key))
    }

    /// Whether this is still the plain list of `keys`, whatever was queued after it.
    func stillHolds(_ keys: Set<String>) -> Bool {
        !hasContext && !keys.isEmpty && keys.isSubset(of: items.map(\.key))
    }

    var physicalIndex: Int? {
        guard hasPosition, items.indices.contains(Int(position)) else { return nil }
        let row = shuffleOrder.count == items.count ? Int(shuffleOrder[Int(position)]) : Int(position)
        return items.indices.contains(row) ? row : nil
    }

    /// Whether the queue is exactly `keys`, in the listing's own order however shuffle plays it.
    func holds(_ keys: [String]) -> Bool {
        guard !items.isEmpty, items.count == keys.count else { return false }
        // Items come in play order; the shuffle order maps each back to its row in the listing.
        let shuffled = shuffleOrder.count == items.count
        return items.enumerated().allSatisfy { at, item in
            let row = shuffled ? Int(shuffleOrder[at]) : at
            return keys.indices.contains(row) && keys[row] == item.key
        }
    }
}
