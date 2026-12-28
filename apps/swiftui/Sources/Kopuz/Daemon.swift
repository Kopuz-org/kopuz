import AppKit
import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2
import KopuzProto
import Observation
import QuartzCore
import SwiftUI

typealias KopuzClient = Kopuz_V1_Kopuz.Client<HTTP2ClientTransport.Posix>
typealias Track = Kopuz_V1_TrackInfo
typealias Album = Kopuz_V1_AlbumInfo
typealias Artist = Kopuz_V1_ArtistInfo
typealias Playlist = Kopuz_V1_PlaylistInfo
typealias Source = Kopuz_V1_SourceInfo

/// The one connection to kopuzd: finds its socket, starts it when nothing answers, and follows the
/// event stream. Views read daemon state from here, call `api` for pages, and send every command
/// through it.
@MainActor
@Observable
final class Daemon {
    static let shared = Daemon()

    enum ConnectionPhase: Equatable {
        case starting
        case reconnecting
        case protocolMismatch(daemon: UInt32, app: UInt32)
        case failed
    }

    private(set) var connected = false
    private(set) var connectionPhase: ConnectionPhase = .starting
    private(set) var sourcesLoaded = false
    private(set) var sourcesError: String?
    private(set) var status = ""
    /// The daemon's last player state. Views read the fields below instead, which change only
    /// when their own value does, so a volume step does not redraw every song row.
    @ObservationIgnored private(set) var state = Kopuz_V1_PlayerState()
    private(set) var track: Track?
    private(set) var external: Kopuz_V1_ExternalPlayback?
    /// Where the daemon's own player sends audio now; nil while it plays elsewhere through `external`.
    private(set) var output: Kopuz_V1_OutputRoute?
    /// Optimistic, like the other frontends: a track that is loading already shows the pause glyph.
    private(set) var playing = false
    /// The daemon is fetching or opening the current song and no sound has started yet.
    private(set) var loading = false
    /// The album, playlist, artist, genre or station the queue was built from; nil for a list of songs.
    private(set) var context: Kopuz_V1_QueueContext?
    private(set) var volume: Float = 0
    private(set) var muted = false
    private(set) var shuffle = false
    private(set) var loop: Kopuz_V1_LoopMode = .none
    private(set) var queueIndex: UInt32?
    private(set) var queueLength: UInt32 = 0
    private(set) var favorites: Set<String> = []
    private(set) var sources: [Source] = []
    private(set) var playlists: [Playlist] = []
    private(set) var folders: [Kopuz_V1_PlaylistFolderInfo] = []
    /// Bumped per table when the daemon says its rows changed, so pages reload with `.task(id:)`.
    private(set) var generations: [Kopuz_V1_Table: Int] = [:]
    private(set) var queueRevision: UInt64 = 0
    /// Bumped when everything is reread, so the queue reloads even if its revision is unchanged.
    private(set) var queueEpoch = 0
    /// Bumped when the settings files change, so the settings window rereads them.
    private(set) var configRevision = 0
    /// Jobs running now, by id: library scans and syncs, downloads.
    private(set) var jobs: [String: Kopuz_V1_JobProgress] = [:]
    private(set) var network = Kopuz_V1_NetworkStatus()
    private(set) var update: Kopuz_V1_UpdateStatus?
    /// The latest notice the daemon raised, shown until it times out or the next one arrives.
    var notice: Notice?

    @ObservationIgnored private var revision: UInt64?
    @ObservationIgnored private var seekStarted: TimeInterval?
    @ObservationIgnored private var installingUpdate = false
    @ObservationIgnored private var wantedVolume: Float?
    @ObservationIgnored private var volumeWriter: Task<Void, Never>?
    @ObservationIgnored private var queueEdits: Task<Void, Never>?
    @ObservationIgnored private var favoritesLoads = 0
    @ObservationIgnored private var sourcesLoads = 0
    @ObservationIgnored private var playlistsLoads = 0
    @ObservationIgnored private var lastSleepState: Kopuz_V1_SleepTimer?
    @ObservationIgnored private var launchAttempts = 0
    @ObservationIgnored private var backoffMs = 100
    @ObservationIgnored private var everConnected = false
    @ObservationIgnored private var retrySleepTask: Task<Void, Never>?
    @ObservationIgnored private var pendingJobProgress: [String: Kopuz_V1_JobProgress] = [:]
    @ObservationIgnored private var jobFlushTask: Task<Void, Never>?
    @ObservationIgnored private var lastJobFlush: TimeInterval = 0
    @ObservationIgnored private var noticeDismissTask: Task<Void, Never>?
    @ObservationIgnored private var noticeHovering = false
    private enum ReloadKind: Hashable { case sources, favorites, playlists, plugins, pins }
    @ObservationIgnored private var reloadTasks: [ReloadKind: Task<Void, Never>] = [:]
    @ObservationIgnored private var dirtyReloads: Set<ReloadKind> = []
    private(set) var anchor = Kopuz_V1_PositionAnchor()
    @ObservationIgnored private var clockOffset: Double = 0
    @ObservationIgnored private(set) var api: KopuzClient?

    var activeSource: Source? { sources.first(where: \.active) }
    var capabilities: Kopuz_V1_SourceCapabilities { activeSource?.capabilities ?? .init() }
    /// Seconds of the song per second of playback.
    private(set) var speed: Double = 1
    /// Downstream output latency in milliseconds (e.g. AirPlay/Bluetooth), observable for synced lyrics.
    private(set) var outputLatencyMs: UInt64 = 0
    private(set) var sleepTimer = SleepTimer(.init())
    private(set) var stoppingJobs: Set<String> = []
    private(set) var runningJobs: [Kopuz_V1_JobProgress] = []
    var duration: TimeInterval {
        guard let track, track.hasDurationMs else { return 0 }
        return Double(track.durationMs) / 1000
    }

