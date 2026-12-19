import KopuzProto
import SwiftUI

extension EnvironmentValues {
    @Entry var windowIsFullScreen = false
}

/// The library and detached player can be on different displays and in different Spaces.
struct WindowLayout: ViewModifier {
    @State private var fullScreen = false

    func body(content: Content) -> some View {
        content
            .environment(\.windowIsFullScreen, fullScreen)
            .background(FullScreenReader(fullScreen: $fullScreen))
    }
}

private struct FullScreenReader: NSViewRepresentable {
    @Binding var fullScreen: Bool

    func makeNSView(context: Context) -> Reader {
        let reader = Reader()
        reader.fullScreen = $fullScreen
        return reader
    }

    func updateNSView(_ view: Reader, context: Context) { view.fullScreen = $fullScreen }

    final class Reader: NSView {
        var fullScreen: Binding<Bool>?

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            let center = NotificationCenter.default
            center.removeObserver(self)
            guard let window else { return }
            for name in [NSWindow.didEnterFullScreenNotification, NSWindow.didExitFullScreenNotification] {
                center.addObserver(self, selector: #selector(refresh(_:)), name: name, object: window)
            }
            DispatchQueue.main.async { [weak self] in self?.refresh(nil) }
        }

        @objc private func refresh(_ notification: Notification?) {
            guard let window else { return }
            fullScreen?.wrappedValue = window.styleMask.contains(.fullScreen)
        }
    }
}

@MainActor
enum PlayerWindow {
    static var otherDisplayFrame: CGRect? {
        otherDisplayFrame(in: NSScreen.screens.map(\.visibleFrame), library: library?.screen?.visibleFrame)
    }

    nonisolated static func otherDisplayFrame(in screens: [CGRect], library: CGRect?) -> CGRect? {
        guard let current = library ?? screens.first else { return nil }
        return screens.first { $0 != current }
    }

    static weak var library: NSWindow?
    static weak var mini: NSWindow?
    static weak var presentation: NSWindow?
    private static weak var minimized: NSWindow?
    /// The mini player's, so Escape there can bring back a library window that was closed.
    static var opener: OpenWindowAction?

    static func toggleMini(_ open: OpenWindowAction) {
        if let mini { mini.close() }
        else { open(id: "mini") }
    }

    static func minimizeLibrary(_ hide: Bool) {
        if hide {
            guard let library, library.isVisible, !library.isMiniaturized else { return }
            minimized = library
            library.miniaturize(nil)
        } else {
            if let minimized, minimized.isMiniaturized { minimized.deminiaturize(nil) }
            minimized = nil
        }
    }

    static func showLibrary(_ open: OpenWindowAction) {
        minimizeLibrary(false)
        if let library, library.isVisible || library.isMiniaturized || hiddenByMenu {
            if library.isMiniaturized { library.deminiaturize(nil) }
            library.makeKeyAndOrderFront(nil)
        } else {
            open(id: "main")
        }
        hiddenByMenu = false
        if ProcessInfo.processInfo.environment["KOPUZ_BACKGROUND"] != "1" { NSApp.activate() }
    }

    private(set) static var hiddenByMenu = false

    static func hideLibrary() {
        guard let library, !library.inLiveResize, library.attachedSheet == nil else { return }
        library.orderOut(nil)
        hiddenByMenu = true
    }

    static func escape(_ event: NSEvent) -> Bool {
        guard event.keyCode == 53, let window = event.window, window.attachedSheet == nil,
              window === library || window === mini || window === presentation else { return false }
        if window === presentation { window.performClose(nil); return true }
        if Palette.shared.isOpen { return false }
        guard let mini else { return false }
        mini.close()
        if let opener { showLibrary(opener) }
        return true
    }
}

struct LibraryWindowReader: NSViewRepresentable {
    func makeNSView(context: Context) -> Marker { Marker() }
    func updateNSView(_ view: Marker, context: Context) {}

