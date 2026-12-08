import SwiftUI

@main
struct KopuzApp: App {
    @State private var daemon = Daemon()

    var body: some Scene {
        WindowGroup("Kopuz") {
            ContentView()
                .environment(daemon)
                .frame(minWidth: 720, minHeight: 460)
                .task { await daemon.run() }
        }
    }
}