    /// The playhead moves right now; `playing` also holds while a song loads or its stream stalls.
    var advancing: Bool { playing && anchor.playing }

    func generation(_ table: Kopuz_V1_Table) -> Int { generations[table, default: 0] }

    /// Where the playhead is now, interpolated from the last anchor on the daemon's clock.
    func position(at uptime: TimeInterval = ProcessInfo.processInfo.systemUptime) -> TimeInterval {
        var ms = Double(anchor.ms)
        if anchor.playing {
            ms += max(0, uptime * 1000 + clockOffset - Double(anchor.atMs)) * speed
        }
        let seconds = ms / 1000
        return duration > 0 ? min(seconds, duration) : seconds
    }

    /// The seek bar's value and VoiceOver text at this moment, or at `scrub` during a drag.
    func spokenPlayhead(scrub: TimeInterval?) -> (value: Double, text: String) {
        let position = scrub ?? position()
        return (
            duration > 0 ? position / duration : 0,
            "\(Duration.seconds(position).clock) of \(Duration.seconds(duration).clock)"
        )
    }

    /// Whether this bundle is the Nightly flavour, matching `config::flavor::Flavor::Nightly`.
    nonisolated static var isNightly: Bool {
        (Bundle.main.object(forInfoDictionaryKey: "KopuzFlavor") as? String) == "nightly"
            || Bundle.main.bundleIdentifier?.hasSuffix(".nightly") == true
    }

    /// The socket kopuzd serves on, as `proto::default_socket_path` names it on macOS.
    nonisolated static var socketPath: String {
        socketPath(nightly: isNightly, environment: ProcessInfo.processInfo.environment)
    }

    nonisolated static func socketPath(nightly: Bool, environment: [String: String]) -> String {
        if let socket = environment["KOPUZ_SOCKET"], !socket.isEmpty {
            return socket
        }
        if let runtime = environment["KOPUZ_RUNTIME_DIR"], !runtime.isEmpty {
            let name = nightly ? "kopuzd-nightly.sock" : Contract.socketName
            return URL(fileURLWithPath: runtime).appendingPathComponent(name).path
        }
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        let folder = nightly ? "kopuz-nightly" : "kopuz"
        return caches.appendingPathComponent(folder).appendingPathComponent(Contract.socketName).path
    }

    /// Keep one connection for all windows for the lifetime of the app.
    func run(socket: String = Daemon.socketPath, launchIfNeeded: Bool = true) async {
        let transport: HTTP2ClientTransport.Posix
        do {
            transport = try HTTP2ClientTransport.Posix(
                target: .unixDomainSocket(path: socket, authority: "localhost"),
                transportSecurity: .plaintext,
                // Calls fail until the next attempt, which the default puts up to two minutes away.
                config: .defaults { $0.backoff.max = .seconds(2) }
            )
        } catch {
            status = error.localizedDescription
            return
        }
        let client = GRPCClient(transport: transport)
        let service = KopuzClient(wrapping: client)
        await withTaskGroup(of: Void.self) { group in
            group.addTask { try? await client.runConnections() }
            group.addTask { await self.follow(service, socket: socket, launchIfNeeded: launchIfNeeded) }
            await group.next()
            client.beginGracefulShutdown()
            group.cancelAll()
        }
    }

    private static var probe: CallOptions {
        var options = CallOptions.defaults
        options.timeout = .seconds(5)
        return options
    }

    private static var readOptions: CallOptions {
        var options = CallOptions.defaults
        options.timeout = .seconds(10)
        return options
    }

    /// Reset launch backoff and retry connecting to (or launching) `kopuzd` immediately.
    func retryConnection() {
        launchAttempts = 0
        backoffMs = 100
        status = ""
        connectionPhase = everConnected ? .reconnecting : .starting
        retrySleepTask?.cancel()
    }

    /// Retry loading the source list after a transient failure.
    func retryLoadSources() {
        sourcesError = nil
        coalesce(.sources) { await self.loadSources() }
    }

    private func waitBackoff(milliseconds: Int) async {
        let sleep = Task<Void, Never> { _ = try? await Task.sleep(for: .milliseconds(milliseconds)) }
        retrySleepTask = sleep
        await sleep.value
        if retrySleepTask == sleep { retrySleepTask = nil }
    }

    private func follow(_ service: KopuzClient, socket: String, launchIfNeeded: Bool) async {
        var child: Process?
        launchAttempts = 0
        backoffMs = 100
        while !Task.isCancelled {
            do {
                let info = try await service.getStatus(.init(), options: Self.probe)
                guard info.protoRevision == Contract.wireRevision else {
                    connectionPhase = .protocolMismatch(daemon: info.protoRevision, app: Contract.wireRevision)
                    status = "kopuzd uses protocol \(info.protoRevision). This app needs \(Contract.wireRevision). Quit the other Kopuz apps and restart with a matching daemon."
                    await waitBackoff(milliseconds: 2000)
                    continue
                }
                status = ""
                api = service
                launchAttempts = 0
                backoffMs = 100
                // Subscribe registers the listener before sending its initial Resync.
                try await service.subscribe(.init()) { response in
                    for try await envelope in response.messages {
                        try await self.handle(envelope.event)
                    }
                }
                status = String(localized: "kopuzd closed the connection")
                connectionPhase = .reconnecting
                backoffMs = 200
            } catch {
                status = Self.describe(error)
                if !Task.isCancelled, api == nil, launchIfNeeded,
                   child?.isRunning != true, !Self.socketTaken(socket) {
                    if launchAttempts < 3 {
                        launchAttempts += 1
                        backoffMs = 100
                        connectionPhase = everConnected ? .reconnecting : .starting
                        do {
                            child = try Self.startDaemon(socket: socket)
                        } catch {
                            status = error.localizedDescription
                            if launchAttempts >= 3 { connectionPhase = .failed }
                        }
                    } else {
                        connectionPhase = .failed
                    }
                } else if !Task.isCancelled {
                    connectionPhase = everConnected ? .reconnecting : .starting
                }
            }
            api = nil
            connected = false
            Playback.shared.notifyQueueReplaced()
            await waitBackoff(milliseconds: backoffMs)
            backoffMs = min(backoffMs * 2, 2000)
        }
    }

