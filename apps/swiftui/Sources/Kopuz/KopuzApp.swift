import AppKit
import SwiftUI

/// Run as a regular app with a Dock icon and menu bar even when started as a bare binary.
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var spaceMonitor: Any?

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        NSApp.activate()
        spaceMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            Self.keepForText(event) || Self.playPause(on: event) ? nil : event
        }
    }

    /// Command and an arrow move the caret in a text field; the Controls menu uses the same keys
    /// for next, previous and volume, and as key equivalents they would win over the field.
    @MainActor
    private static func keepForText(_ event: NSEvent) -> Bool {
        let arrows: Set<UInt16> = [123, 124, 125, 126]
        guard arrows.contains(event.keyCode), event.modifierFlags.contains(.command),
              let text = event.window?.firstResponder as? NSText else { return false }
        text.keyDown(with: event)
        return true
    }

    /// Space plays and pauses, like Music, unless a text field has the focus: as a menu key
    /// equivalent it would also take the spaces typed into search.
    @MainActor
    private static func playPause(on event: NSEvent) -> Bool {
        guard event.keyCode == 49,
              event.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting(.capsLock).isEmpty,
              let window = event.window, window.attachedSheet == nil,
              !(window.firstResponder is NSText),
              Daemon.shared.track != nil else { return false }
        Daemon.shared.toggle()
        return true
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
                Button("Increase Volume") { daemon.setVolume(min(1, daemon.volume + 0.05)) }
                    .keyboardShortcut(.upArrow, modifiers: .command)
                Button("Decrease Volume") { daemon.setVolume(max(0, daemon.volume - 0.05)) }
                    .keyboardShortcut(.downArrow, modifiers: .command)
                let palette = Plugins.shared.actions(for: .palette)
                if !palette.isEmpty {
                    Divider()
                    Menu("Plugin Actions") {
                        ForEach(palette, id: \.self) { action in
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
                Button("Command Palette…") { Palette.shared.isOpen.toggle() }
                    .keyboardShortcut("k", modifiers: .command)
                Divider()
                Button("Now Playing") { shell.fullPlayer.toggle() }
                    .keyboardShortcut("f", modifiers: [.command, .shift])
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