    final class Marker: NSView {
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let window { PlayerWindow.library = window }
        }
    }
}

struct PlayerWindows: Scene {
    var body: some Scene {
        Window(Strings.label("mini_player", "Mini Player"), id: "mini") {
            MiniPlayer()
                .modifier(AppAppearance())
        }
        .windowResizability(.contentSize)
        .defaultLaunchBehavior(.suppressed)
        .restorationBehavior(.disabled)

        Window(Strings.label("now_playing", "Now Playing"), id: "presentation") {
            NowPlayingView(separateWindow: true)
                .modifier(AppAppearance())
                .modifier(WindowLayout())
                .frame(minWidth: 800, minHeight: 560)
                .background(OtherDisplay())
        }
        .windowToolbarStyle(.unified)
        .defaultSize(width: 1120, height: 720)
        .defaultLaunchBehavior(.suppressed)
        .restorationBehavior(.disabled)
    }
}

@MainActor
final class PlaybackMenu: NSObject, NSMenuDelegate {
    static let shared = PlaybackMenu()
    private var item: NSStatusItem?
    private var open: OpenWindowAction?
    private var request: LyricsRequest?
    private var lines: [Kopuz_V1_LyricLine] = []
    private var lookup: Task<Void, Never>?
    private var timer: Task<Void, Never>?
    private var daemon: Daemon { .shared }
    private var observing = false

    func configure(_ open: OpenWindowAction) {
        self.open = open
        let enabled = UserDefaults.standard.bool(forKey: "menu.enabled")
        if enabled, item == nil {
            let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
            item.button?.image = NSImage(systemSymbolName: "music.note", accessibilityDescription: "Kopuz")
            item.button?.imagePosition = .imageLeading
            item.menu = NSMenu()
            item.menu?.delegate = self
            self.item = item
        } else if !enabled, let item {
            NSStatusBar.system.removeStatusItem(item)
            self.item = nil
            if PlayerWindow.library?.isVisible != true { PlayerWindow.showLibrary(open) }
        }
        update()
    }

    private func update() {
        let lyrics = item != nil && UserDefaults.standard.bool(forKey: "menu.lyrics")
        let current = lyrics ? LyricsRequest.current : nil
        if request != current {
            request = current
            lines = []
            lookup?.cancel()
            if let current, let api = daemon.api {
                lookup = Task {
                    guard var result = try? await api.getLyrics(.with { $0.key = current.key }),
                          !Task.isCancelled else { return }
                    result.insertInterludes()
                    lines = result.synced
                    update()
                }
            }
        }
        timer?.cancel()
        refreshTitle()
        if daemon.playing && !lines.isEmpty {
            timer = Task {
                while !Task.isCancelled {
                    do { try await Task.sleep(for: .milliseconds(300)) } catch { return }
                    refreshTitle()
                }
            }
        }
        guard item != nil, !observing else { return }
        observing = true
        withObservationTracking {
            _ = daemon.track
            _ = daemon.playing
            _ = daemon.position()
            _ = LyricsRequest.current
        } onChange: {
            Task { @MainActor in
                PlaybackMenu.shared.observing = false
                PlaybackMenu.shared.update()
            }
        }
    }

    private func refreshTitle() {
        guard let button = item?.button else { return }
        let track = daemon.track.map { [$0.title, $0.artist].filter { !$0.isEmpty }.joined(separator: ", ") }
        let lyric = Self.lyric(lines, at: daemon.position())
        let title = lyric.map { $0.count > 44 ? String($0.prefix(43)) + "…" : $0 } ?? ""
        if button.title != title { button.title = title }
        let tooltip = [lyric, track].compactMap { $0 }.joined(separator: "\n")
        let label = tooltip.isEmpty ? "Kopuz" : tooltip
        if button.toolTip != label {
            button.toolTip = label
            button.setAccessibilityLabel(label)
        }
    }

