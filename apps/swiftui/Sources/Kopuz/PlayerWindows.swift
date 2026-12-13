import SwiftUI

struct PlayerWindows: Scene {
    var body: some Scene {
        Window("Mini Player", id: "mini") {
            MiniPlayer()
                .modifier(AppAppearance())
        }
        .windowResizability(.contentSize)
        .windowLevel(.floating)
        .defaultLaunchBehavior(.suppressed)
        .restorationBehavior(.disabled)

        Window("Now Playing", id: "presentation") {
            NowPlayingView(separateWindow: true)
                .modifier(AppAppearance())
                .frame(minWidth: 800, minHeight: 560)
                .ignoresSafeArea()
                .background(OtherDisplay())
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1120, height: 720)
        .defaultLaunchBehavior(.suppressed)
        .restorationBehavior(.disabled)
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

    func makeNSView(context: Context) -> Reader { Reader() }

    func updateNSView(_ view: Reader, context: Context) {
        view.inset = $inset
        view.needsLayout = true
    }

    final class Reader: NSView {
        var inset: Binding<CGFloat>?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            needsLayout = true
        }

        override func layout() {
            super.layout()
            DispatchQueue.main.async { [weak self] in self?.measure() }
        }

        private func measure() {
            guard let window, let inset else { return }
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
