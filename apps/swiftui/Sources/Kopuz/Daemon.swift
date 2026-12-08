import AppKit
import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2
import KopuzProto
import Observation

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
    private(set) var state = Kopuz_V1_PlayerState()
    private(set) var favorites: Set<String> = []
    private(set) var sources: [Source] = []
    private(set) var playlists: [Playlist] = []
    private(set) var folders: [Kopuz_V1_PlaylistFolderInfo] = []
    /// Bumped per table when the daemon says its rows changed, so pages reload with `.task(id:)`.
    private(set) var generations: [Kopuz_V1_Table: Int] = [:]
    private(set) var queueRevision: UInt64 = 0

    private var anchor = Kopuz_V1_PositionAnchor()
    @ObservationIgnored private var clockOffset: Double = 0
    @ObservationIgnored private(set) var api: KopuzClient?

    var track: Track? { state.hasRow ? state.row : nil }
    var activeSource: Source? { sources.first(where: \.active) }
    var capabilities: Kopuz_V1_SourceCapabilities { activeSource?.capabilities ?? .init() }
    var shuffle: Bool { state.queue.shuffle }
    var loop: Kopuz_V1_LoopMode { state.queue.loop }

    /// Optimistic, like the other frontends: a track that is loading already shows the pause glyph.
    var playing: Bool {
        if case .loading = state.intent.kind { return true }
        return state.phase == .playing
    }

    var duration: TimeInterval {
        guard let track, track.hasDurationMs else { return 0 }
        return Double(track.durationMs) / 1000
    }

    func generation(_ table: Kopuz_V1_Table) -> Int { generations[table, default: 0] }

    /// Where the playhead is now, interpolated from the last anchor on the daemon's clock.
    func position(at uptime: TimeInterval = ProcessInfo.processInfo.systemUptime) -> TimeInterval {
        var ms = Double(anchor.ms)
        if anchor.playing {
            ms += max(0, uptime * 1000 + clockOffset - Double(anchor.atMs))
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

    /// Connect, and keep reconnecting for as long as the window lives.
    func run() async {
        let transport: HTTP2ClientTransport.Posix
        do {
            transport = try HTTP2ClientTransport.Posix(
                target: .unixDomainSocket(path: Self.socketPath, authority: "localhost"),
                transportSecurity: .plaintext
            )
        } catch {
            status = error.localizedDescription
            return
        }
        let client = GRPCClient(transport: transport)
        api = KopuzClient(wrapping: client)
        await withTaskGroup(of: Void.self) { group in
            group.addTask { try? await client.runConnections() }
            group.addTask { await self.follow() }
            await group.next()
            client.beginGracefulShutdown()
            group.cancelAll()
        }
    }

    private func follow() async {
        var starts = 0
        while !Task.isCancelled {
            guard let api else { return }
            do {
                show(try await api.getPlayerState(.init()))
                connected = true
                status = ""
                starts = 0
                await reloadEverything()
                try await api.subscribe(.init()) { response in
                    for try await envelope in response.messages {
                        await self.handle(envelope.event)
                    }
                }
                connected = false
                status = String(localized: "kopuzd closed the connection")
            } catch {
                connected = false
                status = String(describing: error)
                if starts < 3 {
                    starts += 1
                    Self.startDaemon()
                }
            }
            try? await Task.sleep(for: .seconds(2))
        }
    }

    private func handle(_ event: Kopuz_V1_Event) async {
        switch event.kind {
        case .playerState(let state):
            show(state)
        case .position(let position):
            anchor = .with {
                $0.ms = position.positionMs
                $0.atMs = position.atMs
                $0.playing = position.playing
            }
        case .queueChanged(let change):
            queueRevision = change.rev
        case .libraryInvalidated(let invalidated):
            generations[invalidated.table, default: 0] += 1
            switch invalidated.table {
            case .favorites: await loadFavorites()
            case .playlists: await loadPlaylists()
            default: break
            }
        case .sourceStatus, .configChanged:
            await loadSources()
        case .resync:
            if let state = try? await api?.getPlayerState(.init()) {
                show(state)
            }
            await reloadEverything()
        default:
            break
        }
    }

    private func show(_ state: Kopuz_V1_PlayerState) {
        self.state = state
        clockOffset = Double(state.nowMs) - ProcessInfo.processInfo.systemUptime * 1000
        anchor = state.hasPosition ? state.position : .init()
        if state.queue.rev != queueRevision {
            queueRevision = state.queue.rev
        }
    }

    private func reloadEverything() async {
        async let favorites: Void = loadFavorites()
        async let sources: Void = loadSources()
        async let playlists: Void = loadPlaylists()
        _ = await (favorites, sources, playlists)
        for table in Kopuz_V1_Table.allCases {
            generations[table, default: 0] += 1
        }
        queueRevision &+= 1
    }

    private func loadFavorites() async {
        guard let api, let answer = try? await api.getFavorites(.init()) else { return }
        favorites = Set(answer.refs)
    }

    private func loadSources() async {
        guard let api, let answer = try? await api.getSources(.init()) else { return }
        sources = answer.sources
    }

    private func loadPlaylists() async {
        guard let api, let answer = try? await api.getPlaylists(.init()) else { return }
        playlists = answer.playlists
        folders = answer.folders
    }

    /// `KOPUZD`, else a kopuzd beside this binary, the way `client::launch` looks; then the one the
    /// installed Kopuz app ships, so this app runs on a Mac that has Kopuz; else the one on `PATH`.
    private nonisolated static func startDaemon() {
        let environment = ProcessInfo.processInfo.environment
        let process = Process()
        let beside = Bundle.main.executableURL?.deletingLastPathComponent().appendingPathComponent("kopuzd")
        let installed = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "moe.kopuz.kopuz")?
            .appendingPathComponent("Contents/MacOS/kopuzd")
        let executable = { (url: URL?) in url.map { FileManager.default.isExecutableFile(atPath: $0.path) } ?? false }
        if let program = environment["KOPUZD"], !program.isEmpty {
            process.executableURL = URL(fileURLWithPath: program)
        } else if executable(beside) {
            process.executableURL = beside
        } else if executable(installed) {
            process.executableURL = installed
        } else {
            process.executableURL = URL(fileURLWithPath: "/usr/bin/env")
            process.arguments = ["kopuzd"]
        }
        process.arguments = (process.arguments ?? []) + ["--socket", socketPath, "--exit-with-app"]
        process.standardInput = nil
        process.standardOutput = nil
        process.standardError = nil
        try? process.run()
    }

    func toggle() { send { try await $0.toggle(.init()) } }
    func next() { send { try await $0.next(.init()) } }
    func previous() { send { try await $0.previous(.init()) } }

    func seek(to seconds: TimeInterval) {
        let ms = UInt64(max(0, seconds) * 1000)
        anchor.ms = ms
        anchor.atMs = UInt64(max(0, ProcessInfo.processInfo.systemUptime * 1000 + clockOffset))
        send { try await $0.seek(.with { $0.positionMs = ms }) }
    }

    func setVolume(_ volume: Float) {
        state.volume = volume
        send { try await $0.setVolume(.with { $0.volume = volume }) }
    }

    func toggleMute() {
        let muted = !state.muted
        state.muted = muted
        send { try await $0.setMuted(.with { $0.muted = muted }) }
    }

    func toggleShuffle() {
        let shuffle = !state.queue.shuffle
        state.queue.shuffle = shuffle
        send { try await $0.setMode(.with { $0.shuffle = shuffle }) }
    }

    func cycleLoop() {
        let loop: Kopuz_V1_LoopMode = switch state.queue.loop {
        case .queue: .track
        case .track: .none
        default: .queue
        }
        state.queue.loop = loop
        send { try await $0.setMode(.with { $0.loop = loop }) }
    }

    func jump(to index: UInt32) {
        send { try await $0.editQueue(.with { $0.jump = .with { $0.index = index } }) }
    }

    func isFavorite(_ key: String) -> Bool { favorites.contains(key) }

    func setFavorite(_ key: String, _ favorite: Bool) {
        if favorite { favorites.insert(key) } else { favorites.remove(key) }
        guard let api else { return }
        Task {
            do {
                _ = try await api.setFavorite(.with {
                    $0.key = key
                    $0.favorite = favorite
                })
            } catch {
                await loadFavorites()
            }
        }
    }

    /// Replace the queue with `context` and start at `index` of it.
    func play(_ context: Kopuz_V1_QueueContext, at index: Int? = nil, shuffle: Bool? = nil) {
        guard let api else { return }
        Task {
            _ = try? await api.setQueue(.with {
                $0.mode = .replace
                $0.context = context
                if let index { $0.startIndex = UInt32(index) }
                if let shuffle { $0.shuffle = shuffle }
            })
        }
    }

    func play(tracks: [Track], at index: Int = 0, shuffle: Bool? = nil) {
        play(.with { $0.tracks = .with { $0.keys = tracks.map(\.key) } }, at: index, shuffle: shuffle)
    }

    func enqueue(_ tracks: [Track], next: Bool) {
        guard let api else { return }
        Task {
            _ = try? await api.setQueue(.with {
                $0.mode = next ? .playNext : .append
                $0.context = .with { $0.tracks = .with { $0.keys = tracks.map(\.key) } }
            })
        }
    }

    func selectSource(_ id: String) {
        guard let api else { return }
        Task {
            _ = try? await api.selectSource(.with { $0.id = id })
            await reloadEverything()
        }
    }

    private func send(_ command: @escaping @Sendable (KopuzClient) async throws -> Kopuz_V1_MutationResult) {
        guard let api else { return }
        Task { _ = try? await command(api) }
    }
}

extension Kopuz_V1_QueueContext {
    static func album(_ id: String) -> Self { .with { $0.album = .with { $0.id = id } } }
    static func playlist(_ id: String) -> Self { .with { $0.playlist = .with { $0.id = id } } }
    static func artist(_ key: String) -> Self { .with { $0.artistKey = key } }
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