    static func lyric(_ lines: [Kopuz_V1_LyricLine], at time: TimeInterval) -> String? {
        let ms = UInt64(max(0, time) * 1000)
        guard let line = lines.last(where: { !$0.background && $0.startMs <= ms }),
              !line.text.isEmpty, !line.hasEndMs || ms < line.endMs else { return nil }
        return line.text
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        menu.autoenablesItems = false
        @discardableResult
        func add(_ title: String, _ action: Selector? = nil, enabled: Bool = true) -> NSMenuItem {
            let entry = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            entry.target = self
            entry.isEnabled = action != nil && enabled
            return entry
        }
        if let track = daemon.track {
            add([track.title, track.artist].filter { !$0.isEmpty }.joined(separator: ", "))
            menu.addItem(.separator())
        }
        let playable = daemon.connected && daemon.track != nil
        add(daemon.playing ? Strings.label("pause", "Pause") : Strings.label("play", "Play"), #selector(toggle), enabled: playable)
        add(Strings.label("mac_next", "Next"), #selector(next), enabled: playable)
        add(Strings.label("mac_previous", "Previous"), #selector(previous), enabled: playable)
        menu.addItem(.separator())
        add(Strings.label("shuffle", "Shuffle"), #selector(shuffle)).state = daemon.shuffle ? .on : .off
        let mode = switch daemon.loop {
        case .queue: Strings.label("mac_repeat_queue", "Repeat Queue")
        case .track: Strings.label("mac_repeat_song", "Repeat Song")
        default: Strings.label("mac_repeat_off", "Repeat Off")
        }
        add(mode, #selector(cycle))
        menu.addItem(.separator())
        if let window = PlayerWindow.library, window.isVisible && !window.isMiniaturized {
            add(fluent("menu_hide", ["app": "Kopuz"]), #selector(hide), enabled: window.attachedSheet == nil)
        } else {
            add(Strings.label("mac_show_kopuz", "Show Kopuz"), #selector(show))
        }
        add(Strings.label("tray_quit", "Quit Kopuz"), #selector(quit))
    }

    @objc private func toggle() { daemon.toggle() }
    @objc private func next() { daemon.next() }
    @objc private func previous() { daemon.previous() }
    @objc private func shuffle() { daemon.toggleShuffle() }
    @objc private func cycle() { daemon.cycleLoop() }
    @objc private func hide() { PlayerWindow.hideLibrary() }
    @objc private func show() { if let open { PlayerWindow.showLibrary(open) } }
    @objc private func quit() { NSApp.terminate(nil) }
}

/// A floating level alone leaves the mini player on the desktop behind a full-screen window.
struct MiniPlayerSpace: NSViewRepresentable {
    let frameless: Bool
    func makeNSView(context: Context) -> Marker { Marker() }
    func updateNSView(_ view: Marker, context: Context) {
        view.frameless = frameless
    }

    final class Marker: NSView {
        var frameless = false {
            didSet { if oldValue != frameless { applyStyle() } }
        }

        private func applyStyle() {
            guard let window else { return }
            if frameless { window.styleMask.insert(.fullSizeContentView) }
            else { window.styleMask.remove(.fullSizeContentView) }
            window.titleVisibility = frameless ? .hidden : .visible
            window.titlebarAppearsTransparent = frameless
            window.isMovableByWindowBackground = frameless
            for button in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
                window.standardWindowButton(button)?.isHidden = frameless
            }
        }

        @objc private func closing() {
            PlayerWindow.mini = nil
            PlayerWindow.minimizeLibrary(false)
        }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window else { return }
            PlayerWindow.mini = window
            // A SwiftUI floating scene is hidden when another app becomes active.
            // The mini player has to stay visible while the user works elsewhere.
            window.level = .floating
            window.hidesOnDeactivate = false
            NotificationCenter.default.removeObserver(self)
            NotificationCenter.default.addObserver(self, selector: #selector(closing), name: NSWindow.willCloseNotification, object: window)
            applyStyle()
            var behavior = window.collectionBehavior
            behavior.subtract([.fullScreenPrimary, .fullScreenNone, .canJoinAllSpaces])
            behavior.formUnion([.fullScreenAuxiliary, .moveToActiveSpace])
            window.collectionBehavior = behavior
        }
    }
}

private struct MiniPlayer: View {
    private var daemon: Daemon { .shared }
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow
    @WindowSetting("mini.frameless") private var frameless = false
    @WindowSetting("mini.hideLibrary") private var hideLibrary = false
    @State private var scrub: Double?

    var body: some View {
        let track = daemon.track
        VStack(spacing: 8) {
            HStack(spacing: 12) {
                Artwork(ref: track?.hasArtwork == true ? track?.artwork : nil)
                    .cover(68, radius: 7)
                    .accessibilityHidden(true)
                VStack(spacing: 4) {
                    Text(track?.title ?? fluent("mac_not_playing")).font(.headline)
                    if let track { Text(track.artist).foregroundStyle(.secondary) }
                    HStack(spacing: 8) {
                        Button(fluent("shuffle"), systemImage: "shuffle") { daemon.toggleShuffle() }
                            .foregroundStyle(daemon.shuffle ? Color.accentColor : .secondary)
                            .accessibilityValue(daemon.shuffle ? fluent("mac_on") : fluent("mac_off"))
                        Transport(modes: false)
                        VolumeButton(showsOutput: true)
                        if let track {
                            FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key))
                        }
                    }
                    .buttonStyle(.plain)
                    .disabled(!daemon.connected)
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity)
                VStack(spacing: 15) {
                    Button(fluent("mac_restore_library"), systemImage: "arrow.up.left.and.arrow.down.right") { restore() }
                        .buttonStyle(.borderless)
                        .help(fluent("mac_restore_library"))
                    Menu(fluent("mac_more"), systemImage: "ellipsis.circle") {
                        Button(fluent("mac_show_library")) { PlayerWindow.showLibrary(openWindow) }
                        Divider()
                        PlaybackOptions()
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                }
            }
            TimelineView(.playhead(every: 0.5, paused: !daemon.playing || scrub != nil)) { _ in
                let position = scrub ?? daemon.position()
                HStack(spacing: 8) {
                    Text(Duration.seconds(position).clock)
                    Scrubber(duration: daemon.duration, position: position, scrub: $scrub)
                        .controlSize(.small)
                    PlaybackClock(duration: daemon.duration, position: position)
                }
                .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                .playbackDirection()
            }
        }
        .labelStyle(.iconOnly)
        .padding(12)
        .frame(width: 380)
        .background(MiniPlayerSpace(frameless: frameless))
        .overlay(alignment: .top) {
            if frameless {
                Color.clear.frame(height: 10).contentShape(.rect).gesture(WindowDragGesture())
            }
        }
        .onChange(of: hideLibrary, initial: true) {
            DispatchQueue.main.async {
                if PlayerWindow.mini != nil { PlayerWindow.minimizeLibrary(hideLibrary) }
            }
        }
        .onAppear { PlayerWindow.opener = openWindow }
        .onDisappear { PlayerWindow.minimizeLibrary(false) }
        .onChange(of: daemon.connected) { if !daemon.connected { restore() } }
    }

    private func restore() {
        dismissWindow(id: "mini")
        PlayerWindow.showLibrary(openWindow)
    }
}

/// Place a newly opened presentation on a second screen when available.
struct OtherDisplay: NSViewRepresentable {
    func makeNSView(context: Context) -> Marker { Marker() }
    func updateNSView(_ view: Marker, context: Context) {}

    final class Marker: NSView {
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window, let frame = PlayerWindow.otherDisplayFrame else { return }
            PlayerWindow.presentation = window
            window.setFrame(frame, display: true)
            DispatchQueue.main.async { [weak window] in
                guard let window, window.isVisible, !window.styleMask.contains(.fullScreen) else { return }
                window.toggleFullScreen(nil)
            }
        }
    }
}
