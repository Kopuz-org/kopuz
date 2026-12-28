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

    /// Command (with optional Shift) and an arrow move/select text in a text field; the Controls
    /// menu uses the same keys for next, previous and volume, and as key equivalents they would win
    /// over the field. Option/Control chords (seek/mute) pass through to the menu.
    @MainActor
    private static func keepForText(_ event: NSEvent) -> Bool {
        guard !Shortcuts.shared.isRecording else { return false }
        let arrows: Set<UInt16> = [123, 124, 125, 126]
        let modifiers = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        guard arrows.contains(event.keyCode),
              modifiers.contains(.command),
              !modifiers.contains(.option), !modifiers.contains(.control),
              let text = event.window?.firstResponder as? NSText else { return false }
        text.keyDown(with: event)
        return true
    }

    /// Space plays and pauses, like Music, unless text or an interactive control has focus,
    /// or Settings / an overlay / a sheet is active. Works with Keyboard Navigation enabled.
    @MainActor
    private static func playPause(on event: NSEvent) -> Bool {
        guard event.keyCode == 49,
              event.modifierFlags.intersection(.deviceIndependentFlagsMask).subtracting(.capsLock).isEmpty,
              !Shortcuts.shared.isRecording,
              NSApp.modalWindow == nil,
              let window = event.window,
              window === NSApp.keyWindow,
              window.attachedSheet == nil,
              window.sheetParent == nil,
              window.identifier?.rawValue.localizedCaseInsensitiveContains("settings") != true,
              !(window is NSPanel),
              !Palette.shared.isOpen,
              Daemon.shared.connected,
              Daemon.shared.sourcesLoaded,
              !Daemon.shared.sources.isEmpty,
              Daemon.shared.track != nil else { return false }
        let responder = window.firstResponder
        if responder is NSText || responder is NSTextView || responder is NSSearchField || responder is NSSecureTextField {
            return false
        }
        if let control = responder as? NSControl, !(control is NSTableView) {
            return false
        }
        if event.isARepeat { return true }
        Daemon.shared.toggle()
        return true
    }
}

@main
struct KopuzApp: App {
    @Environment(\.openWindow) private var openWindow
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate

    /// Keep every scroll view on overlay scrollers, also when the system setting shows scroll bars
    /// always: a legacy scroller sits in an opaque track that cuts the page's wash and the toolbar
    /// glass off at the window's trailing edge. AppKit reads the app's own value of the setting
    /// before the system's, and this has to be in place before the first window.
    init() {
        UserDefaults.standard.set("WhenScrolling", forKey: "AppleShowScrollBars")
    }

    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private var hub: Hub { .shared }

