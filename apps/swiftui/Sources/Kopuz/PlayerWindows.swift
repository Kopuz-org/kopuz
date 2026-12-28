import AppKit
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

        override func viewWillMove(toWindow newWindow: NSWindow?) {
            super.viewWillMove(toWindow: newWindow)
            if newWindow == nil {
                NotificationCenter.default.removeObserver(self)
            }
        }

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

/// The Window menu opens both from `KopuzApp`, so the items their scenes add are removed.
struct PlayerWindows: Scene {
    var body: some Scene {
        Window("Mini Player", id: "mini") {
            MiniPlayer()
                .modifier(AppAppearance())
                .background(MiniPlayerSpace())
        }
        .windowStyle(.hiddenTitleBar)
        .windowResizability(.contentSize)
        .windowLevel(.floating)
        .defaultLaunchBehavior(.suppressed)
        .restorationBehavior(.disabled)
        .commandsRemoved()

        Window("Now Playing", id: "presentation") {
            NowPlayingView(separateWindow: true)
                .modifier(AppAppearance())
                .preferredColorScheme(.dark)
                .modifier(WindowLayout())
                .frame(minWidth: 800, minHeight: 560)
                .background(OtherDisplay())
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1120, height: 720)
        .defaultLaunchBehavior(.suppressed)
        .restorationBehavior(.disabled)
        .commandsRemoved()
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
            window.isMovableByWindowBackground = true
        }
    }
}

private struct MiniPlayer: View {
    private var daemon: Daemon { .shared }
    @Environment(\.openWindow) private var openWindow
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @State private var scrub: Double?
    @State private var hoveringCover = false

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    var body: some View {
        let track = daemon.track
        let artwork = track?.hasArtwork == true ? track?.artwork : nil
        VStack(spacing: 4) {
            HStack(spacing: 12) {
                Button {
                    openNowPlaying()
                } label: {
                    Artwork(ref: artwork, size: 64)
                        .cover(64, radius: 8)
                        .overlay {
                            if track != nil && hoveringCover {
                                ZStack {
                                    Color.black.opacity(0.35)
                                    Image(systemName: "arrow.up.left.and.arrow.down.right")
                                        .font(.system(size: 12, weight: .semibold))
                                        .foregroundStyle(.white)
                                }
                                .clipShape(.rect(cornerRadius: 8, style: .continuous))
                                .transition(.opacity)
                            }
                        }
                        .shadow(color: .black.opacity(0.16), radius: 2, y: 1)
                }
                .buttonStyle(.plain)
                .contentShape(.rect(cornerRadius: 8, style: .continuous))
                .disabled(track == nil)
                .onHover { hoveringCover = $0 }
                .animation(reduceMotion ? nil : .easeOut(duration: 0.12), value: hoveringCover)
                .help(track != nil ? "Open Now Playing" : "Not Playing")
                .accessibilityLabel(track != nil ? "Open Now Playing" : "Not playing")

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(track?.title ?? String(localized: "Not Playing"))
                            .font(.headline)
                            .foregroundStyle(track == nil ? .secondary : .primary)
                            .lineLimit(1)
                            .truncationMode(.tail)
                        Spacer(minLength: 0)
                        if let track {
                            FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key), size: 22)
                                .font(.system(size: 12, weight: .medium))
                                .fixedSize()
                        }
                    }
                    // Reserve the title row height so stopping playback never resizes the window.
                    .frame(minHeight: 22)
                    // Keep the second line reserved so stopping playback never resizes the window.
                    Text(subtitle(for: track))
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                        .lineLimit(1)
                        .truncationMode(.tail)
                        .frame(minHeight: 16, alignment: .leading)
                    HStack(spacing: 4) {
                        Transport(modes: false, size: .compact)
                        Spacer(minLength: 4)
                        ActivePlaybackBadge(inPlayer: false)
                        Button(
                            daemon.muted ? "Unmute" : "Mute",
                            systemImage: daemon.muted || daemon.volume == 0 ? "speaker.slash.fill" : "speaker.wave.2.fill"
                        ) {
                            daemon.toggleMute()
                        }
                        .buttonStyle(CircleGlyphButtonStyle(size: 26))
                        .font(.system(size: 11, weight: .medium))
                        .help(daemon.muted ? "Unmute" : "Mute")
                        Menu {
                            Button("Show Library") {
                                Shell.shared.fullPlayer = false
                                openWindow(id: "main")
                            }
                            if let track {
                                Divider()
                                TrackMenu(track: track, play: nil)
                            }
                            Divider()
                            PlaybackOptions(showIntegrations: false)
                        } label: {
                            MiniMenuIcon()
                        }
                        .menuStyle(.button)
                        .buttonStyle(.plain)
                        .menuIndicator(.hidden)
                        .fixedSize()
                        .help("More")
                        .accessibilityLabel("More")
                    }
                    .padding(.top, 2)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            SeekLine(scrub: $scrub)
                .frame(height: 16)
        }
        .padding(.horizontal, 12)
        .padding(.top, 28)
        .padding(.bottom, 8)
        .frame(width: 344)
        .disabled(!daemon.connected)
    }

    private func subtitle(for track: Track?) -> String {
        if let scrub, daemon.duration > 0 {
            return "\(Duration.seconds(scrub).clock) / \(Duration.seconds(daemon.duration).clock)"
        }
        guard let artist = track?.artist, !artist.isEmpty else { return " " }
        return artist
    }

    private func openNowPlaying() {
        if let existing = NSApp.windows.first(where: {
            $0.isVisible && $0.identifier?.rawValue.hasPrefix("presentation") == true
        }) {
            existing.makeKeyAndOrderFront(nil)
            return
        }
        Shell.shared.fullPlayer = true
        openWindow(id: "main")
    }
}