    private func coalesce(_ kind: ReloadKind, _ work: @escaping @MainActor () async -> Void) {
        dirtyReloads.insert(kind)
        guard reloadTasks[kind] == nil else { return }
        reloadTasks[kind] = Task { [weak self] in
            defer { self?.reloadTasks[kind] = nil }
            while let self, !Task.isCancelled, self.dirtyReloads.remove(kind) != nil {
                await work()
            }
        }
    }

    private func syncRunningJobs() {
        runningJobs = jobs.values.sorted { $0.id < $1.id }
    }

    private func bufferJobProgress(_ progress: Kopuz_V1_JobProgress) {
        let now = ProcessInfo.processInfo.systemUptime
        let existing = jobs[progress.id]
        // Apply brand-new jobs or phase transitions immediately; throttle steady ticks to ~4 Hz.
        if existing == nil || existing?.phase != progress.phase || now - lastJobFlush >= 0.25 {
            pendingJobProgress.removeValue(forKey: progress.id)
            jobs[progress.id] = progress
            syncRunningJobs()
            lastJobFlush = now
            return
        }
        pendingJobProgress[progress.id] = progress
        guard jobFlushTask == nil else { return }
        let wait = max(0.05, 0.25 - (now - lastJobFlush))
        jobFlushTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(wait))
            guard let self, !Task.isCancelled else { return }
            self.jobFlushTask = nil
            guard !self.pendingJobProgress.isEmpty else { return }
            for (id, item) in self.pendingJobProgress {
                self.jobs[id] = item
            }
            self.pendingJobProgress.removeAll()
            self.syncRunningJobs()
            self.lastJobFlush = ProcessInfo.processInfo.systemUptime
        }
    }

    func handle(_ event: Kopuz_V1_Event) async throws {
        switch event.kind {
        case .playerState(let state):
            show(state)
        case .position(let position):
            guard position.token == (state.hasFading ? state.fading.fromToken : token) else { return }
            let now = ProcessInfo.processInfo.systemUptime
            if let seekStarted, now - seekStarted < 2,
               position.atMs < anchor.atMs || abs(Double(position.positionMs) - Double(anchor.ms)) > 1500 {
                return
            }
            seekStarted = nil
            clockOffset = Double(position.atMs) - now * 1000
            anchor = .with {
                $0.ms = position.positionMs
                $0.atMs = position.atMs
                $0.playing = position.playing
            }
            state.position = anchor
            state.nowMs = position.atMs
        case .buffered(let event):
            if event.token == token { state.buffered = event.ranges }
        case .queueChanged(let change):
            if change.rev > queueRevision {
                queueRevision = change.rev
                queueIndex = change.hasIndex ? change.index : nil
                queueLength = change.length
                Playback.shared.notifyDaemonStateChanged()
            }
        case .libraryInvalidated(let invalidated):
            generations[invalidated.table, default: 0] += 1
            switch invalidated.table {
            case .hub: Hub.shared.refresh()
            case .servers: coalesce(.sources) { await self.loadSources() }
            case .plugins: coalesce(.plugins) { await Plugins.shared.load() }
            case .favorites: coalesce(.favorites) { await self.loadFavorites() }
            case .playlists, .folders: coalesce(.playlists) { await self.loadPlaylists() }
            default: break
            }
        case .sourceStatus:
            coalesce(.sources) { await self.loadSources() }
        case .configChanged:
            configRevision += 1
            coalesce(.sources) { await self.loadSources() }
        case .jobProgress(let progress):
            bufferJobProgress(progress)
        case .jobFinished(let finished):
            pendingJobProgress.removeValue(forKey: finished.id)
            jobs[finished.id] = nil
            stoppingJobs.remove(finished.id)
            syncRunningJobs()
            if !finished.ok, !finished.automatic {
                let failed = fluent("job_failed", ["job": finished.kind.title])
                raise(.init(level: .error, text: finished.hasError ? "\(failed): \(finished.error.displayMessage)" : failed))
            }
        case .notice(let notice):
            let text = notice.hasMessage && !notice.message.isEmpty
                ? "\(fluent(notice.code)): \(notice.message)"
                : fluent(notice.code)
            raise(.init(level: notice.level, text: text))
        case .networkStatus(let status):
            network = status
        case .update(let status):
            receiveUpdate(status)
        case .frontendPrefsChanged(let changed):
            if changed.frontend == Pins.frontend, changed.keys.isEmpty || changed.keys.contains(Pins.key) {
                coalesce(.pins) { await Pins.shared.load() }
            }
        case .resync:
            guard let api else { return }
            let snapshotState = try await api.getPlayerState(.init(), options: Self.probe)
            revision = nil
            queueRevision = snapshotState.queue.rev
            show(snapshotState)
            if let snapshot = try? await api.getJobs(.init(), options: Self.probe) {
                pendingJobProgress.removeAll()
                jobs = Self.runningJobs(in: snapshot)
                stoppingJobs.formIntersection(jobs.keys)
                syncRunningJobs()
            }
            await reloadEverything()
            coalesce(.pins) { await Pins.shared.load() }
            everConnected = true
            connected = true
        default:
            break
        }
    }

    private var token: UInt64? {
        switch state.intent.kind {
        case .loading(let load): load.token
        case .committed(let commit): commit.token
        default: nil
        }
    }

    private func show(_ state: Kopuz_V1_PlayerState) {
        if let revision, state.rev < revision { return }
        revision = state.rev
        seekStarted = nil
        if state.hasError, !self.state.hasError || state.error != self.state.error {
            raise(.init(level: .error, text: state.error.displayMessage))
        }
        let external = state.hasExternal ? state.external : nil
        if external != self.external { self.external = external }
        let output = state.hasOutput ? state.output : nil
        if output != self.output { self.output = output }
        self.state = state
        let speed = state.speed > 0 ? Double(state.speed) : 1
        if speed != self.speed { self.speed = speed }
        let latency = state.hasOutputLatencyMs ? state.outputLatencyMs : 0
        if latency != self.outputLatencyMs { self.outputLatencyMs = latency }
        clockOffset = Double(state.nowMs) - ProcessInfo.processInfo.systemUptime * 1000
        let anchor = state.hasPosition ? state.position : .init()
        if anchor != self.anchor { self.anchor = anchor }
        let track = state.hasFading ? state.fading.row : (state.hasRow ? state.row : nil)
        if track != self.track { self.track = track }
        let incomingSleep = state.hasSleep ? state.sleep : nil
        if incomingSleep != lastSleepState {
            lastSleepState = incomingSleep
            sleepTimer = SleepTimer(state)
        }
        var loading = false
        // Preloading the next song also counts as loading while the current one still sounds.
        if case .loading = state.intent.kind { loading = !(state.phase == .playing && state.position.playing) }
        let playing = loading || state.phase == .playing
        if playing != self.playing { self.playing = playing }
        if loading != self.loading { self.loading = loading }
        if volumeWriter == nil {
            if state.volume != volume { volume = state.volume }
            if state.muted != muted { muted = state.muted }
        }
        if state.queue.rev >= queueRevision {
            let context = state.queue.hasContext ? state.queue.context : nil
            if context != self.context { self.context = context }
            if state.queue.shuffle != shuffle { shuffle = state.queue.shuffle }
            if state.queue.loop != loop { loop = state.queue.loop }
            let index = state.queue.hasIndex ? state.queue.index : nil
            if index != queueIndex { queueIndex = index }
            if state.queue.length != queueLength { queueLength = state.queue.length }
            if state.queue.rev != queueRevision { queueRevision = state.queue.rev }
        }
        Playback.shared.notifyDaemonStateChanged()
    }

    private func reloadEverything() async {
        async let favorites: Void = loadFavorites()
        async let sources: Void = loadSources()
        async let playlists: Void = loadPlaylists()
        _ = await (favorites, sources, playlists)
        if let api {
            network = (try? await api.getNetworkStatus(.init(), options: Self.readOptions)) ?? network
            if let status = try? await api.getUpdateStatus(.init(), options: Self.readOptions) { receiveUpdate(status) }
        }
        configRevision += 1
        for table in Kopuz_V1_Table.allCases {
            generations[table, default: 0] += 1
        }
        queueEpoch += 1
    }

    func installUpdate() {
        guard !installingUpdate else { return }
        installingUpdate = true
        let pid = UInt32(ProcessInfo.processInfo.processIdentifier)
        Task {
            if await perform({ try await $0.installUpdate(.with { $0.appPid = pid }) }) == nil {
                installingUpdate = false
            }
        }
    }

    private func receiveUpdate(_ status: Kopuz_V1_UpdateStatus) {
        update = status
        switch status.state {
        case .ready where installingUpdate: NSApp.terminate(nil)
        case .failed: installingUpdate = false
        default: break
        }
    }

    private func loadFavorites() async {
        favoritesLoads += 1
        let load = favoritesLoads
        guard let api, let answer = try? await api.getFavorites(.init(), options: Self.readOptions), load == favoritesLoads else { return }
        favorites = Set(answer.refs)
    }

    /// Show `notice`, and clear it after a few seconds unless hovered or replaced.
    func raise(_ notice: Notice) {
        self.notice = notice
        AccessibilityNotification.Announcement(notice.text).post()
        noticeDismissTask?.cancel()
        noticeDismissTask = nil
        if !noticeHovering {
            scheduleNoticeDismiss(for: notice, delay: notice.level == .error || notice.undo != nil ? 8 : 4)
        }
    }

    /// Dismiss the active toast immediately, clearing timers and hover-pause state.
    func dismissNotice() {
        noticeDismissTask?.cancel()
        noticeDismissTask = nil
        noticeHovering = false
        notice = nil
    }

    /// Pause auto-dismissal while the pointer hovers over the active toast.
    func setNoticeHovering(_ hovering: Bool) {
        noticeHovering = hovering
        noticeDismissTask?.cancel()
        noticeDismissTask = nil
        if !hovering, let current = notice {
            scheduleNoticeDismiss(for: current, delay: current.level == .error || current.undo != nil ? 4 : 2)
        }
    }

    private func scheduleNoticeDismiss(for target: Notice, delay: TimeInterval) {
        noticeDismissTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(delay))
            guard let self, !Task.isCancelled else { return }
            if self.notice?.id == target.id { self.notice = nil }
            self.noticeDismissTask = nil
        }
    }

    /// Run `call`, and show what went wrong as a notice instead of dropping it.
    /// A call the caller gave up on, such as a page's load when it closes, is not an error.
    func perform<Value: Sendable>(_ call: @escaping @Sendable (KopuzClient) async throws -> Value) async -> Value? {
        guard let api else { return nil }
        do {
            return try await call(api)
        } catch {
            if !Task.isCancelled, !Self.cancelled(error) {
                raise(.init(level: .error, text: Self.describe(error)))
            }
            return nil
        }
    }

    nonisolated static func cancelled(_ error: any Error) -> Bool {
        if error is CancellationError { return true }
        return (error as? RPCError)?.code == .cancelled
    }

    /// The daemon's own message for a failed call, without the transport's framing.
    nonisolated static func describe(_ error: any Error) -> String {
        if let rpc = error as? RPCError { return rpc.displayMessage }
        return error.localizedDescription
    }

    func loadSources() async {
        sourcesLoads += 1
        let load = sourcesLoads
        guard let api else { return }
        do {
            let answer = try await api.getSources(.init(), options: Self.readOptions)
            guard load == sourcesLoads else { return }
            sources = answer.sources
            sourcesLoaded = true
            sourcesError = nil
        } catch {
            guard load == sourcesLoads, !Task.isCancelled, !Self.cancelled(error) else { return }
            if !sourcesLoaded {
                sourcesError = Self.describe(error)
            }
        }
    }

    func loadPlaylists() async {
        playlistsLoads += 1
        let load = playlistsLoads
        guard let api, let answer = try? await api.getPlaylists(.init(), options: Self.readOptions), load == playlistsLoads else { return }
        playlists = answer.playlists
        folders = answer.folders
    }

    nonisolated static func bundledDaemon(in directory: URL, nightly: Bool = Daemon.isNightly) -> URL? {
        let daemon = nightly ? "kopuzd-nightly" : "kopuzd"
        let helperApp = nightly ? "Kopuz Nightly.app" : "Kopuz.app"
        let helper = directory.deletingLastPathComponent()
            .appendingPathComponent("Helpers/\(helperApp)/Contents/MacOS/\(daemon)")
        return [helper, directory.appendingPathComponent(daemon)].first {
            FileManager.default.isExecutableFile(atPath: $0.path)
        }
    }

    // A leftover socket file alone does not mean another daemon is listening.
    nonisolated static func socketTaken(_ path: String) -> Bool {
        var address = sockaddr_un()
        let bytes = Array(path.utf8) + [0]
        guard bytes.count <= MemoryLayout.size(ofValue: address.sun_path) else { return true }
        address.sun_family = sa_family_t(AF_UNIX)
        address.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
        withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: bytes) }
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return true }
        defer { close(fd) }
        guard fcntl(fd, F_SETFL, O_NONBLOCK) == 0 else { return true }
        return withUnsafePointer(to: &address) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) == 0
                    || (errno != ECONNREFUSED && errno != ENOENT)
            }
        }
    }

    private nonisolated static func startDaemon(socket: String) throws -> Process {
        let process = Process()
        let nightly = isNightly
        let local = Bundle.main.executableURL?.deletingLastPathComponent()
        let installedID = nightly ? "moe.kopuz.kopuz.nightly" : "moe.kopuz.kopuz"
        let installed = NSWorkspace.shared.urlForApplication(withBundleIdentifier: installedID)?
            .appendingPathComponent("Contents/MacOS")
        if let program = ProcessInfo.processInfo.environment["KOPUZD"], !program.isEmpty {
            process.executableURL = URL(fileURLWithPath: program)
        } else if let program = local.flatMap({ bundledDaemon(in: $0, nightly: nightly) })
            ?? installed.flatMap({ bundledDaemon(in: $0, nightly: nightly) }) {
            process.executableURL = program
        } else {
            process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
            process.arguments = [nightly ? "kopuzd-nightly" : "kopuzd"]
        }
        process.arguments = (process.arguments ?? []) + ["--socket", socket, "--exit-with-app"]
        process.standardInput = nil
        process.standardOutput = nil
        process.standardError = nil
        try process.run()
        return process
    }

    func stop() { send { try await $0.stop(.init()) } }

    /// Names the action the button showed: the daemon's own toggle starts a loading song over.
    func toggle() {
        let pause = playing
        if track != nil { playing.toggle() }
        send { pause ? try await $0.pause(.init()) : try await $0.play(.init()) }
    }

    /// Quitting would leave the daemon playing with no app. One the person chose to share is left alone.
    var pausesOnQuit: Bool {
        let environment = ProcessInfo.processInfo.environment
        return connected && playing && ["KOPUZ_SOCKET", "KOPUZ_DAEMON_ADDR"].allSatisfy { environment[$0, default: ""].isEmpty }
    }

    func pauseForQuit() async {
        var options = CallOptions.defaults
        options.timeout = .seconds(1)
        _ = try? await api?.pause(.init(), options: options)
    }

    func next() { send { try await $0.next(.init()) } }
    func previous() { send { try await $0.previous(.init()) } }

    func seek(to seconds: TimeInterval) {
        let ms = UInt64(max(0, seconds) * 1000)
        seekStarted = ProcessInfo.processInfo.systemUptime
        anchor.ms = ms
        anchor.atMs = UInt64(max(0, ProcessInfo.processInfo.systemUptime * 1000 + clockOffset))
        send { try await $0.seek(.with { $0.positionMs = ms }) }
    }

    /// Move the playhead by `seconds`, never past the end of the song.
    func skip(by seconds: TimeInterval) {
        guard let track, track.seekable, duration > 0 else { return }
        seek(to: min(max(0, position() + seconds), duration))
    }

    func setVersion(_ version: Kopuz_V1_TrackVersion) {
        guard capabilities.musicVideos, track?.counterpart.version == version else { return }
        send { try await $0.setVersion(.with { $0.version = version }) }
    }

    func setSleepTimer(_ choice: SleepAfter?) {
        let request = Kopuz_V1_SetSleepTimer.with { timer in
            switch choice {
            case .minutes(let minutes): timer.afterMs = UInt64(minutes) * 60_000
            case .endOfTrack: timer.endOfTrack = .init()
            case nil: break
            }
        }
        send { try await $0.setSleepTimer(request) }
    }

    func setSpeed(_ speed: Double) {
        send { try await $0.setSpeed(.with { $0.speed = Float(speed) }) }
    }

    /// A drag sets the volume many times a second. One call runs at a time and the latest value
    /// goes next, so an older one never lands last.
    func setVolume(_ volume: Float) {
        self.volume = volume
        muted = false
        wantedVolume = volume
        guard volumeWriter == nil else { return }
        volumeWriter = Task {
            var refused = false
            while let next = wantedVolume {
                wantedVolume = nil
                refused = await perform({ try await $0.setVolume(.with { $0.volume = next }) }) == nil
            }
            volumeWriter = nil
            if refused, let state = try? await api?.getPlayerState(.init()) { show(state) }
        }
    }

    func toggleMute() {
        let muted = !muted
        self.muted = muted
        send { try await $0.setMuted(.with { $0.muted = muted }) }
    }

    func toggleShuffle() {
        let shuffle = !shuffle
        self.shuffle = shuffle
        send { try await $0.setMode(.with { $0.shuffle = shuffle }) }
    }

    func cycleLoop() {
        let loop: Kopuz_V1_LoopMode = switch loop {
        case .queue: .track
        case .track: .none
        default: .queue
        }
        self.loop = loop
        send { try await $0.setMode(.with { $0.loop = loop }) }
    }

    func jump(to index: UInt32) {
        send { try await $0.editQueue(.with { $0.jump = .with { $0.index = index } }) }
    }

    func isFavorite(_ key: String) -> Bool { favorites.contains(key) }

    func applyFavoritesOptimistic(_ keys: [String], _ favorite: Bool) {
        if favorite { favorites.formUnion(keys) } else { favorites.subtract(keys) }
    }

    func reloadFavorites() async {
        await loadFavorites()
    }

    func setFavorite(_ key: String, _ favorite: Bool) {
        if favorite { favorites.insert(key) } else { favorites.remove(key) }
        Task {
            let done = await perform { try await $0.setFavorite(.with {
                $0.key = key
                $0.favorite = favorite
            }) }
            if done == nil {
                if favorite { favorites.remove(key) } else { favorites.insert(key) }
                await loadFavorites()
            }
        }
    }

    /// Replace the queue with `context` and start at `index` of it. A station seeded by a song,
    /// album, artist or playlist says it is starting, since the source can take a while to mix it.
    func play(_ context: Kopuz_V1_QueueContext, at index: Int? = nil, shuffle: Bool? = nil) {
        Task { await start(context, at: index, shuffle: shuffle) }
    }

    func play(tracks: [Track], at index: Int = 0, shuffle: Bool? = nil) {
        play(.tracks(tracks), at: index, shuffle: shuffle)
    }

    /// Replace the queue and say whether the daemon took it; a refusal is shown as a notice.
    @discardableResult
    func start(
        _ context: Kopuz_V1_QueueContext,
        at index: Int? = nil,
        shuffle: Bool? = nil,
        playbackRequestID: UUID? = nil
    ) async -> Bool {
        Playback.shared.notifyQueueReplaced(by: playbackRequestID)
        let mix = context.isMix
        if mix { raise(Notice(level: .info, text: String(localized: "Starting Station…"))) }
        let replaced = track != nil
        // A mix starts on its seed, which the daemon pins at the front.
        let index = index ?? (mix ? 0 : nil)
        guard let result = await perform({ try await $0.setQueue(.with {
            $0.mode = .replace
            $0.context = context
            if let index { $0.startIndex = UInt32(index) }
            if let shuffle { $0.shuffle = shuffle }
        }) }) else { return false }
        if replaced {
            raise(Notice(level: .info, text: fluent("queue_replaced")) { [weak self] in
                self?.editQueue(.undoReplace(.init()))
            })
        } else if mix, result.basis == .metadata {
            raise(Notice(level: .info, text: fluent("radio_metadata_basis")))
        }
        return true
    }

    func enqueue(_ tracks: [Track], next: Bool) {
        guard !tracks.isEmpty else { return }
        Task {
            guard await perform({ try await $0.setQueue(.with {
                $0.mode = next ? .playNext : .append
                $0.context = .tracks(tracks)
            }) }) != nil else { return }
            let what = tracks.count == 1 ? tracks[0].title : counted(tracks.count, "song")
            raise(Notice(level: .info, text: next
                ? String(localized: "\(what) Plays Next")
                : String(localized: "Added \(what) to Queue")))
        }
    }

    func selectSource(_ id: String) {
        Task {
            guard await perform({ try await $0.selectSource(.with { $0.id = id }) }) != nil else { return }
            await reloadEverything()
            let shell = Shell.shared
            if shell.section != .home || !shell.path.isEmpty || shell.canGoForward || shell.searching {
                let playerOpen = shell.fullPlayer
                shell.select(.home)
                shell.fullPlayer = playerOpen
            }
        }
    }

    func editQueue(_ op: Kopuz_V1_QueueEditRequest.OneOf_Op) { editQueue([op]) }

    /// One call after another, since each index counts on the edits before it, an undo's included.
    /// A refusal rereads the queue, which the pane may already show edited.
    func editQueue(_ ops: [Kopuz_V1_QueueEditRequest.OneOf_Op]) {
        guard !ops.isEmpty else { return }
        let previous = queueEdits
        queueEdits = Task {
            await previous?.value
            for op in ops {
                guard await perform({ try await $0.editQueue(.with { $0.op = op }) }) != nil else {
                    queueEpoch += 1
                    break
                }
            }
        }
    }

    /// The single moves that take the rows at `offsets` to `destination`, both counted from the
    /// entry at `base` the way a list reports a drag. Rows going down move last first and rows going
    /// up first to last, so no move shifts a row still waiting for its own.
    nonisolated static func queueMoves(
        _ offsets: IndexSet, to destination: Int, base: UInt32
    ) -> [Kopuz_V1_QueueEditRequest.Move] {
        var moves: [(from: Int, to: Int)] = []
        for (count, offset) in offsets.filter({ $0 < destination }).reversed().enumerated() {
            moves.append((offset, destination - 1 - count))
        }
        for (count, offset) in offsets.filter({ $0 >= destination }).enumerated() {
            moves.append((offset, destination + count))
        }
        return moves.filter { $0.from != $0.to }.map { move in
            .with {
                $0.from = base + UInt32(move.from)
                $0.to = base + UInt32(move.to)
            }
        }
    }

    /// Remove queue entries highest index first, so each index still names the entry it did when
    /// the person chose it.
    func removeFromQueue(_ indexes: [UInt32]) {
        editQueue(Set(indexes).sorted(by: >).map { index in .remove(.with { $0.index = index }) })
    }

    static func runningJobs(in snapshot: Kopuz_V1_JobList) -> [String: Kopuz_V1_JobProgress] {
        var result: [String: Kopuz_V1_JobProgress] = [:]
        for job in snapshot.jobs where job.state == .running {
            result[job.id] = .with {
                $0.id = job.id
                $0.kind = job.kind
                $0.phase = job.phase
                $0.automatic = job.automatic
                if job.hasCurrent { $0.current = job.current }
                if job.hasTotal { $0.total = job.total }
                if job.hasMessage { $0.message = job.message }
            }
        }
        return result
    }

    func cancelJob(_ id: String) {
        guard jobs[id] != nil, stoppingJobs.insert(id).inserted else { return }
        Task {
            if await perform({ try await $0.cancelJob(.with { $0.id = id }) }) == nil {
                stoppingJobs.remove(id)
            }
        }
    }

    func startJob(_ kind: Kopuz_V1_JobKind) {
        Task { _ = await perform { try await $0.startJob(.with { $0.kind = kind }) } }
    }

    func setOffline(_ offline: Bool) {
        Task {
            if let status = await perform({ try await $0.setOffline(.with { $0.offline = offline }) }) {
                network = status
            }
        }
    }

    func createPlaylist(_ name: String, with tracks: [Track] = []) {
        Task {
            _ = await perform { try await $0.createPlaylist(.with {
                $0.name = name
                $0.keys = tracks.map(\.key)
            }) }
            await loadPlaylists()
        }
    }

    func add(_ tracks: [Track], to playlist: Playlist) {
        Task {
            if await perform({ try await $0.addPlaylistTracks(.with {
                $0.id = playlist.id
                $0.keys = tracks.map(\.key)
            }) }) != nil {
                raise(.init(level: .info, text: fluent("playlist_tracks_added", [
                    "count": "\(tracks.count)", "playlist": playlist.name,
                ])))
            }
            await loadPlaylists()
        }
    }

    func rename(_ playlist: Playlist, to name: String) {
        Task {
            _ = await perform { try await $0.renamePlaylist(.with {
                $0.id = playlist.id
                $0.name = name
            }) }
            await loadPlaylists()
        }
    }

    func delete(_ playlist: Playlist) {
        Task {
            _ = await perform { try await $0.deletePlaylist(.with { $0.id = playlist.id }) }
            await loadPlaylists()
        }
    }

    /// Send a player command. Shuffle, repeat, volume and mute already show the new value, so a
    /// refusal reads the player back to put them where the daemon left them.
    private func send(_ command: @escaping @Sendable (KopuzClient) async throws -> Kopuz_V1_MutationResult) {
        Task {
            guard await perform(command) == nil, let state = try? await api?.getPlayerState(.init()) else { return }
            show(state)
        }
    }
}

