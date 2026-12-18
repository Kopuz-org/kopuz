import AppKit
import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2
import KopuzProto
import Observation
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

    private(set) var connected = false
    private(set) var status = ""
    /// The daemon's last player state. Views read the fields below instead, which change only
    /// when their own value does, so a volume step does not redraw every song row.
    @ObservationIgnored private(set) var state = Kopuz_V1_PlayerState()
    private(set) var track: Track?
    private(set) var playingArtwork: Kopuz_V1_ArtworkRef?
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
    @ObservationIgnored var holdingVolume = false
    private(set) var buffered: [Kopuz_V1_BufferedRange] = []
    private(set) var hasQuickControls = false

    var volumeSymbol: String {
        if muted || volume <= 0 { return "speaker.slash.fill" }
        return volume < 0.5 ? "speaker.wave.1.fill" : "speaker.wave.3.fill"
    }

    func watchQuickControls() async {
        guard connected, let api else {
            hasQuickControls = false
            return
        }
        while !Task.isCancelled {
            do {
                let panels = try await api.getIntegrationPanels(.init()).panels
                try Task.checkCancellation()
                let available = panels.contains { panel in
                    panel.sections.contains { section in section.controls.contains(where: \.quick) }
                }
                if available != hasQuickControls { hasQuickControls = available }
            } catch {
                if Task.isCancelled { return }
                if hasQuickControls { hasQuickControls = false }
            }
            do { try await Task.sleep(for: .seconds(2)) } catch { return }
        }
    }

    private(set) var muted = false
    private(set) var shuffle = false
    private(set) var loop: Kopuz_V1_LoopMode = .none
    private(set) var queueIndex: UInt32?
    private(set) var queueLength: UInt32 = 0
    private(set) var favorites: Set<String> = []
    /// A mix reads the source's favorites. Wait for the source to confirm an optimistic heart.
    private(set) var hasFavorites = false
    /// The favorites the source has confirmed, without hearts still on their way to it.
    @ObservationIgnored private var confirmedFavorites: Set<String> = []
    private(set) var sources: [Source] = []
    private(set) var playlists: [Playlist] = []
    private(set) var folders: [Kopuz_V1_PlaylistFolderInfo] = []
    /// Whether the playlist catalog was read once, so a playlist missing from it is known gone.
    private(set) var playlistsLoaded = false
    /// Why the playlist catalog could not be read, until a read succeeds.
    private(set) var playlistsFailure: String?
    /// Bumped per table when the daemon says its rows changed, so pages reload with `.task(id:)`.
    @Observable final class Generation {
        var value = 0
    }

    // Reading albums and recents must not subscribe Home to every favorites edit.
    private let generations = Dictionary(uniqueKeysWithValues: Kopuz_V1_Table.allCases.map { ($0, Generation()) })
    private(set) var queueRevision: UInt64 = 0
    /// Bumped when everything is reread, so the queue reloads even if its revision is unchanged.
    private(set) var queueEpoch = 0
    /// Bumped when the settings files change, so the settings window rereads them.
    private(set) var configRevision = 0
    /// Jobs running now, by id: library scans and syncs, downloads.
    private(set) var finishedJobs: [JobOutcome] = []
    private(set) var jobs: [String: Kopuz_V1_JobProgress] = [:]
    private(set) var network = Kopuz_V1_NetworkStatus()
    private(set) var update: Kopuz_V1_UpdateStatus?
    private(set) var notices = NoticeHistory()
    var notice: Notice? { notices.visible.last }
    var playbackError: String?
    private(set) var attempts = 0
    private(set) var starting = false
    private(set) var setupFailed = false
    @ObservationIgnored private var delay: Task<Void, Never>?

    @ObservationIgnored private var revision: UInt64?
    @ObservationIgnored private var seekStarted: TimeInterval?
    @ObservationIgnored private var installingUpdate = false
    private var anchor = Kopuz_V1_PositionAnchor()
    @ObservationIgnored private var clockOffset: Double = 0
    @ObservationIgnored private(set) var api: KopuzClient?

    var activeSource: Source? { sources.first(where: \.active) }
    var capabilities: Kopuz_V1_SourceCapabilities { activeSource?.capabilities ?? .init() }
    /// Offline mode on a source that needs the network, where a page lists only the songs with a
    /// downloaded or cached copy.
    var offlineReads: Bool { network.offlineMode != .off && activeSource?.worksOffline == false }

    /// The songs of `tracks` that play under `offlineReads`.
    func playable(_ tracks: [Track]) -> [Track] {
        offlineReads ? tracks.filter { $0.offline || $0.cached } : tracks
    }
    /// Seconds of the song per second of playback.
    private(set) var speed: Double = 1
    private(set) var sleepTimer = SleepTimer(.init())
    private(set) var stoppingJobs: Set<String> = []
    var runningJobs: [Kopuz_V1_JobProgress] { jobs.values.sorted { $0.id < $1.id } }
    var duration: TimeInterval {
        guard let track, track.hasDurationMs else { return 0 }
        return Double(track.durationMs) / 1000
    }

    func generation(_ table: Kopuz_V1_Table) -> Int { generations[table]?.value ?? 0 }

    /// Where the playhead is now, interpolated from the last anchor on the daemon's clock.
    func position(at uptime: TimeInterval = ProcessInfo.processInfo.systemUptime) -> TimeInterval {
        var ms = Double(anchor.ms)
        if anchor.playing {
            ms += max(0, uptime * 1000 + clockOffset - Double(anchor.atMs)) * speed
        }
        let seconds = ms / 1000
        return duration > 0 ? min(seconds, duration) : seconds
    }

    /// The socket kopuzd serves on, as `proto::default_socket_path` names it on macOS.
    nonisolated static var socketPath: String {
        let environment = ProcessInfo.processInfo.environment
        if let socket = environment["KOPUZ_SOCKET"], !socket.isEmpty {
            return socket
        }
        if let runtime = environment["KOPUZ_RUNTIME_DIR"], !runtime.isEmpty {
            return URL(fileURLWithPath: runtime).appendingPathComponent(Contract.socketName).path
        }
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
        return caches.appendingPathComponent("kopuz").appendingPathComponent(Contract.socketName).path
    }

    /// Keep one connection for all windows for the lifetime of the app.
    func run() async {
        let environment = ProcessInfo.processInfo.environment
        let address = environment["KOPUZ_DAEMON_ADDR"]
        await run(socket: Self.socketPath, launchIfNeeded: address == nil && environment["KOPUZ_SOCKET"] == nil, address: address)
    }

    nonisolated static func endpoint(_ address: String) throws -> (host: String, port: Int) {
        guard let parts = URLComponents(string: "http://" + address), let host = parts.host, !host.isEmpty,
              let port = parts.port, (1...65535).contains(port), parts.user == nil, parts.password == nil,
              parts.path.isEmpty, parts.query == nil, parts.fragment == nil else { throw URLError(.badURL) }
        return (host.trimmingCharacters(in: CharacterSet(charactersIn: "[]")), port)
    }

    func run(socket: String, launchIfNeeded: Bool, address: String? = nil) async {
        let transport: HTTP2ClientTransport.Posix
        do {
            if let address {
                let endpoint = try Self.endpoint(address)
                transport = try .init(target: .dns(host: endpoint.host, port: endpoint.port), transportSecurity: .plaintext)
            } else {
                transport = try .init(target: .unixDomainSocket(path: socket, authority: "localhost"), transportSecurity: .plaintext)
            }
        } catch {
            setupFailed = true
            status = (error as? URLError)?.code == .badURL
                ? fluent("mac_kopuz_daemon_addr_needs_a_host")
                : error.localizedDescription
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

    private func follow(_ service: KopuzClient, socket: String, launchIfNeeded: Bool) async {
        var child: Process?
        var starts = 0
        while !Task.isCancelled {
            do {
                let info = try await service.getStatus(.init(), options: Self.probe)
                guard info.protoRevision == Contract.wireRevision else {
                    starting = false
                    status = Self.mismatch(info.protoRevision)
                    await waitForRetry()
                    continue
                }
                status = ""
                starting = false
                api = service
                starts = 0
                // Subscribe registers the listener before sending its initial Resync.
                try await service.subscribe(.init()) { response in
                    for try await envelope in response.messages {
                        try await self.handle(envelope.event)
                    }
                }
                status = fluent("mac_kopuzd_closed_the_connection")
            } catch {
                starting = false
                status = (error as? RPCError)?.code == .deadlineExceeded ? fluent("mac_the_music_service_isn_t_answering") : Self.describe(error)
                if !Task.isCancelled, api == nil, launchIfNeeded, starts < 3,
                   child?.isRunning != true, !Self.socketTaken(socket) {
                    starts += 1
                    do {
                        child = try Self.startDaemon(socket: socket)
                        starting = true
                    }
                    catch { status = error.localizedDescription }
                }
            }
            api = nil
            connected = false
            RipSession.shared.disconnected()
            await waitForRetry()
        }
    }

    static func mismatch(_ revision: UInt32) -> String {
        let target = revision < Contract.wireRevision ? fluent("mac_the_music_service_kopuzd") : fluent("mac_the_kopuz_app")
        return fluent("mac_update_arg1_the_service_uses_protocol", ["v1": "\(target)", "v2": "\(revision)", "v3": "\(Contract.wireRevision)"])
    }

    private func waitForRetry() async {
        attempts += 1
        let sleep = Task<Void, Never> { try? await Task.sleep(for: .seconds(2)) }
        delay = sleep
        await withTaskCancellationHandler { await sleep.value } onCancel: { sleep.cancel() }
        delay = nil
    }

    func retryNow() { delay?.cancel() }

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
            if event.token == token {
                state.buffered = event.ranges
                if buffered != event.ranges { buffered = event.ranges }
            }
        case .queueChanged(let change):
            if change.rev > queueRevision {
                queueRevision = change.rev
                queueIndex = change.hasIndex ? change.index : nil
                queueLength = change.length
            }
        case .libraryInvalidated(let invalidated):
            generations[invalidated.table]?.value += 1
            switch invalidated.table {
            case .hub: await Hub.shared.load()
            case .servers: await loadSources()
            case .plugins: await Plugins.shared.load()
            case .favorites: await loadFavorites()
            case .playlists, .folders: await loadPlaylists()
            default: break
            }
        case .sourceStatus:
            await loadSources()
        case .configChanged:
            configRevision += 1
            await loadSources()
        case .jobProgress(let progress):
            jobs[progress.id] = progress
            if progress.kind == .download { Downloads.shared.refresh(id: progress.id) }
        case .jobFinished(let finished):
            jobs[finished.id] = nil
            let stopping = stoppingJobs.remove(finished.id) != nil
            let rip = RipSession.shared
            let outcome = JobOutcome(finished, stopped: stopping || (rip.stopping && rip.jobID == finished.id))
            if outcome.kind == .audioRip { RipSession.shared.finished(outcome) }
            finishedJobs.removeAll { $0.id == outcome.id }
            finishedJobs.insert(outcome, at: 0)
            Task { [weak self] in
                try? await Task.sleep(for: .seconds(5))
                self?.finishedJobs.removeAll { $0.id == outcome.id }
            }
            if outcome.kind != .download || !Downloads.shared.finish(outcome) {
                if let notice = outcome.notification { raise(notice) }
            }
        case .notice(let notice):
            let text = notice.hasMessage && !notice.message.isEmpty
                ? "\(fluent(notice.code)): \(notice.message)"
                : fluent(notice.code)
            let gone = notice.code == "daemon_gone" || notice.code == "daemon_unreachable"
            raise(.init(level: notice.level, text: gone ? fluent("mac_service_unreachable") : text, daemonGone: gone))
        case .networkStatus(let status):
            network = status
        case .update(let status):
            receiveUpdate(status)
        case .frontendPrefsChanged(let changed):
            if changed.frontend == Pins.frontend, changed.keys.isEmpty || changed.keys.contains(Pins.key) {
                await Pins.shared.load()
            }
        case .resync:
            guard let api else { return }
            let snapshotState = try await api.getPlayerState(.init(), options: Self.probe)
            revision = nil
            queueRevision = snapshotState.queue.rev
            show(snapshotState)
            if let snapshot = try? await api.getJobs(.init(), options: Self.probe) {
                jobs = Self.runningJobs(in: snapshot)
                stoppingJobs.formIntersection(jobs.keys)
            }
            await reloadEverything()
            if let job = jobs.values.first(where: { $0.kind == .download }) { Downloads.shared.refresh(id: job.id) }
            await Pins.shared.load()
            attempts = 0
            notices.reconnected()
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
            playbackError = state.error.displayMessage
            notices.record(.init(level: .error, text: state.error.displayMessage), show: false)
        }
        let external = state.hasExternal ? state.external : nil
        if external != self.external { self.external = external }
        let output = state.hasOutput ? state.output : nil
        if output != self.output { self.output = output }
        self.state = state
        let speed = state.speed > 0 ? Double(state.speed) : 1
        if speed != self.speed { self.speed = speed }
        clockOffset = Double(state.nowMs) - ProcessInfo.processInfo.systemUptime * 1000
        let anchor = state.hasPosition ? state.position : .init()
        if anchor != self.anchor { self.anchor = anchor }
        let track = state.hasFading ? state.fading.row : (state.hasRow ? state.row : nil)
        if track != self.track {
            let previous = self.track?.key
            self.track = track
            let artwork = track?.hasArtwork == true ? track?.artwork : nil
            if playingArtwork != artwork { playingArtwork = artwork }
            if connected, let track, previous != track.key { announce(track) }
        }
        sleepTimer = SleepTimer(state)
        var loading = false
        if case .loading = state.intent.kind { loading = true }
        let playing = loading || state.phase == .playing
        if playing != self.playing { self.playing = playing }
        if loading != self.loading { self.loading = loading }
        if buffered != state.buffered { buffered = state.buffered }
        if !holdingVolume {
            if state.volume != volume { volume = state.volume }
            if state.muted != muted { muted = state.muted }
        }
        guard state.queue.rev >= queueRevision else { return }
        let context = state.queue.hasContext ? state.queue.context : nil
        if context != self.context { self.context = context }
        if state.queue.shuffle != shuffle { shuffle = state.queue.shuffle }
        if state.queue.loop != loop { loop = state.queue.loop }
        let index = state.queue.hasIndex ? state.queue.index : nil
        if index != queueIndex { queueIndex = index }
        if state.queue.length != queueLength { queueLength = state.queue.length }
        if state.queue.rev != queueRevision { queueRevision = state.queue.rev }
    }

    private(set) var refreshing = false
    private(set) var switching = false
    /// The window holds the old page behind the switch only this long; a slow source's page then
    /// comes up and fills in as its reads land.
    private(set) var handingOver = false

    func refresh() {
        guard !refreshing else { return }
        refreshing = true
        raise(.init(level: .info, text: fluent("mac_refreshing_everything") + "…"))
        Task {
            defer { refreshing = false }
            await reloadEverything()
            await Pins.shared.load()
        }
    }

    private func reloadEverything() async {
        async let favorites: Void = loadFavorites()
        async let sources: Void = loadSources()
        async let playlists: Void = loadPlaylists()
        _ = await (favorites, sources, playlists)
        if let api {
            network = (try? await api.getNetworkStatus(.init())) ?? network
            if let status = try? await api.getUpdateStatus(.init()) { receiveUpdate(status) }
        }
        configRevision += 1
        for table in Kopuz_V1_Table.allCases {
            generations[table]?.value += 1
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
        guard let api, let answer = try? await api.getFavorites(.init()) else { return }
        receiveFavorites(Set(answer.refs))
    }

    func receiveFavorites(_ keys: Set<String>) {
        favorites = keys
        confirmedFavorites = keys
        hasFavorites = !keys.isEmpty
    }

    func raise(_ notice: Notice) {
        let show = notice.wanted(in: .standard)
        notices.record(notice, show: show)
        guard show, let timeout = notice.timeout else { return }
        let id = notice.id
        Task { [weak self] in
            try? await Task.sleep(for: timeout)
            self?.dismissNotice(id)
        }
    }

    func dismissNotice(_ id: UUID) { notices.visible.removeAll { $0.id == id } }
    func markSeen() { notices.unseen = 0 }
    func clearNotices() {
        notices.history.removeAll()
        markSeen()
    }

    /// Run `call`, and show what went wrong as a notice instead of dropping it.
    /// A call the caller gave up on, such as a page's load when it closes, is not an error.
    func perform<Value: Sendable>(_ call: @escaping @Sendable (KopuzClient) async throws -> Value) async -> Value? {
        guard let api else { return nil }
        do {
            return try await call(api)
        } catch {
            if !Task.isCancelled, !Self.cancelled(error) {
                raise(.failure(error))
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
        guard let api, let answer = try? await api.getSources(.init()) else { return }
        if activeSource?.id != answer.sources.first(where: \.active)?.id {
            playbackError = nil
            // The old source's list says nothing about the new one's playlists and folders.
            playlistsLoaded = false
            playlistsFailure = nil
            CatalogCache.shared.clear()
            CatalogChanges.shared.clear()
            Downloads.shared.clear()
        }
        sources = answer.sources
    }

    func loadPlaylists() async {
        guard let api else { return }
        do {
            let answer = try await api.getPlaylists(.init())
            playlists = answer.playlists
            folders = answer.folders
            playlistsLoaded = true
            playlistsFailure = nil
        } catch {
            if !Self.cancelled(error) { playlistsFailure = Self.describe(error) }
        }
    }

    nonisolated static func bundledDaemon(in directory: URL) -> URL? {
        let helper = directory.deletingLastPathComponent()
            .appendingPathComponent("Helpers/Kopuz.app/Contents/MacOS/kopuzd")
        return [helper, directory.appendingPathComponent("kopuzd")].first {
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
        let local = Bundle.main.executableURL?.deletingLastPathComponent()
        let installed = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "moe.kopuz.kopuz")?
            .appendingPathComponent("Contents/MacOS")
        if let program = ProcessInfo.processInfo.environment["KOPUZD"], !program.isEmpty {
            process.executableURL = URL(fileURLWithPath: program)
        } else if let program = local.flatMap(bundledDaemon) ?? installed.flatMap(bundledDaemon) {
            process.executableURL = program
        } else {
            process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
            process.arguments = ["kopuzd"]
        }
        process.arguments = (process.arguments ?? []) + ["--socket", socket, "--exit-with-app"]
        process.standardInput = nil
        process.standardOutput = nil
        process.standardError = nil
        try process.run()
        return process
    }

    func stop() { send { try await $0.stop(.init()) } }

    func toggle() {
        if track != nil { playing.toggle() }
        send { try await $0.toggle(.init()) }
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

    private(set) var requestedVersion: Kopuz_V1_TrackVersion?

    func setVersion(_ version: Kopuz_V1_TrackVersion) {
        guard requestedVersion == nil, capabilities.musicVideos, track?.counterpart.version == version else { return }
        requestedVersion = version
        Task {
            defer { requestedVersion = nil }
            guard let result = await perform({ try await $0.setVersion(.with { $0.version = version }) }),
                  state.rev < result.rev, let latest = try? await api?.getPlayerState(.init()) else { return }
            show(latest)
        }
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

    func setVolume(_ volume: Float) {
        let volume = min(1, max(0, volume))
        self.volume = volume
        muted = false
        send { try await $0.setVolume(.with { $0.volume = volume }) }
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

    func setFavorite(_ key: String, _ favorite: Bool) {
        if favorite { favorites.insert(key) } else { favorites.remove(key) }
        let source = activeSource?.id
        Task { [self] in
            let done = await perform { try await $0.setFavorite(.with {
                $0.key = key
                $0.favorite = favorite
            }) }
            if done == nil {
                if favorite { favorites.remove(key) } else { favorites.insert(key) }
                await loadFavorites()
            } else if source == activeSource?.id {
                if favorite { confirmedFavorites.insert(key) } else { confirmedFavorites.remove(key) }
                hasFavorites = !confirmedFavorites.isEmpty
                CatalogChanges.shared.changedFavorite(key, on: favorite)
                guard !favorite else { return }
                raise(.init(level: .info, text: fluent("unfavorited_count", ["count": "1"])) { [weak self] in
                    guard let self, activeSource?.id == source else { return }
                    setFavorite(key, true)
                })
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
    func start(_ context: Kopuz_V1_QueueContext, at index: Int? = nil, shuffle: Bool? = nil) async -> Bool {
        let mix = context.isMix
        if mix { raise(Notice(level: .info, text: fluent("mac_starting_station") + "…")) }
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
            let what = tracks.count == 1 ? tracks[0].title : counted(tracks.count, .song)
            raise(Notice(level: .info, text: next
                ? fluent("mac_arg1_plays_next", ["v1": "\(what)"])
                : fluent("mac_added_arg1_to_queue", ["v1": "\(what)"])))
        }
    }

    func selectSource(_ id: String) {
        Task { _ = await activateSource(id) }
    }

    func activateSource(_ id: String) async -> Bool {
        guard !switching else { return false }
        if activeSource?.id == id { return true }
        switching = true
        handingOver = true
        CatalogCache.shared.clear()
        let patience = Task {
            try? await Task.sleep(for: .milliseconds(1500))
            if !Task.isCancelled { handingOver = false }
        }
        defer {
            patience.cancel()
            switching = false
            handingOver = false
        }
        guard await perform({ try await $0.selectSource(.with { $0.id = id }) }) != nil else { return false }
        Shell.shared.sourceChanged()
        await reloadEverything()
        return activeSource?.id == id
    }

    @ObservationIgnored private var queueWrite: Task<Void, Never>?

    func editQueue(_ op: Kopuz_V1_QueueEditRequest.OneOf_Op, success: Notice? = nil) {
        editQueue([op], success: success)
    }

    /// Keep a multi-row edit and its undo in play order. On failure reread the server's
    /// queue, since an earlier operation in the batch may already have succeeded.
    func editQueue(_ operations: [Kopuz_V1_QueueEditRequest.OneOf_Op], success: Notice? = nil) {
        let previous = queueWrite
        let source = activeSource?.id
        queueWrite = Task {
            await previous?.value
            for op in operations {
                guard source == activeSource?.id,
                      await perform({ try await $0.editQueue(.with { $0.op = op }) }) != nil else {
                    queueEpoch += 1
                    return
                }
            }
            if let success { raise(success) }
        }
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

    @ObservationIgnored private var synced: [String: Set<Kopuz_V1_JobKind>] = [:]

    func syncOnce(_ kind: Kopuz_V1_JobKind) {
        guard let source = activeSource, source.authenticated, capabilities.sync,
              network.offlineMode == .off, !network.internetDown,
              kind == .playlistSync ? !capabilities.folders : !capabilities.scanFolders,
              !jobs.values.contains(where: { $0.kind == kind }),
              synced[source.id, default: []].insert(kind).inserted else { return }
        startJob(kind)
    }

    var musicFolders: [String] {
        guard let field = activeSource?.settings.first(where: { $0.key == "directories" }), field.hasValue else { return [] }
        return (try? JSONDecoder().decode([String].self, from: Data(field.value.utf8))) ?? []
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

    /// A playlist named after `folder`, holding every song under it.
    func createPlaylist(fromFolder folder: URL) async {
        guard let api else { return }
        let prefix = folder.path.hasSuffix("/") ? folder.path : folder.path + "/"
        do {
            let songs = try await readAll { page in
                let result = try await api.getFolderTracks(.with { $0.prefix = prefix; $0.page = page })
                return (result.items, result.total)
            }
            createPlaylist(folder.lastPathComponent, with: songs)
        } catch {
            raise(.failure(error))
        }
    }

    func add(_ tracks: [Track], to playlist: Playlist) {
        add(keys: tracks.map(\.key), to: playlist)
    }

    func add(keys: [String], to playlist: Playlist) {
        var existing = Set(playlist.trackKeys)
        let additions = keys.filter { existing.insert($0).inserted }
        guard !additions.isEmpty else {
            raise(.init(level: .info, text: fluent("playlist_already_holds", ["playlist": playlist.name])))
            return
        }
        Task {
            if await perform({ try await $0.addPlaylistTracks(.with {
                $0.id = playlist.id
                $0.keys = additions
            }) }) != nil {
                raise(.init(level: .info, text: fluent("playlist_tracks_added", [
                    "count": "\(additions.count)", "playlist": playlist.name,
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
    var job: Kopuz_V1_JobKind?
    var daemonGone = false
    var song = false
    var repeats = 1
    var actionLabel: String?
    var undo: (@MainActor () -> Void)?

    static func failure(_ error: any Error) -> Self {
        let rpc = error as? RPCError
        return Notice(level: .error, text: Daemon.describe(error),
                      daemonGone: rpc?.code == .unavailable && rpc?.cause != nil)
    }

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
