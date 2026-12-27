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
        ScrollActivity.start()
        // All player windows share one subscription, including when the library is closed.
        Task { await Daemon.shared.run() }
    }

    /// Music plays on without the library window, and the Mini Player may still be open.
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard Daemon.shared.pausesOnQuit else { return .terminateNow }
        Task {
            await Daemon.shared.pauseForQuit()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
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
    /// equivalent it would also take the spaces typed into search. A focused control keeps its
    /// Space, except a list, which has no use for it.
    @MainActor
    private static func playPause(on event: NSEvent) -> Bool {
        guard event.keyCode == 49,
              event.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting(.capsLock).isEmpty,
              let window = event.window, window.attachedSheet == nil,
              window.sheetParent == nil, !event.isARepeat,
              !(window.firstResponder is NSControl) || window.firstResponder is NSTableView, !NSApp.isFullKeyboardAccessEnabled,
              !(window.firstResponder is NSText),
              Daemon.shared.track != nil else { return false }
        Daemon.shared.toggle()
        return true
    }
}

@main
struct KopuzApp: App {
    @Environment(\.openWindow) private var openWindow
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some Scene {
        Window("Kopuz", id: "main") {
            ContentView()
                .modifier(WindowLayout())
                .modifier(AppAppearance())
                .modifier(LinkHandler())
                .frame(minWidth: 900, minHeight: 560)
                .frame(idealWidth: 1280, idealHeight: 800)
        }
        .defaultSize(width: 1280, height: 800)
        .windowToolbarStyle(.unified)
        .commands {
            SidebarCommands()
            InspectorCommands()
            CommandMenu("Controls") {
                Button(daemon.playing ? "Pause" : "Play") { daemon.toggle() }
                Button("Stop") { daemon.stop() }.disabled(daemon.track == nil)
                item(.next)
                item(.previous)
                item(.seekForward)
                item(.seekBack)
                Divider()
                Button(daemon.shuffle ? "Turn Off Shuffle" : "Shuffle") { daemon.toggleShuffle() }
                    .keyboardShortcut(.shuffle)
                item(.loop)
                PlaybackOptions()
                if daemon.track != nil {
                    Divider()
                    mainItem(.currentSong)
                    Button("Start Station from Song") {
                        if let track = daemon.track { daemon.play(.trackRadio(track.key)) }
                    }
                    .disabled(!daemon.capabilities.trackRadio)
                }
                Divider()
                item(.volumeUp)
                item(.volumeDown)
                Button(daemon.muted ? "Unmute" : "Mute") { daemon.toggleMute() }
                    .keyboardShortcut(.mute)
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
                Button("New Playlist…") { inMain { Command.newPlaylist.run() } }
                    .keyboardShortcut(.newPlaylist)
                    .disabled(daemon.capabilities.playlists == .none)
                Button("Import Playlist…") { inMain { shell.importingPlaylist = true } }
                    .disabled(daemon.capabilities.playlists == .none)
            }
            CommandGroup(after: .sidebar) {
                Button("Command Palette…") { inMain { Command.palette.run() } }
                    .keyboardShortcut(.palette)
                Divider()
                mainItem(.nowPlaying)
                Button("Mini Player") { openWindow(id: "mini") }
                Button("Now Playing in Separate Window") { openWindow(id: "presentation") }
                Divider()
                mainItem(.queue)
                mainItem(.lyrics)
                Divider()
                mainItem(.back).disabled(shell.path.isEmpty || shell.fullPlayer)
                mainItem(.forward).disabled(!shell.canGoForward || shell.fullPlayer)
                mainItem(.home)
                mainItem(.library)
                mainItem(.discover)
                mainItem(.radio)
            }
        }

        PlayerWindows()

        Settings {
            SettingsView()
                .modifier(AppLanguage())
        }
    }

    private func item(_ command: Command) -> some View {
        Button(command.title) { command.run() }
            .keyboardShortcut(command)
    }

    /// A command that shows something in the library window, opened first when it is closed.
    private func mainItem(_ command: Command) -> some View {
        Button(command.title) { inMain { command.run() } }
            .keyboardShortcut(command)
    }

    private func inMain(_ action: () -> Void) {
        openWindow(id: "main")
        action()
    }
}