extension Kopuz_V1_JobKind {
    var title: String {
        switch self {
        case .scan: fluent("job_scan")
        case .librarySync: fluent("job_library_sync")
        case .favoritesSync: fluent("job_favorites_sync")
        case .playlistSync: fluent("job_playlist_sync")
        case .download: fluent("job_download")
        case .urlDownload: fluent("job_url_download")
        case .audioRip: fluent("job_audio_rip")
        default: ""
        }
    }
}

/// A message for the toast over the player bar.
struct Notice: Identifiable, Equatable {
    let id = UUID()
    var level: Kopuz_V1_NoticeLevel
    var text: String
    /// Takes back what the notice reports; the toast offers it as a button.
    var undo: (@MainActor () -> Void)?

    static func == (a: Notice, b: Notice) -> Bool { a.id == b.id }
}

extension Kopuz_V1_QueueContext {
    static func tracks(_ tracks: [Track]) -> Self { .with { $0.tracks = .with { $0.keys = tracks.map(\.key) } } }
    static func album(_ id: String) -> Self { .with { $0.album = .with { $0.id = id } } }
    static func playlist(_ id: String) -> Self { .with { $0.playlist = .with { $0.id = id } } }
    static func artist(_ key: String) -> Self { .with { $0.artistKey = key } }
    static func genre(_ name: String) -> Self { .with { $0.genre = .with { $0.name = name } } }
    static func trackRadio(_ key: String) -> Self { .with { $0.trackRadio = .with { $0.key = key } } }
    static func albumRadio(_ id: String) -> Self { .with { $0.albumRadio = .with { $0.id = id } } }
    static func artistRadio(_ key: String) -> Self { .with { $0.artistRadio = .with { $0.key = key } } }
    static func playlistRadio(_ id: String) -> Self { .with { $0.playlistRadio = .with { $0.id = id } } }
    /// A station the source mixes from a seed, which can take a while to come back.
    var isMix: Bool {
        switch kind {
        case .trackRadio, .albumRadio, .artistRadio, .playlistRadio, .mixRadio: true
        default: false
        }
    }