private struct MiniMenuIcon: View {
    @State private var hovering = false
    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    var body: some View {
        Image(systemName: "ellipsis")
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(hovering && enabled ? .primary : .secondary)
            .frame(width: 26, height: 26)
            .background(Circle().fill(Color.primary.opacity(hovering && enabled ? 0.1 : 0)))
            .contentShape(.circle)
            .onHover { hovering = $0 }
            .animation(reduceMotion ? nil : .snappy(duration: 0.15), value: hovering)
    }
}

/// Centers a newly opened presentation window once on a secondary screen when available,
/// preserving its default size rather than hijacking the full monitor frame.
private struct OtherDisplay: NSViewRepresentable {
    func makeNSView(context: Context) -> Marker { Marker() }
    func updateNSView(_ view: Marker, context: Context) {}

    final class Marker: NSView {
        private var placed = false

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard !placed,
                  let window,
                  let mainScreen = NSApp.mainWindow?.screen,
                  NSScreen.screens.count > 1,
                  let screen = NSScreen.screens.first(where: { $0 != mainScreen }) else { return }
            placed = true
            let visible = screen.visibleFrame
            let width = min(window.frame.width, visible.width)
            let height = min(window.frame.height, visible.height)
            let origin = CGPoint(
                x: visible.midX - width / 2,
                y: visible.midY - height / 2
            )
            window.setFrame(CGRect(origin: origin, size: CGSize(width: width, height: height)), display: true)
        }
    }
}

/// The library hides its toolbar in Now Playing. The presentation window can still
/// show the native window buttons over the top row, depending on its window state.
struct WindowButtonInset: NSViewRepresentable {
    @Binding var inset: CGFloat
    var fullScreen = false
    var leadingMargin: CGFloat = 16

    func makeNSView(context: Context) -> Reader { Reader() }

    func updateNSView(_ view: Reader, context: Context) {
        view.inset = $inset
        let changed = view.fullScreen != fullScreen || view.leadingMargin != leadingMargin
        view.fullScreen = fullScreen
        view.leadingMargin = leadingMargin
        if changed {
            view.needsLayout = true
            DispatchQueue.main.async { [weak view] in view?.measure() }
        }
    }

