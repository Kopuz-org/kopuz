import KopuzProto
import SwiftUI

/// A floating glass capsule: transport on the left, the playing song with its scrubber in the
/// middle, the panes and volume on the right. It sheds the volume slider, then shuffle and
/// repeat, as the window narrows.
struct PlayerBar: View {
    static let height: CGFloat = 56
    static let bottomInset: CGFloat = 14
    /// How much room scrolling content leaves under itself so its last rows clear the bar.
    static let clearance: CGFloat = height + bottomInset + 14
    static let maxWidth: CGFloat = 1040

    private var daemon: Daemon { .shared }

    var body: some View {
        ViewThatFits(in: .horizontal) {
            layout(.full)
            layout(.noSlider)
            layout(.essential)
            layout(.compact)
        }
        .frame(height: Self.height)
        .frame(maxWidth: Self.maxWidth)
        .glassCapsule()
        .padding(.horizontal, 16)
        .padding(.bottom, Self.bottomInset)
        // Take the width offered rather than the widest layout's, so the bar never holds the
        // detail column open past the window.
        .frame(minWidth: 0, maxWidth: .infinity)
        .disabled(!daemon.connected)
    }

    fileprivate enum Density {
        case full, noSlider, essential, compact
    }

    private func layout(_ density: Density) -> some View {
        HStack(spacing: density == .compact ? 8 : 14) {
            Transport(modes: density == .full || density == .noSlider)
            NowPlaying()
                .frame(minWidth: density == .compact ? 90 : 170, idealWidth: 280, maxWidth: .infinity)
            Extras(slider: density == .full, volume: density != .compact)
        }
        .padding(.leading, 10)
        .padding(.trailing, density == .full ? 18 : 10)
    }
}

/// The cover, the title over the artist, and a hairline scrubber under them. The clock and the
/// thicker track show while the pointer is over the song, the way Music keeps its bar quiet.
private struct NowPlaying: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var hovering = false
    @State private var scrub: Double?
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    var body: some View {
        let track = daemon.track
        HStack(spacing: 10) {
            BarCover(track: track)
            if let track {
                VStack(alignment: .leading, spacing: 0) {
                    Button(track.title) { shell.openAlbum(of: track) }
                        .buttonStyle(.plain)
                        .allowsHitTesting(!track.albumID.isEmpty)
                        .font(.system(size: 13, weight: .semibold))
                        .lineLimit(1)
                        .help(track.title)
                    // The clock shares the artist's line so a long title keeps the full width.
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Button(track.artist) { shell.openArtist(of: track) }
                            .buttonStyle(.plain)
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .layoutPriority(1)
                        if let external = daemon.external {
                            Label(external.hasDevice ? external.device : external.kind, systemImage: "hifispeaker")
                                .font(.caption)
                                .lineLimit(1)
                        } else if let from = shell.playingFrom {
                            Button("\u{00B7} \(from.name)") { shell.open(from.route) }
                                .buttonStyle(.plain)
                                .font(.system(size: 12))
                                .foregroundStyle(.tertiary)
                                .lineLimit(1)
                                .help("\(fluent("playing_from")) \(from.name)")
                        }
                        Spacer(minLength: 0)
                        Clock(scrub: scrub, visible: hovering || scrub != nil)
                            .opacity(hovering || scrub != nil ? 1 : 0)
                    }
                    SeekLine(scrub: $scrub, expanded: hovering)
                        .padding(.top, 3)
                }
                FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key))
                    .font(.system(size: 13, weight: .medium))
            } else {
                Text("Not Playing")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .contentShape(.rect)
        .contextMenu {
            if let track { TrackMenu(track: track, play: nil) }
            Divider()
            PlaybackOptions()
        }
        .onHover { hovering = $0 }
        .animation(reduceMotion ? nil : .snappy(duration: 0.18), value: hovering)
    }

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }
}

/// The playing song's cover, which opens Now Playing: under the pointer it dims and shows the
/// expand glyph, as Music's does.
private struct BarCover: View {
    let track: Track?
    @State private var hovering = false