    static func station(_ id: String, stream: String = "") -> Self {
        .with { $0.radio = .with {
            $0.stationID = id
            $0.streamID = stream
        } }
    }
}

/// The redraws a view that shows the playhead needs: every `interval` seconds, or none while
/// paused. An animation schedule with a minimum interval still wakes on every display frame and
/// lays the window out for it; this one is timer driven.
struct PlayheadSchedule: TimelineSchedule {
    var interval: TimeInterval = 0.25
    let paused: Bool

    func entries(from start: Date, mode: TimelineScheduleMode) -> AnyIterator<Date> {
        var next: Date? = start
        let interval = paused ? nil : interval
        return AnyIterator {
            guard let date = next else { return nil }
            next = interval.map { date.addingTimeInterval($0) }
            return date
        }
    }
}

/// The played part of a seek bar, advancing on its own in Core Animation at `rate` (fractions
/// of the bar per second) from `value`. Any SwiftUI redraw of a seek bar lays the whole window
/// out again, several percent of a core at four ticks a second; this one is set up again only
/// when the playhead jumps, pauses or the bar resizes. It fills its frame as a capsule, white
/// when `dark`, else black, at `opacity`. The scheme comes in as an input because
/// `context.environment` here and this view's own appearance both still hold the previous
/// scheme when SwiftUI updates it after an appearance switch.
struct PlayheadFill: NSViewRepresentable {
    let value: Double
    let rate: Double
    let opacity: Double
    let dark: Bool
    @Environment(\.artworkAccent) private var accent
    @Environment(\.themeColors) private var colors
    @Environment(\.colorSchemeContrast) private var contrast

