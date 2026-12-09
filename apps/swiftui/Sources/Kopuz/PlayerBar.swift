import KopuzProto
import SwiftUI

/// Now playing on the left, transport and the seek bar in the middle, the panes and volume on the
/// right: the current app's bar, as a floating glass panel.
struct PlayerBar: View {
    /// How much room scrolling content leaves under itself so its last rows clear the bar.
    static let clearance: CGFloat = 96
    /// The bar's corner radius; everything inside it is concentric with it.
    static let radius: CGFloat = 26
    static let inset: CGFloat = 10

    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some View {
        HStack(spacing: 20) {
            NowPlaying()
                .frame(minWidth: 150, maxWidth: 300, alignment: .leading)
                .layoutPriority(3)
            VStack(spacing: 2) {
                Transport()
                SeekBar()
            }
            .frame(minWidth: 240, idealWidth: 460, maxWidth: 520)
            .layoutPriority(2)
            Extras()
                .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .padding(Self.inset)
        .padding(.trailing, 6)
        .glassPanel(radius: Self.radius)
        .padding(.horizontal, 12)
        .padding(.bottom, 12)
        .disabled(!daemon.connected)
    }
}

private struct NowPlaying: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some View {
        HStack(spacing: 12) {
            let track = daemon.track
            Artwork(ref: track?.hasArtwork == true ? track?.artwork : nil)
                .cover(52, radius: PlayerBar.radius - PlayerBar.inset)
                .onTapGesture { shell.fullPlayer = true }
                .help("Now Playing")
                .accessibilityAddTraits(.isButton)
            VStack(alignment: .leading, spacing: 2) {
                Text(track?.title ?? String(localized: "Not Playing"))
                    .font(.body.weight(.semibold))
                    .lineLimit(1)
                if let track {
                    Button(track.artist) { shell.openArtist(of: track) }
                        .buttonStyle(.plain)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            if let track {
                FavoriteButton(key: track.key)
            }
        }
    }
}

private struct Transport: View {
    private var daemon: Daemon { .shared }

    var body: some View {
        HStack(spacing: 6) {
            Button("Shuffle", systemImage: "shuffle") { daemon.toggleShuffle() }
                .buttonStyle(BarButton(size: 30, lit: daemon.shuffle))
                .font(.system(size: 13, weight: .semibold))
            Button("Previous", systemImage: "backward.fill") { daemon.previous() }
                .buttonStyle(BarButton(size: 36, primary: true))
                .font(.system(size: 18))
            Button(daemon.playing ? "Pause" : "Play", systemImage: daemon.playing ? "pause.fill" : "play.fill") {
                daemon.toggle()
            }
            .buttonStyle(BarButton(size: 42, primary: true))
            .font(.system(size: 26))
            .contentTransition(.symbolEffect(.replace))
            Button("Next", systemImage: "forward.fill") { daemon.next() }
                .buttonStyle(BarButton(size: 36, primary: true))
                .font(.system(size: 18))
            Button("Repeat", systemImage: daemon.loop == .track ? "repeat.1" : "repeat") { daemon.cycleLoop() }
                .buttonStyle(BarButton(size: 30, lit: daemon.loop == .queue || daemon.loop == .track))
                .font(.system(size: 13, weight: .semibold))
                .contentTransition(.symbolEffect(.replace))
        }
        .labelStyle(.iconOnly)
        .disabled(daemon.track == nil)
    }
}

private struct SeekBar: View {
    private var daemon: Daemon { .shared }
    @State private var scrub: Double?

    var body: some View {
        TimelineView(.animation(minimumInterval: 0.25, paused: !daemon.playing)) { _ in
            let duration = daemon.duration
            let position = scrub ?? daemon.position()
            HStack(spacing: 10) {
                Text(Duration.seconds(position).clock)
                    .frame(width: 38, alignment: .trailing)
                Scrubber(
                    label: "Position",
                    value: duration > 0 ? position / duration : 0,
                    change: { scrub = $0 * duration },
                    commit: {
                        daemon.seek(to: $0 * duration)
                        scrub = nil
                    }
                )
                .disabled(duration <= 0 || daemon.track?.seekable == false)
                Text(Duration.seconds(duration).clock)
                    .frame(width: 38, alignment: .leading)
            }
            .font(.caption2.monospacedDigit())
            .foregroundStyle(.secondary)
        }
    }
}

private struct Extras: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some View {
        HStack(spacing: 4) {
            if daemon.capabilities.externalDevices {
                ExternalDevicesMenu()
            }
            paneButton(.lyrics)
            paneButton(.queue)
            Button(daemon.muted ? "Unmute" : "Mute", systemImage: volumeSymbol) { daemon.toggleMute() }
                .buttonStyle(BarButton(size: 30))
                .contentTransition(.symbolEffect(.replace))
            Scrubber(
                label: "Volume",
                value: Double(daemon.muted ? 0 : daemon.volume),
                change: { daemon.setVolume(Float($0)) },
                commit: { daemon.setVolume(Float($0)) }
            )
            .frame(minWidth: 50, idealWidth: 90, maxWidth: 90)
            .padding(.leading, 2)
        }
        .labelStyle(.iconOnly)
        .font(.system(size: 14, weight: .medium))
    }

    private func paneButton(_ pane: Pane) -> some View {
        Button(pane.title, systemImage: pane.symbol) { shell.show(pane) }
            .buttonStyle(BarButton(size: 30, lit: shell.inspector && shell.pane == pane))
            .help(pane.title)
    }