    var body: some View {
        let open = track != nil
        Artwork(ref: track?.hasArtwork == true ? track?.artwork : nil)
            .cover(40, radius: 5)
            .overlay {
                if open && hovering {
                    ZStack {
                        Color.black.opacity(0.35)
                        Image(systemName: "arrow.up.left.and.arrow.down.right")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(.white)
                    }
                    .clipShape(.rect(cornerRadius: 5, style: .continuous))
                    .transition(.opacity)
                }
            }
            .shadow(color: .black.opacity(0.16), radius: 2, y: 1)
            .contentShape(.rect(cornerRadius: 5, style: .continuous))
            .onTapGesture { if open { Shell.shared.fullPlayer = true } }
            .onHover { hovering = $0 }
            .pictureMenu(track?.hasArtwork == true ? track?.artwork : nil, name: track.map { "\($0.artist) - \($0.title)" } ?? "") {
                if let track { TrackMenu(track: track, play: nil) }
            }
            .animation(.easeOut(duration: 0.12), value: hovering)
            .help(open ? "Open Full Player" : "Not Playing")
            .accessibilityElement()
            .accessibilityHidden(!open)
            .accessibilityLabel("Open full player")
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { if open { Shell.shared.fullPlayer = true } }
    }
}

/// Elapsed and total time, redrawn four times a second while playing.
private struct Clock: View {
    private var daemon: Daemon { .shared }
    let scrub: Double?
    /// Hidden until the pointer is over the song, and only ticking while shown.
    let visible: Bool

    var body: some View {
        TimelineView(.playhead(every: 0.5, paused: !visible || !daemon.playing || !Shell.shared.barInView)) { _ in
            let duration = daemon.duration
            let position = scrub ?? daemon.position()
            Text(duration > 0
                ? "\(Duration.seconds(position).clock) / \(Duration.seconds(duration).clock)"
                : Duration.seconds(position).clock)
                .font(.system(size: 11).monospacedDigit())
                .foregroundStyle(.secondary)
                .fixedSize()
        }
    }
}

struct SeekLine: View {
    private var daemon: Daemon { .shared }
    @Binding var scrub: Double?
    let expanded: Bool

    var body: some View {
        let duration = daemon.duration
        let position = scrub ?? daemon.position()
        Scrubber(
            label: "Position",
            value: duration > 0 ? position / duration : 0,
            rate: scrub == nil && daemon.playing && duration > 0 ? daemon.speed / duration : 0,
            thickness: 2.5,
            expanded: expanded,
            change: { scrub = $0 * duration },
            commit: {
                daemon.seek(to: $0 * duration)
                scrub = nil
            }
        )
        .frame(height: 8)
        .disabled(duration <= 0 || daemon.track?.seekable == false)
    }
}

struct Transport: View {
    private var daemon: Daemon { .shared }
    let modes: Bool

    var body: some View {
        HStack(spacing: 2) {
            if modes {
                Button("Shuffle", systemImage: "shuffle") { daemon.toggleShuffle() }
                    .buttonStyle(BarButton(size: 28, lit: daemon.shuffle))
                    .font(.system(size: 12, weight: .semibold))
                    .accessibilityValue(daemon.shuffle ? "On" : "Off")
                    .help("Shuffle")
                    .padding(.trailing, 2)
            }
            Button("Previous", systemImage: "backward.fill") { daemon.previous() }
                .buttonStyle(BarButton(size: 32, primary: true))
                .font(.system(size: 14))
                .help("Previous")
            Button(daemon.playing ? "Pause" : "Play", systemImage: daemon.playing ? "pause.fill" : "play.fill") {
                daemon.toggle()
            }
            .buttonStyle(BarButton(size: 36, primary: true))
            .font(.system(size: 20))
            .contentTransition(.symbolEffect(.replace))
            .help(daemon.playing ? "Pause" : "Play")
            Button("Next", systemImage: "forward.fill") { daemon.next() }
                .buttonStyle(BarButton(size: 32, primary: true))
                .font(.system(size: 14))
                .help("Next")
            if modes {
                Button("Repeat", systemImage: daemon.loop == .track ? "repeat.1" : "repeat") { daemon.cycleLoop() }
                    .buttonStyle(BarButton(size: 28, lit: daemon.loop == .queue || daemon.loop == .track))
                    .font(.system(size: 12, weight: .semibold))
                    .contentTransition(.symbolEffect(.replace))
                    .accessibilityValue(daemon.loop == .track ? "One Song" : daemon.loop == .queue ? "All Songs" : "Off")
                    .help("Repeat")
                    .padding(.leading, 2)
            }
        }
        .labelStyle(.iconOnly)
        .disabled(daemon.track == nil)
    }
}

