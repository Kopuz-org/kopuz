import KopuzProto
import SwiftUI

/// Browser profiles already signed in to `service`, each usable without signing in again. Looking
/// for them reads the browsers' cookies, which can ask for the Keychain, so it waits for a click.
struct BrowserSessionRows: View {
    private var daemon: Daemon { .shared }
    let service: String
    let busy: Bool
    let use: (Kopuz_V1_BrowserSession) async -> Void
    @State private var sessions: [Kopuz_V1_BrowserSession]?
    @State private var looking = false
    @State private var importing: String?

    var body: some View {
        if let sessions, !sessions.isEmpty {
            ForEach(sessions, id: \.id) { session in
                LabeledContent {
                    Button(fluent(importing == session.id ? "browser_session_importing" : "browser_session_use")) {
                        importing = session.id
                        Task {
                            await use(session)
                            importing = nil
                        }
                    }
                    .disabled(busy || importing != nil)
                } label: {
                    Text(verbatim: "\(session.browser) · \(session.profile)")
                    if session.hasAccount { Text(session.account) }
                }
            }
        } else {
            LabeledContent {
                HStack(spacing: 8) {
                    if looking { ProgressView().controlSize(.small) }
                    Button("Find Sessions") { look() }
                        .disabled(busy || looking)
                }
            } label: {
                Text("Use a browser’s session")
                Text(looking ? fluent("browser_sessions_checking")
                    : sessions == nil ? fluent("browser_session_help")
                    : String(localized: "No signed-in browser was found for this service."))
            }
        }
    }

    private func look() {
        looking = true
        Task {
            if let found = await daemon.perform({ [service] in try await $0.getBrowserSessions(.with { $0.service = service }) }) {
                sessions = found.sessions
            }
            looking = false
        }
    }
}