    final class Reader: NSView {
        var inset: Binding<CGFloat>?
        var fullScreen = false
        var leadingMargin: CGFloat = 16

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewWillMove(toWindow newWindow: NSWindow?) {
            super.viewWillMove(toWindow: newWindow)
            if newWindow == nil {
                NotificationCenter.default.removeObserver(self)
            }
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            let center = NotificationCenter.default
            center.removeObserver(self)
            if let window {
                for name in [
                    NSWindow.didEnterFullScreenNotification,
                    NSWindow.didExitFullScreenNotification,
                    NSWindow.didResizeNotification,
                ] {
                    center.addObserver(self, selector: #selector(refresh(_:)), name: name, object: window)
                }
            }
            needsLayout = true
            DispatchQueue.main.async { [weak self] in self?.measure() }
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
            // Measure in window coordinates so a slide-in transition from the bottom never
            // misses the traffic lights and drops the top controls over them.
            var clearance: CGFloat = 0
            let windowHeight = window.frame.height
            for kind in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
                guard let button = window.standardWindowButton(kind),
                      button.window === window, !button.isHiddenOrHasHiddenAncestor, button.alphaValue > 0 else { continue }
                let buttonFrame = button.convert(button.bounds, to: nil)
                if windowHeight - buttonFrame.minY <= 64 {
                    clearance = max(clearance, max(0, buttonFrame.maxX + 12 - leadingMargin))
                }
            }
            if inset.wrappedValue != clearance { inset.wrappedValue = clearance }
        }
    }
}

/// In full screen, AppKit floats an empty child toolbar window over the top 52pt of the screen
/// even when the toolbar is hidden, swallowing clicks on Now Playing's top controls. Keep mouse
/// events passing through that child window while Now Playing is active in full screen, while
/// yielding clicks back whenever the pointer is over revealed macOS traffic lights.
struct FullScreenToolbarPassThrough: NSViewRepresentable {
    let active: Bool

    func makeNSView(context: Context) -> Probe { Probe() }

    func updateNSView(_ probe: Probe, context: Context) {
        guard probe.active != active || (active && !probe.isAttached) else { return }
        probe.active = active
        probe.apply()
    }

    static func dismantleNSView(_ probe: Probe, coordinator: ()) {
        probe.teardown()
    }

    final class Probe: NSView {
        private struct TrackedToolbar {
            weak var window: NSWindow?
            let previousIgnoresMouseEvents: Bool
            var observations: [NSKeyValueObservation]
            var observers: [NSObjectProtocol]
        }

        var active = false
        var isAttached: Bool { !trackedToolbars.isEmpty }
        private var trackedToolbars: [TrackedToolbar] = []
        private var windowObservers: [NSObjectProtocol] = []
        private var mouseMonitor: Any?
        private var yieldToTrafficLights = false

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewWillMove(toWindow newWindow: NSWindow?) {
            super.viewWillMove(toWindow: newWindow)
            if newWindow == nil {
                teardown()
            }
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            teardown()
            guard let window else { return }
            let center = NotificationCenter.default
            windowObservers = [
                center.addObserver(
                    forName: NSWindow.didEnterFullScreenNotification, object: window, queue: .main
                ) { [weak self] _ in
                    MainActor.assumeIsolated { self?.apply() }
                },
                center.addObserver(
                    forName: NSWindow.didExitFullScreenNotification, object: window, queue: .main
                ) { [weak self] _ in
                    MainActor.assumeIsolated { self?.restore() }
                },
            ]
            apply()
        }