private struct Extras: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let slider: Bool
    var volume = true

    var body: some View {
        HStack(spacing: 2) {
            if daemon.deviceSource != nil && volume {
                ExternalDevicesMenu()
            }
            paneButton(.lyrics)
            paneButton(.queue)
            if volume {
                Button(daemon.muted ? "Unmute" : "Mute", systemImage: volumeSymbol) { daemon.toggleMute() }
                    .buttonStyle(BarButton(size: 28))
                    .contentTransition(.symbolEffect(.replace))
                    .help(daemon.muted ? "Unmute" : "Mute")
            }
            if slider {
                Scrubber(
                    label: "Volume",
                    value: Double(daemon.muted ? 0 : daemon.volume),
                    thickness: 3,
                    change: { daemon.setVolume(Float($0)) },
                    commit: { daemon.setVolume(Float($0)) }
                )
                .frame(width: 76, height: 14)
                .padding(.leading, 2)
            }
        }
        .labelStyle(.iconOnly)
        .font(.system(size: 13, weight: .medium))
    }

    private func paneButton(_ pane: Pane) -> some View {
        Button(pane.title, systemImage: pane.symbol) { shell.show(pane) }
            .buttonStyle(BarButton(size: 28, lit: shell.inspector && shell.pane == pane))
            .accessibilityAddTraits(shell.inspector && shell.pane == pane ? .isSelected : [])
            .help(pane.title)
    }

    /// The same glyph width at every level, so the slider beside it does not shift.
    private var volumeSymbol: String {
        daemon.muted || daemon.volume == 0 ? "speaker.slash.fill" : "speaker.wave.3.fill"
    }
}

/// Clips a page at its trailing edge only. Shelves and header washes run on under the floating
/// sidebar on purpose, but under the inspector a sliver of an overflowing tile smears into a
/// blurred blob behind its content, so they stop at the inspector's edge (or the window's).
private struct TrailingEdge: Shape {
    func path(in rect: CGRect) -> Path {
        let reach: CGFloat = 100_000
        return Path(CGRect(x: rect.minX - reach, y: rect.minY - reach, width: rect.width + reach, height: rect.height + reach * 2))
    }
}

