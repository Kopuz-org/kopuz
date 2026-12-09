import AppKit
import SwiftUI

/// Run as a regular app with a Dock icon and menu bar even when started as a bare binary.
final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        NSApp.activate()
    }
}

@main
struct KopuzApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some Scene {
        Window("Kopuz", id: "main") {
            ContentView()
                .frame(minWidth: 900, minHeight: 560)
                .frame(idealWidth: 1280, idealHeight: 800)
                .task { await daemon.run() }
        }
        .defaultSize(width: 1280, height: 800)
        .windowToolbarStyle(.unified)
        .commands {
            SidebarCommands()
            InspectorCommands()
            CommandMenu("Controls") {
                Button(daemon.playing ? "Pause" : "Play") { daemon.toggle() }
                    .keyboardShortcut(.space, modifiers: [])
                Button("Next") { daemon.next() }
                    .keyboardShortcut(.rightArrow, modifiers: .command)
                Button("Previous") { daemon.previous() }
                    .keyboardShortcut(.leftArrow, modifiers: .command)
                Divider()
                Button(daemon.shuffle ? "Turn Off Shuffle" : "Shuffle") { daemon.toggleShuffle() }
                Button("Repeat") { daemon.cycleLoop() }
                    .keyboardShortcut("r", modifiers: .command)
                if let track = daemon.track {
                    Divider()
                    Button("Go to Current Song") { shell.openAlbum(of: track) }
                        .keyboardShortcut("l", modifiers: .command)
                    Button("Start Station from Song") { daemon.play(.trackRadio(track.key)) }
                        .disabled(!daemon.capabilities.trackRadio)
                }
                Divider()
                Button("Increase Volume") { daemon.setVolume(min(1, daemon.state.volume + 0.1)) }
                    .keyboardShortcut(.upArrow, modifiers: .command)
                Button("Decrease Volume") { daemon.setVolume(max(0, daemon.state.volume - 0.1)) }
                    .keyboardShortcut(.downArrow, modifiers: .command)
                let palette = Plugins.shared.actions(for: .palette)
                if !palette.isEmpty {
                    Divider()
                    Menu("Plugin Actions") {
                        ForEach(palette, id: \.id) { action in
                            Button(action.hasAsk ? "\(action.label)…" : action.label) {
                                Plugins.shared.run(action, tracks: daemon.track.map { [$0.key] } ?? [])
                            }
                        }
                    }
                }
            }
            CommandGroup(after: .newItem) {
                Button("New Playlist…") { shell.prompt = .newPlaylist([]) }
                    .keyboardShortcut("n", modifiers: .command)
            }
            CommandGroup(after: .sidebar) {
                Button("Now Playing") { shell.fullPlayer.toggle() }
                    .keyboardShortcut("f", modifiers: [.command, .control])
                Divider()
                Button("Show Up Next") { shell.show(.queue) }
                    .keyboardShortcut("u", modifiers: [.command, .option])
                Button("Show Lyrics") { shell.show(.lyrics) }
                    .keyboardShortcut("l", modifiers: [.command, .option])
            }
        }

        Settings {
            SettingsView()
        }
    }
}