        func teardown() {
            let center = NotificationCenter.default
            for observer in windowObservers { center.removeObserver(observer) }
            windowObservers.removeAll()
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
                        guard let self, self.active, self.trackedToolbars.isEmpty else { return }
                        self.apply(retry: false)
                    }
                }
                return
            }

            let center = NotificationCenter.default
            for toolbar in targets {
                let previous = toolbar.ignoresMouseEvents
                toolbar.ignoresMouseEvents = true
                let mouseObs = toolbar.observe(\.ignoresMouseEvents) { [weak self] win, _ in
                    MainActor.assumeIsolated {
                        guard let self else { return }
                        if !self.yieldToTrafficLights && !win.ignoresMouseEvents {
                            win.ignoresMouseEvents = true
                        }
                    }
                }
                let alphaObs = toolbar.observe(\.alphaValue) { [weak self] _, _ in
                    MainActor.assumeIsolated { self?.updateYield() }
                }
                let moveObservers = [
                    NSWindow.didMoveNotification,
                    NSWindow.didResizeNotification,
                    NSWindow.didChangeOcclusionStateNotification,
                ].map { name in
                    center.addObserver(forName: name, object: toolbar, queue: .main) { [weak self] _ in
                        MainActor.assumeIsolated { self?.updateYield() }
                    }
                }
                trackedToolbars.append(TrackedToolbar(
                    window: toolbar,
                    previousIgnoresMouseEvents: previous,
                    observations: [mouseObs, alphaObs],
                    observers: moveObservers
                ))
            }

            mouseMonitor = NSEvent.addLocalMonitorForEvents(
                matching: [.mouseMoved, .mouseEntered, .mouseExited, .leftMouseDragged]
            ) { [weak self] event in
                MainActor.assumeIsolated { self?.updateYield() }
                return event
            }
            updateYield()
        }

        func restore() {
            if let mouseMonitor {
                NSEvent.removeMonitor(mouseMonitor)
                self.mouseMonitor = nil
            }
            yieldToTrafficLights = false
            let center = NotificationCenter.default
            for entry in trackedToolbars {
                for observation in entry.observations { observation.invalidate() }
                for observer in entry.observers { center.removeObserver(observer) }
                entry.window?.ignoresMouseEvents = entry.previousIgnoresMouseEvents
            }
            trackedToolbars.removeAll()
        }

        private func updateYield() {
            guard active, !trackedToolbars.isEmpty else {
                yieldToTrafficLights = false
                return
            }
            let pointer = NSEvent.mouseLocation
            let overTrafficLights = trackedToolbars.contains { entry in
                guard let toolbar = entry.window,
                      let rect = Self.revealedTrafficLightRect(in: toolbar, hostWindow: window) else {
                    return false
                }
                return rect.contains(pointer)
            }
            yieldToTrafficLights = overTrafficLights
            let desired = !overTrafficLights
            for entry in trackedToolbars {
                guard let toolbar = entry.window else { continue }
                if toolbar.ignoresMouseEvents != desired {
                    toolbar.ignoresMouseEvents = desired
                }
            }
        }

        private static func revealedTrafficLightRect(in toolbar: NSWindow, hostWindow: NSWindow?) -> CGRect? {
            guard toolbar.isVisible, toolbar.alphaValue > 0.05 else { return nil }
            guard let visibleBounds = hostWindow?.frame ?? toolbar.screen?.frame else { return nil }
            guard toolbar.frame.intersects(visibleBounds), toolbar.frame.minY < visibleBounds.maxY - 4 else {
                return nil
            }
            var unionRect = CGRect.null
            for kind in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
                let button = toolbar.standardWindowButton(kind)
                    ?? hostWindow?.standardWindowButton(kind).flatMap { $0.window === toolbar ? $0 : nil }
                guard let button,
                      !button.isHiddenOrHasHiddenAncestor,
                      button.alphaValue > 0.05,
                      Self.ancestorsVisible(button) else { continue }
                let visible = button.visibleRect
                guard visible.width >= 4, visible.height >= 4 else { continue }
                let inWindow = button.convert(visible, to: nil)
                let inScreen = toolbar.convertToScreen(inWindow)
                guard inScreen.intersects(visibleBounds), inScreen.maxY <= visibleBounds.maxY + 1 else { continue }
                unionRect = unionRect.union(inScreen)
            }
            guard !unionRect.isNull else { return nil }
            return unionRect.insetBy(dx: -4, dy: -4)
        }

        private static func ancestorsVisible(_ view: NSView) -> Bool {
            var current = view.superview
            while let ancestor = current {
                if ancestor.isHidden || ancestor.alphaValue <= 0.05 { return false }
                current = ancestor.superview
            }
            return true
        }
    }
}
