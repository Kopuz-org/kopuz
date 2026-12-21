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

struct PlayerWindows: Scene {
    var body: some Scene {
        Window("Mini Player", id: "mini") {
            MiniPlayer()
                .modifier(AppAppearance())
                .background(MiniPlayerSpace())
        }
        .windowResizability(.contentSize)
        .windowLevel(.floating)
        .defaultLaunchBehavior(.suppressed)
        .restorationBehavior(.disabled)

        Window("Now Playing", id: "presentation") {
            NowPlayingView(separateWindow: true)
                .modifier(AppAppearance())
                .modifier(WindowLayout())
                .frame(minWidth: 800, minHeight: 560)
                .background(OtherDisplay())
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1120, height: 720)
        .defaultLaunchBehavior(.suppressed)
        .restorationBehavior(.disabled)
    }
}

/// A floating level alone leaves the mini player on the desktop behind a full-screen window.
struct MiniPlayerSpace: NSViewRepresentable {
    func makeNSView(context: Context) -> Marker { Marker() }
    func updateNSView(_ view: Marker, context: Context) {}

    final class Marker: NSView {
        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window else { return }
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
    @State private var scrub: Double?

    var body: some View {
        let track = daemon.track
        VStack(spacing: 8) {
            HStack(spacing: 12) {
                Artwork(ref: track?.hasArtwork == true ? track?.artwork : nil)
                    .cover(64, radius: 6)
                    .accessibilityHidden(true)
                VStack(spacing: 4) {
                    Text(track?.title ?? String(localized: "Not Playing")).font(.headline)
                    if let track { Text(track.artist).foregroundStyle(.secondary) }
                    Transport(modes: false)
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity)
                Menu("More", systemImage: "ellipsis.circle") {
                    Button("Show Library") {
                        Shell.shared.select(.library)
                        openWindow(id: "main")
                    }
                    Divider()
                    PlaybackOptions()
                }
                .labelStyle(.iconOnly)
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
            }
            SeekLine(scrub: $scrub, expanded: true)
                .frame(height: 16)
        }
        .padding(12)
        .frame(width: 330)
        .disabled(!daemon.connected)
    }
}

/// Place a newly opened presentation on a second screen when available.
private struct OtherDisplay: NSViewRepresentable {
    func makeNSView(context: Context) -> Marker { Marker() }
    func updateNSView(_ view: Marker, context: Context) {}

    final class Marker: NSView {
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window,
                  let screen = NSScreen.screens.first(where: { $0 != NSApp.mainWindow?.screen }),
                  NSScreen.screens.count > 1 else { return }
            window.setFrame(screen.visibleFrame, display: true)
        }
    }
}

/// The library hides its toolbar in Now Playing. The presentation window can still
/// show the native window buttons over the top row, depending on its window state.
struct WindowButtonInset: NSViewRepresentable {
    @Binding var inset: CGFloat
    var fullScreen = false

    func makeNSView(context: Context) -> Reader { Reader() }

    func updateNSView(_ view: Reader, context: Context) {
        view.inset = $inset
        view.fullScreen = fullScreen
        view.needsLayout = true
        DispatchQueue.main.async { [weak view] in view?.measure() }
    }

    final class Reader: NSView {
        var inset: Binding<CGFloat>?
        var fullScreen = false

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            let center = NotificationCenter.default
            center.removeObserver(self)
            if let window {
                for name in [NSWindow.didEnterFullScreenNotification, NSWindow.didExitFullScreenNotification] {
                    center.addObserver(self, selector: #selector(refresh(_:)), name: name, object: window)
                }
            }
            needsLayout = true
        }

        @objc private func refresh(_ notification: Notification?) {
            DispatchQueue.main.async { [weak self] in self?.measure() }
        }

        override func layout() {
            super.layout()
            DispatchQueue.main.async { [weak self] in self?.measure() }
        }

        func measure() {
            guard let window, let inset else { return }
            if fullScreen || window.styleMask.contains(.fullScreen) {
                if inset.wrappedValue != 0 { inset.wrappedValue = 0 }
                return
            }
            var clearance: CGFloat = 0
            for kind in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
                guard let button = window.standardWindowButton(kind),
                      button.window === window, !button.isHiddenOrHasHiddenAncestor, button.alphaValue > 0 else { continue }
                let frame = convert(button.bounds, from: button)
                if frame.intersects(bounds) {
                    clearance = max(clearance, frame.maxX - bounds.minX + 12)
                }
            }
            if inset.wrappedValue != clearance { inset.wrappedValue = clearance }
        }
    }
}

/// In full screen, AppKit floats an empty child toolbar window over the top 52pt of the screen
/// even when the toolbar is hidden, swallowing clicks on Now Playing's top controls. Let mouse
/// events pass through that child window while Now Playing is active in full screen, and restore
/// it the moment Now Playing closes or exits full screen.
struct FullScreenToolbarPassThrough: NSViewRepresentable {
    let active: Bool

    func makeNSView(context: Context) -> Probe { Probe() }

    func updateNSView(_ probe: Probe, context: Context) {
        probe.active = active
        probe.apply()
    }

    static func dismantleNSView(_ probe: Probe, coordinator: ()) {
        probe.teardown()
    }

    final class Probe: NSView {
        var active = false
        private var restorations: [() -> Void] = []
        private var observer: NSObjectProtocol?

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            teardown()
            guard let window else { return }
            observer = NotificationCenter.default.addObserver(
                forName: NSWindow.didEnterFullScreenNotification, object: window, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.apply() }
            }
            apply()
        }

        func teardown() {
            if let observer { NotificationCenter.default.removeObserver(observer) }
            observer = nil
            restore()
        }

        func apply(retry: Bool = true) {
            restore()
            guard active, let window, window.styleMask.contains(.fullScreen) else { return }
            var targets: [NSWindow] = []
            if let toolbar = window.standardWindowButton(.closeButton)?.window, toolbar.parent === window {
                targets.append(toolbar)
            }
            for child in window.childWindows ?? [] where !targets.contains(where: { $0 === child }) {
                let name = String(describing: type(of: child))
                if name.contains("ToolbarFullScreen") || name.contains("FullScreenToolbar") {
                    targets.append(child)
                }
            }
            if targets.isEmpty {
                if retry {
                    DispatchQueue.main.async { [weak self] in
                        guard let self, self.active, self.restorations.isEmpty else { return }
                        self.apply(retry: false)
                    }
                }
                return
            }
            for toolbar in targets {
                let previous = toolbar.ignoresMouseEvents
                toolbar.ignoresMouseEvents = true
                let observation = toolbar.observe(\.ignoresMouseEvents) { win, _ in
                    MainActor.assumeIsolated {
                        if !win.ignoresMouseEvents { win.ignoresMouseEvents = true }
                    }
                }
                restorations.append { [weak toolbar] in
                    observation.invalidate()
                    toolbar?.ignoresMouseEvents = previous
                }
            }
        }

        func restore() {
            for undo in restorations { undo() }
            restorations.removeAll()
        }
    }
}