    func makeNSView(context: Context) -> FillView { FillView() }

    func updateNSView(_ view: FillView, context: Context) {
        let resolved: CGColor
        if contrast == .increased {
            resolved = CGColor(gray: dark ? 1 : 0, alpha: max(opacity, 0.95))
        } else if let candidate = accent ?? colors["progress"] {
            let backdrop = colors["bg"] ?? (dark ? .black : .white)
            let legible = ThemeColors.ensureContrast(candidate, against: backdrop, minimum: 3.0)
            resolved = NSColor(legible).usingColorSpace(.sRGB)?.withAlphaComponent(opacity).cgColor
                ?? CGColor(gray: dark ? 1 : 0, alpha: opacity)
        } else {
            resolved = CGColor(gray: dark ? 1 : 0, alpha: opacity)
        }
        view.update(value: value, rate: rate, color: resolved)
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: FillView, context: Context) -> CGSize? {
        CGSize(width: proposal.width ?? 0, height: proposal.height ?? 0)
    }

    final class FillView: NSView {
        private let fill = CALayer()
        private var baseValue = 0.0
        private var rate = 0.0
        private var startedAt: CFTimeInterval = 0
        private var initialized = false

        override init(frame: NSRect) {
            super.init(frame: frame)
            wantsLayer = true
            layer?.masksToBounds = true
            fill.anchorPoint = .zero
            layer?.addSublayer(fill)
        }