/// A borderless symbol button for the bar: secondary until hovered or pressed, the accent when
/// it is on, with the hover highlight the system gives toolbar items.
private struct BarButton: ButtonStyle {
    @Environment(\.themeColors) private var colors
    var size: CGFloat
    var lit = false
    var primary = false
    @State private var hovering = false
    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    func makeBody(configuration: Configuration) -> some View {
        let motion: Animation? = Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
            ? nil : .snappy(duration: 0.15)
        configuration.label
            .foregroundStyle(lit ? AnyShapeStyle(colors["accent-soft"] ?? .accentColor) : primary || hovering ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
            .frame(width: size, height: size)
            .background {
                Circle()
                    .fill(lit
                        ? AnyShapeStyle(colors["accent-deep"] ?? Color.accentColor.opacity(0.15))
                        : AnyShapeStyle((colors["highlight-dark"] ?? Color.primary).opacity(configuration.isPressed ? 0.25 : hovering && enabled ? 0.12 : 0)))
            }
            .contentShape(.circle)
            .scaleEffect(configuration.isPressed && motion != nil ? 0.9 : 1)
            .opacity(enabled ? 1 : 0.35)
            .onHover { hovering = $0 }
            .animation(motion, value: configuration.isPressed)
            .animation(motion, value: hovering)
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
    /// For a playhead: how far `value` moves on its own per second. The fill then advances in
    /// Core Animation instead of the view redrawing with the clock.
    var rate: Double?
    /// The track's resting height; it grows by half under the pointer.
    var thickness: CGFloat = 4
    /// Thicken as if hovered, for a scrubber whose whole surrounding area counts as over it.
    var expanded = false
    var change: (Double) -> Void
    var commit: (Double) -> Void
    @State private var hovering = false
    @Environment(\.themeColors) private var colors
    @State private var dragging = false
    @Environment(\.isEnabled) private var enabled
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        GeometryReader { proxy in
            let width = max(proxy.size.width, 1)
            let active = (hovering || dragging || expanded) && enabled
            ZStack(alignment: .leading) {
                Capsule().fill(.primary.opacity(0.2))
                if let rate {
                    PlayheadFill(
                        value: value, rate: rate, opacity: active ? 0.95 : 0.75, dark: scheme == .dark
                    )
                } else {
                    Capsule()
                        .fill((colors["accent-alt"] ?? Color.primary).opacity(active ? 0.95 : 0.75))
                        .frame(width: width * min(max(value, 0), 1))
                }
            }
            .frame(height: active ? (thickness * 1.7).rounded() : thickness)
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
        .frame(minHeight: 8, idealHeight: 14)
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
    /// The bar itself is an overlay: as a `safeAreaBar`'s content, leaving the Songs table crashed
    /// in SwiftUI's table coordinator (AGGraphGetAttributeSubgraph precondition). An empty bar of
    /// its height is what gives the system's bottom scroll edge effect its extent on macOS 26.
    func withPlayerBar() -> some View {
        playerBarClearance()
            .modifier(FullScreenToolbar())
            .background { ArtworkBackground() }
            .overlay(alignment: .bottom) { PlayerBar() }
            .overlayScrollers()
            .clipShape(TrailingEdge())
            // The split view sizes the detail column from the page's ideal width when the
            // inspector opens; a shelf or a table reports its full content width there and
            // pushes the inspector past the window's edge.
            .frame(minWidth: 0, idealWidth: 420, maxWidth: .infinity)
    }

    /// The player bar's glass: a capsule, like the system's own floating bars.
    @ViewBuilder
    func glassCapsule() -> some View {
        if #available(macOS 26.0, *) {
            glassEffect(in: .capsule)
        } else {
            background(.bar, in: .capsule)
                .overlay { Capsule().strokeBorder(.primary.opacity(0.08), lineWidth: 0.5) }
                .shadow(color: .black.opacity(0.14), radius: 12, y: 4)
        }
    }

    @ViewBuilder
    fileprivate func playerBarClearance() -> some View {
        if #available(macOS 26.0, *) {
            scrollEdgeEffectStyle(.soft, for: .bottom)
                .safeAreaBar(edge: .bottom, spacing: 0) {
                    Color.clear.frame(height: PlayerBar.clearance).allowsHitTesting(false).accessibilityHidden(true)
                }
        } else {
            contentMargins(.bottom, PlayerBar.clearance, for: .scrollContent)
        }
    }

    /// Liquid Glass where the system has it, a material panel before that.
    @ViewBuilder
    func glassPanel(radius: CGFloat) -> some View {
        if #available(macOS 26.0, *) {
            glassEffect(in: .rect(cornerRadius: radius, style: .continuous))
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

/// Full-screen AppKit can put an opaque toolbar above the scroll view. Keep the
/// native controls and draw the glass only inside the toolbar's own safe area.
private struct FullScreenToolbar: ViewModifier {
    @Environment(\.windowIsFullScreen) private var fullScreen
    @State private var top: CGFloat = 0

    @ViewBuilder
    func body(content: Content) -> some View {
        if #available(macOS 26.0, *) {
            let extend = fullScreen && top > 0
            content
                .safeAreaBar(edge: .top, spacing: 0) {
                    if extend {
                        Color.clear
                            .frame(height: top)
                            .glassEffect(.regular, in: .rect)
                            .allowsHitTesting(false)
                            .accessibilityHidden(true)
                    }
                }
                .ignoresSafeArea(.container, edges: extend ? .top : [])
                .onGeometryChange(for: CGFloat.self) { $0.safeAreaInsets.top } action: { top = $0 }
                .toolbarBackgroundVisibility(extend ? .hidden : .automatic, for: .windowToolbar)
        } else {
            content
        }
    }
}
