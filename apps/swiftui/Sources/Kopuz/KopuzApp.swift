import AppKit
import SwiftUI

/// Run as a regular app with a Dock icon and menu bar even when started as a bare binary.
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var spaceMonitor: Any?

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        if ProcessInfo.processInfo.environment["KOPUZ_BACKGROUND"] != "1" { NSApp.activate() }
        spaceMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if event.window === PlayerWindow.library, event.window?.attachedSheet == nil,
               !Palette.shared.isOpen, Self.opensGuide(event.characters, modifiers: event.modifierFlags,
                                                     editing: event.window?.firstResponder is NSText) {
                Shell.shared.showingShortcuts = true
                return nil
            }
            return Self.keepForText(event) || PlayerWindow.escape(event) || Shell.shared.libraryShortcut(event) || Shell.shared.sidebarShortcut(event) || Self.playPause(on: event) ? nil : event
        }
        ScrollActivity.start()
        // All player windows share one subscription, including when the library is closed.
        Task { await Daemon.shared.run() }
        #if KOPUZ_PERF
        PerfScenarios.startIfRequested()
        #endif
    }

    static func opensGuide(_ characters: String?, modifiers: NSEvent.ModifierFlags, editing: Bool) -> Bool {
        characters == "?" && !editing && modifiers.intersection([.command, .option, .control]).isEmpty
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        Shortcuts.shared.reload()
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

    @MainActor static func reservesSpace(_ responder: NSResponder?) -> Bool {
        if responder is NSTableView { return false }
        if responder is NSText || responder is NSControl { return true }
        guard NSApp.isFullKeyboardAccessEnabled,
              let focused = NSApp.accessibilityFocusedUIElement as? NSAccessibilityProtocol,
              let role = focused.accessibilityRole() else { return false }
        return [NSAccessibility.Role.button, .checkBox, .radioButton, .popUpButton, .comboBox, .textField,
                .textArea, .menuButton, .slider, .link].contains(role)
    }

    /// Space plays and pauses, like Music, unless a text field has the focus: as a menu key
    /// equivalent it would also take the spaces typed into search.
    @MainActor
    private static func playPause(on event: NSEvent) -> Bool {
        guard takesSpace(event), Daemon.shared.track != nil else { return false }
        Daemon.shared.toggle()
        return true
    }

    @MainActor static func takesSpace(_ event: NSEvent) -> Bool {
        guard event.keyCode == 49,
              event.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting(.capsLock).isEmpty,
              let window = event.window, window.attachedSheet == nil,
              window.sheetParent == nil, !event.isARepeat else { return false }
        return !reservesSpace(window.firstResponder)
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
                .modifier(LibraryWindowSize())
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
            CommandGroup(before: .sidebar) { SidebarCommand() }
            InspectorCommands()
            CommandMenu(Strings.label("mac_controls", "Controls")) {
                Button(fluent(daemon.playing ? "pause" : "play")) { daemon.toggle() }
                Button(fluent("stop")) { daemon.stop() }.disabled(daemon.track == nil)
                item(.next)
                item(.previous)
                item(.seekForward)
                item(.seekBack)
                Divider()
                Button(daemon.shuffle ? Strings.label("mac_turn_off_shuffle", "Turn Off Shuffle") : fluent("shuffle")) { daemon.toggleShuffle() }
                    .keyboardShortcut(.shuffle)
                item(.loop)
                PlaybackOptions()
                if daemon.track != nil {
                    Divider()
                    item(.currentSong)
                    Button(Strings.label("mac_start_station_from_song", "Start Station from Song")) {
                        if let track = daemon.track { daemon.play(.trackRadio(track.key)) }
                    }
                    .disabled(!daemon.capabilities.trackRadio)
                }
                Divider()
                item(.volumeUp)
                item(.volumeDown)
                Button(fluent(daemon.muted ? "unmute" : "toggle_mute")) { daemon.toggleMute() }
                    .keyboardShortcut(.mute)
                let palette = Plugins.shared.actions(for: .palette)
                if !palette.isEmpty {
                    Divider()
                    Menu(Strings.label("mac_plugin_actions", "Plugin Actions")) {
                        ForEach(palette, id: \.self) { action in
                            Button(action.hasAsk ? "\(action.label)…" : action.label) {
                                Plugins.shared.run(action)
                            }
                        }
                    }
                }
            }
            CommandGroup(after: .help) {
                Button(fluent("keyboard_shortcuts") + "…") {
                    PlayerWindow.showLibrary(openWindow)
                    shell.showingShortcuts = true
                }
            }
            CommandGroup(after: .newItem) {
                Button(Command.newPlaylist.title + "…") { Command.newPlaylist.run() }
                    .keyboardShortcut(.newPlaylist)
                    .disabled(daemon.capabilities.playlists == .none)
                Button(Strings.label("mac_import_playlist", "Import Playlist") + "…") { shell.importingPlaylist = true }
                    .disabled(daemon.capabilities.playlists == .none)
            }
            CommandGroup(after: .sidebar) {
                Button(Command.palette.title + "…") { Command.palette.run() }
                    .keyboardShortcut(.palette)
                Divider()
                item(.nowPlaying)
                Button(Strings.label("mini_player", "Mini Player")) { PlayerWindow.toggleMini(openWindow) }
                    .keyboardShortcut("m", modifiers: [.control])
                if PlayerWindow.otherDisplayFrame != nil {
                    Button(Strings.label("mac_player_on_other_display", "Player on Other Display")) { openWindow(id: "presentation") }
                }
                Divider()
                item(.queue)
                item(.lyrics)
                Button(fluent(SidebarLayout.shared.panel ? "mac_hide_arg1" : "mac_show_arg1", ["v1": fluent("interface_panel")])) {
                    Command.playlistsPanel.run()
                }
                .keyboardShortcut(.playlistsPanel)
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

private struct LibraryWindowSize: ViewModifier {
    @State private var toolbarHeight: CGFloat = 0

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGFloat.self) { $0.safeAreaInsets.top } action: { toolbarHeight = $0 }
            .frame(minWidth: 720, minHeight: max(0, 480 - toolbarHeight))
            .frame(idealWidth: 1280, idealHeight: 800)
    }
}