        required init?(coder: NSCoder) { nil }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if window == nil {
                fill.removeAnimation(forKey: "advance")
            } else if initialized {
                restart(from: currentFraction())
            }
        }

        override func layout() {
            super.layout()
            restart(from: currentFraction())
        }

        func update(value: Double, rate: Double, color: CGColor) {
            let clamped = min(max(value, 0), 1)
            let current = currentFraction()
            let tolerance = rate > 0 ? max(1e-4, rate * 0.15) : 1e-6
            let motionChanged = !initialized || abs(clamped - current) > tolerance || abs(rate - self.rate) > 1e-9
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            fill.backgroundColor = color
            CATransaction.commit()
            guard motionChanged else { return }
            initialized = true
            baseValue = clamped
            self.rate = rate
            startedAt = CACurrentMediaTime()
            restart(from: clamped)
        }

        private func currentFraction(at now: CFTimeInterval = CACurrentMediaTime()) -> Double {
            guard initialized else { return 0 }
            let elapsed = rate > 0 ? max(0, now - startedAt) : 0
            return min(max(baseValue + elapsed * rate, 0), 1)
        }

        private func restart(from start: Double) {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            let size = bounds.size
            let clamped = min(max(start, 0), 1)
            layer?.cornerRadius = size.height / 2
            fill.cornerRadius = size.height / 2
            fill.bounds = CGRect(origin: .zero, size: size)
            fill.position = CGPoint(x: -size.width * (1 - clamped), y: 0)
            fill.removeAnimation(forKey: "advance")
            if window != nil, rate > 0, clamped < 1, size.width > 0 {
                let advance = CABasicAnimation(keyPath: "position.x")
                advance.fromValue = -size.width * (1 - clamped)
                advance.toValue = 0
                advance.duration = (1 - clamped) / rate
                advance.timingFunction = CAMediaTimingFunction(name: .linear)
                advance.fillMode = .forwards
                advance.isRemovedOnCompletion = false
                fill.add(advance, forKey: "advance")
            }
            CATransaction.commit()
        }
    }
}