    private var volumeSymbol: String {
        let volume = daemon.volume
        if daemon.muted || volume == 0 { return "speaker.slash.fill" }
        if volume < 0.34 { return "speaker.wave.1.fill" }
        if volume < 0.67 { return "speaker.wave.2.fill" }
        return "speaker.wave.3.fill"
    }
}

/// A borderless symbol button for the bar: secondary until hovered or pressed, the accent when
/// it is on, with the hover highlight the system gives toolbar items.
private struct BarButton: ButtonStyle {
    var size: CGFloat
    var lit = false
    var primary = false
    @State private var hovering = false
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .foregroundStyle(lit ? AnyShapeStyle(.tint) : primary || hovering ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
            .frame(width: size, height: size)
            .background {
                Circle()
                    .fill(.primary.opacity(configuration.isPressed ? 0.14 : hovering && enabled ? 0.07 : 0))
            }
            .contentShape(.circle)
            .scaleEffect(configuration.isPressed ? 0.92 : 1)
            .opacity(enabled ? 1 : 0.4)
            .onHover { hovering = $0 }
            .animation(.snappy(duration: 0.15), value: configuration.isPressed)
            .animation(.snappy(duration: 0.15), value: hovering)
    }
}

/// An icon button whose whole circle takes the click, not just the glyph: the frame and hit
/// shape sit inside the style, so glass or a highlight drawn around it stays clickable too.
struct CircleButton: ButtonStyle {
    var size: CGFloat
    /// A soft fill behind the glyph, for the selected one of a set of toggles.
    var lit = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .labelStyle(.iconOnly)
            .frame(width: size, height: size, alignment: .center)
            .background {
                if lit { Circle().fill(.white.opacity(0.22)) }
            }
            .contentShape(.circle)
            .opacity(configuration.isPressed ? 0.6 : 1)
    }
}

/// A thin track that thickens under the pointer, the way Music draws its scrubbers. It reports
/// values while dragging and commits on release; VoiceOver sees a standard slider.
struct Scrubber: View {
    let label: LocalizedStringKey
    let value: Double
    var change: (Double) -> Void
    var commit: (Double) -> Void
    @State private var hovering = false
    @State private var dragging = false
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        GeometryReader { proxy in
            let width = max(proxy.size.width, 1)
            let active = (hovering || dragging) && enabled
            ZStack(alignment: .leading) {
                Capsule().fill(.primary.opacity(0.2))
                Capsule()
                    .fill(.primary.opacity(active ? 0.95 : 0.75))
                    .frame(width: width * min(max(value, 0), 1))
            }
            .frame(height: active ? 7 : 4)
            .frame(maxHeight: .infinity)
            .contentShape(.rect)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { drag in
                        dragging = true
                        change(min(max(drag.location.x / width, 0), 1))
                    }
                    .onEnded { drag in
                        dragging = false
                        commit(min(max(drag.location.x / width, 0), 1))
                    }
            )
            .onHover { hovering = $0 }
            .animation(.snappy(duration: 0.15), value: active)
        }
        .frame(height: 14)
        .accessibilityRepresentation {
            Slider(value: Binding(get: { value }, set: { commit($0) }), in: 0...1) {
                Text(label)
            }
        }
    }
}

extension View {
    /// Float the player bar over a page, with room left under its scrolling content to clear it.
    /// Each page carries its own, since a pushed page covers anything attached to the stack.
    func withPlayerBar() -> some View {
        contentMargins(.bottom, PlayerBar.clearance, for: .scrollContent)
            .overlay(alignment: .bottom) { PlayerBar() }
    }

    /// Liquid Glass where the system has it, a material panel before that.
    @ViewBuilder
    func glassPanel(radius: CGFloat) -> some View {
        if #available(macOS 26.0, *) {
            glassEffect(.regular, in: .rect(cornerRadius: radius, style: .continuous))
        } else {
            background(.bar, in: .rect(cornerRadius: radius, style: .continuous))
                .shadow(color: .black.opacity(0.12), radius: 10, y: 3)
        }
    }

    /// A glass button, tinted when it is the main action or the selected choice.
    @ViewBuilder
    func glassButton(prominent: Bool = false) -> some View {
        if #available(macOS 26.0, *) {
            if prominent { buttonStyle(.glassProminent) } else { buttonStyle(.glass) }
        } else {
            if prominent { buttonStyle(.borderedProminent) } else { buttonStyle(.bordered) }
        }
    }

    /// Content pinned under a scroll view, which on macOS 26 fades what scrolls beneath it.
    @ViewBuilder
    func bottomBar<Bar: View>(@ViewBuilder _ bar: () -> Bar) -> some View {
        if #available(macOS 26.0, *) {
            safeAreaBar(edge: .bottom, spacing: 0, content: bar)
        } else {
            safeAreaInset(edge: .bottom, spacing: 0) { bar().background(.bar) }
        }
    }

    /// A round glass backing for an icon button that floats over content.
    @ViewBuilder
    func glassCircle() -> some View {
        if #available(macOS 26.0, *) {
            glassEffect(.regular.interactive(), in: .circle)
        } else {
            background(.regularMaterial, in: .circle)
        }
    }

    /// A pressable glass card, for tiles that act as buttons.
    @ViewBuilder
    func glassCard(radius: CGFloat) -> some View {
        if #available(macOS 26.0, *) {
            glassEffect(.regular.interactive(), in: .rect(cornerRadius: radius, style: .continuous))
        } else {
            background(.quaternary.opacity(0.6), in: .rect(cornerRadius: radius, style: .continuous))
        }
    }
}
