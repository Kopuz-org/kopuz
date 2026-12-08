import Foundation
import GRPCCore
import GRPCNIOTransportHTTP2
import KopuzProto
import Observation

/// The one connection to kopuzd: finds its socket, starts it when nothing answers, and follows the
/// event stream. Views read daemon state from here and send every command through it.
@MainActor
@Observable
final class Daemon {
    struct Track: Equatable {
        var title: String
        var artist: String
        var album: String
    }

    private(set) var connected = false
    private(set) var status = ""
    private(set) var playing = false
    private(set) var track: Track?

    @ObservationIgnored private var kopuz: Kopuz_V1_Kopuz.Client<HTTP2ClientTransport.Posix>?

    /// The socket kopuzd serves on, as `proto::default_socket_path` names it on macOS.
    nonisolated static var socketPath: String {
        let environment = ProcessInfo.processInfo.environment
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
        kopuz = Kopuz_V1_Kopuz.Client(wrapping: client)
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
            guard let kopuz else { return }
            do {
                show(try await kopuz.getPlayerState(Kopuz_V1_GetPlayerStateRequest()))
                connected = true
                status = ""
                starts = 0
                try await kopuz.subscribe(Kopuz_V1_SubscribeRequest()) { response in
                    for try await envelope in response.messages {
                        await self.handle(envelope.event)
                    }
                }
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
        case .resync:
            if let state = try? await kopuz?.getPlayerState(Kopuz_V1_GetPlayerStateRequest()) {
                show(state)
            }
        default:
            break
        }
    }

    private func show(_ state: Kopuz_V1_PlayerState) {
        playing = state.phase == .playing
        track = state.hasRow ? Track(title: state.row.title, artist: state.row.artist, album: state.row.album) : nil
    }

    /// `KOPUZD`, else a kopuzd beside this binary, else the one on `PATH`, the way `client::launch` looks.
    private nonisolated static func startDaemon() {
        let environment = ProcessInfo.processInfo.environment
        let process = Process()
        let beside = Bundle.main.executableURL?.deletingLastPathComponent().appendingPathComponent("kopuzd")
        if let program = environment["KOPUZD"], !program.isEmpty {
            process.executableURL = URL(fileURLWithPath: program)
        } else if let beside, FileManager.default.isExecutableFile(atPath: beside.path) {
            process.executableURL = beside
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

    func toggle() { send { try await $0.toggle(Kopuz_V1_ToggleRequest()) } }
    func next() { send { try await $0.next(Kopuz_V1_NextRequest()) } }
    func previous() { send { try await $0.previous(Kopuz_V1_PreviousRequest()) } }

    private func send(_ command: @escaping @Sendable (Kopuz_V1_Kopuz.Client<HTTP2ClientTransport.Posix>) async throws -> Kopuz_V1_MutationResult) {
        guard let kopuz else { return }
        Task { _ = try? await command(kopuz) }
    }
}