/// Draws a view that redraws on its own clock (a drifting wash) in a hosting view of its own.
/// In the window's hosting view each frame lays out the whole window, sidebar and page
/// included; in its own it only redraws itself. It takes the size it is offered and never
/// asks its content, so the window never measures through it.
struct IsolatedHost<Content: View>: NSViewRepresentable {
    @ViewBuilder var content: Content

    func makeNSView(context: Context) -> NSHostingView<Content> {
        let host = NSHostingView(rootView: content)
        host.sizingOptions = []
        // A nested host insets its content by the window toolbar on its own; the frame it is
        // given already says where to draw.
        host.safeAreaRegions = []
        return host
    }

    func updateNSView(_ host: NSHostingView<Content>, context: Context) {
        host.rootView = content
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSHostingView<Content>, context: Context) -> CGSize? {
        CGSize(width: proposal.width ?? 0, height: proposal.height ?? 0)
    }
}

extension TimelineSchedule where Self == PlayheadSchedule {
    static func playhead(every interval: TimeInterval = 0.25, paused: Bool) -> PlayheadSchedule {
        PlayheadSchedule(interval: interval, paused: paused)
    }
}

extension Track {
    var durationText: String { hasDurationMs ? Duration.milliseconds(Int64(durationMs)).clock : "" }
}

extension Duration {
    /// `3:28`, or `1:02:03` past an hour.
    var clock: String {
        let total = Int(components.seconds)
        let hours = total / 3600
        let minutes = (total % 3600) / 60
        let seconds = total % 60
        return hours > 0
            ? String(format: "%d:%02d:%02d", hours, minutes, seconds)
            : String(format: "%d:%02d", minutes, seconds)
    }
}
