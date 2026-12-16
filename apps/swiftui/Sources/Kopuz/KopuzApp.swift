import AppKit
import SwiftUI

/// Run as a regular app with a Dock icon and menu bar even when started as a bare binary.
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var spaceMonitor: Any?

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        if ProcessInfo.processInfo.environment["KOPUZ_BACKGROUND"] != "1" { NSApp.activate() }
        spaceMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if event.characters == "?", event.window === PlayerWindow.library, event.window?.attachedSheet == nil,
               !(event.window?.firstResponder is NSText), !Palette.shared.isOpen,
               event.modifierFlags.intersection([.command, .option, .control]).isEmpty {
                Shell.shared.showingShortcuts = true
                return nil
            }
            return Self.keepForText(event) || PlayerWindow.escape(event) || Shell.shared.libraryShortcut(event) || Self.playPause(on: event) ? nil : event
        }
        ScrollActivity.start()
        // All player windows share one subscription, including when the library is closed.
        Task { await Daemon.shared.run() }
        #if KOPUZ_PERF
        PerfScenarios.startIfRequested()
        #endif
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
              window.sheetParent == nil, !event.isARepeat,
              !(window.firstResponder is NSControl), !NSApp.isFullKeyboardAccessEnabled,
              !(window.firstResponder is NSText),
              Daemon.shared.track != nil else { return false }
        Daemon.shared.toggle()
        return true
    }
}

@main
enum KopuzLauncher {
    @MainActor static func main() {
        configureScrollBars()
        KopuzApp.main()
    }

    // AppKit caches the preference before the first window. Keep this override in the
    // process's volatile domain so Follow System leaves the user's settings intact.
    static func configureScrollBars(in defaults: UserDefaults = .standard) {
        guard !defaults.bool(forKey: "scrollBars.followSystem") else { return }
        var arguments = defaults.volatileDomain(forName: UserDefaults.argumentDomain)
        arguments["AppleShowScrollBars"] = "WhenScrolling"
        defaults.setVolatileDomain(arguments, forName: UserDefaults.argumentDomain)
    }
}

struct KopuzApp: App {
    @Environment(\.openWindow) private var openWindow
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some Scene {
        Window("Kopuz", id: "main") {
            ContentView()
                .background(LibraryWindowReader())
                .onAppear { PlaybackMenu.shared.configure(openWindow) }
                .modifier(WindowLayout())
                .modifier(AppAppearance())
                .modifier(LinkHandler())
                .frame(minWidth: 900, minHeight: 560)
                .frame(idealWidth: 1280, idealHeight: 800)
        }
        .defaultSize(width: 1280, height: 800)
        .handlesExternalEvents(matching: ["file:", "kopuz:"])
        .defaultLaunchBehavior(.presented)
        .onChange(of: daemon.connected) { _, connected in
            if connected, PlayerWindow.library == nil, !CommandLine.arguments.dropFirst().isEmpty {
                openWindow(id: "main")
            }
        }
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
                    item(.currentSong)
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
            CommandGroup(after: .help) {
                Button("Keyboard Shortcuts…") {
                    PlayerWindow.showLibrary(openWindow)
                    shell.showingShortcuts = true
                }
            }
            CommandGroup(after: .newItem) {
                Button("New Playlist…") { Command.newPlaylist.run() }
                    .keyboardShortcut(.newPlaylist)
                    .disabled(daemon.capabilities.playlists == .none)
                Button("Import Playlist…") { shell.importingPlaylist = true }
                    .disabled(daemon.capabilities.playlists == .none)
            }
            CommandGroup(after: .sidebar) {
                Button("Command Palette…") { Command.palette.run() }
                    .keyboardShortcut(.palette)
                Divider()
                item(.nowPlaying)
                Button("Mini Player") { PlayerWindow.toggleMini(openWindow) }
                    .keyboardShortcut("m", modifiers: [.control])
                if NSScreen.screens.count > 1 {
                    Button("Player on Other Display") { openWindow(id: "presentation") }
                }
                Divider()
                item(.queue)
                item(.lyrics)
                Divider()
                item(.back).disabled(!shell.canGoBack || shell.fullPlayer)
                item(.forward).disabled(!shell.canGoForward || shell.fullPlayer)
                item(.home)
                item(.library)
                item(.discover)
                item(.radio)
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
}
