import AppKit
import GRPCCore
import KopuzProto
import SwiftUI
import Testing
@testable import Kopuz

@Test @MainActor func resyncWithdrawsOnlyDaemonErrors() async throws {
    let player = Daemon()
    try await player.handle(.with { $0.notice.level = .error; $0.notice.code = "daemon_gone" })
    #expect(player.notice?.daemonGone == true)
    var notices = player.notices
    let failure = RPCError(code: .unavailable, message: "offline", cause: URLError(.cannotConnectToHost))
    notices.record(.failure(failure), show: true)
    let source = RPCError(code: .unavailable, message: "server")
    notices.record(.failure(source), show: true)
    notices.reconnected()
    #expect(notices.unseen == 1)
    #expect(notices.history.map(\.text) == [source.displayMessage])
    #expect(notices.visible == notices.history)
    #expect(notices.visible.first?.timeout == nil)
    #expect(activityBadge(0) == nil)
    #expect(activityBadge(9) == Text(verbatim: "9"))
    #expect(activityBadge(10) == Text(verbatim: "9+"))
}