    var body: some Scene {
        let ready = daemon.connected && daemon.sourcesLoaded && !daemon.sources.isEmpty
        let hasTrack = ready && daemon.track != nil
        let canSeek = hasTrack && daemon.track?.seekable == true && daemon.duration > 0
        let hasCurrentAlbum = hasTrack && !(daemon.track?.albumID.isEmpty ?? true)
        let hasDiscover = ready && (daemon.capabilities.discover || !daemon.capabilities.pages.isEmpty)

        Window("Kopuz", id: "main") {
            ContentView()
                .modifier(WindowLayout())
                .modifier(AppAppearance())
                .modifier(LinkHandler())
                .frame(minWidth: 900, minHeight: 560)
        }
        .defaultSize(width: 1280, height: 800)
        .windowToolbarStyle(.unified)
        .commands {
            SidebarCommands()
            InspectorCommands()

            CommandGroup(after: .newItem) {
                Button("New Playlist…") { inMain { Command.newPlaylist.run() } }
                    .keyboardShortcut(.newPlaylist)
                    .disabled(!ready || daemon.capabilities.playlists == .none)
                if daemon.capabilities.folders {
                    Button("New Folder…") { inMain { shell.folderPrompt = .new(moving: nil) } }
                        .disabled(!ready)
                }
                Button("Import Playlist…") { inMain { shell.importingPlaylist = true } }
                    .disabled(!ready || daemon.capabilities.playlists == .none)
            }

            CommandGroup(after: .sidebar) {
                Button("Customize Sidebar…") { inMain { shell.customizingSidebar = true } }
                    .disabled(!ready)
                Button("Command Palette…") { inMain { Command.palette.run() } }
                    .keyboardShortcut(.palette)
                    .disabled(!ready)
                Divider()
                mainItem(.nowPlaying)
                    .disabled(!ready)
                Divider()
                mainItem(.queue)
                    .disabled(!ready)
                mainItem(.lyrics)
                    .disabled(!ready)
                if hub.signedIn || hub.room != nil {
                    Button("Show Jam") { inMain { shell.show(.jam) } }
                        .disabled(!ready)
                }
            }

            CommandMenu("Go") {
                mainItem(.back)
                    .disabled(!ready || shell.path.isEmpty || shell.fullPlayer)
                mainItem(.forward)
                    .disabled(!ready || !shell.canGoForward || shell.fullPlayer)
                Divider()
                mainItem(.home)
                    .disabled(!ready)
                mainItem(.library)
                    .disabled(!ready)
                Button("Go to All Songs") { inMain { shell.openLibrary(.songs) } }
                    .disabled(!ready)
                Button("Go to Albums") { inMain { shell.openLibrary(.albums) } }
                    .disabled(!ready)
                Button("Go to Artists") { inMain { shell.openLibrary(.artists) } }
                    .disabled(!ready)
                Button("Go to Playlists") { inMain { shell.openLibrary(.playlists) } }
                    .disabled(!ready)
                mainItem(.discover)
                    .disabled(!hasDiscover)
                mainItem(.radio)
                    .disabled(!ready)
                Divider()
                mainItem(.currentSong)
                    .disabled(!hasCurrentAlbum)
            }

            CommandMenu("Controls") {
                Button(daemon.playing ? "Pause" : "Play") { daemon.toggle() }
                    .disabled(!hasTrack)
                Button("Stop") { daemon.stop() }
                    .disabled(!hasTrack)
                item(.next)
                    .disabled(!hasTrack)
                item(.previous)
                    .disabled(!hasTrack)
                item(.seekForward)
                    .disabled(!canSeek)
                item(.seekBack)
                    .disabled(!canSeek)
                Divider()
                Button(daemon.shuffle ? "Turn Off Shuffle" : "Shuffle") { daemon.toggleShuffle() }
                    .keyboardShortcut(.shuffle)
                    .disabled(!ready)
                Button(repeatTitle) { daemon.cycleLoop() }
                    .keyboardShortcut(.loop)
                    .disabled(!ready)
                PlaybackOptions()
                    .disabled(!ready)
                if hasTrack {
                    Divider()
                    Button("Start Station from Song") {
                        if let track = daemon.track { daemon.play(.trackRadio(track.key)) }
                    }
                    .disabled(!daemon.capabilities.trackRadio)
                }
                Divider()
                item(.volumeUp)
                    .disabled(!ready)
                item(.volumeDown)
                    .disabled(!ready)
                Button(daemon.muted ? "Unmute" : "Mute") { daemon.toggleMute() }
                    .keyboardShortcut(.mute)
                    .disabled(!ready)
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
                    .disabled(!ready)
                }
            }

            CommandGroup(after: .windowArrangement) {
                Divider()
                Button("Mini Player") { openWindow(id: "mini") }
                Button("Now Playing Window") { openWindow(id: "presentation") }
            }

            CommandGroup(replacing: .help) {
                Link("Kopuz Help", destination: URL(string: "https://github.com/Kopuz-org/kopuz/wiki")!)
            }
        }

        PlayerWindows()

        Settings {
            SettingsView()
                .modifier(AppLanguage())
                .confirmHost(.settings)
        }
    }

    private var repeatTitle: LocalizedStringKey {
        switch daemon.loop {
        case .queue: "Repeat: All"
        case .track: "Repeat: One"
        default: "Repeat: Off"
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
