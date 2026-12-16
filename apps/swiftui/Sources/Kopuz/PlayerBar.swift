import KopuzProto
import SwiftUI

/// A floating glass capsule with transport in the center and controls that fold as it narrows.
struct PlayerBar: View {
    static let height: CGFloat = 64
    static let bottomInset: CGFloat = 12
    static var top: Bool { Preferences.shared.config.playerBarPosition == .top }
    static var clearance: CGFloat { height + bottomInset + 14 }
    @AppStorage("bar.size") private var size = BarSize.normal
    fileprivate static let leadingInset: CGFloat = 13
    /// Keeps the volume slider's end out of the capsule's round end.
    fileprivate static let trailingInset: CGFloat = 24

    private var daemon: Daemon { .shared }

    var body: some View {
        let scale = size.scale
        GeometryReader { proxy in
            ViewThatFits(in: .horizontal) {
                layout(.full)
                layout(.noSlider)
                layout(.essential)
                layout(.compact)
            }
            .frame(width: proxy.size.width / scale, height: Self.height)
            .glassCapsule()
            .scaleEffect(scale, anchor: .topLeading)
        }
        .frame(height: Self.height * scale)
        .padding(.horizontal, 16)
        .padding(Self.top ? .top : .bottom, Self.bottomInset)
        // Take the width offered rather than the widest layout's, so the bar never holds the
        // detail column open past the window.
        .frame(minWidth: 0, maxWidth: .infinity)
        .disabled(!daemon.connected)
    }

    fileprivate enum Density {
        case full, noSlider, essential, compact
    }

    private func layout(_ density: Density) -> some View {
        let compact = density == .compact
        let full = density == .full || density == .noSlider
        return BarZones(spacing: compact ? 10 : 16) {
            NowPlaying()
                .frame(minWidth: compact ? 0 : 180, idealWidth: compact ? 130 : 180, maxWidth: .infinity, alignment: .leading)
            BarRows {
                Transport(modes: full)
            } lower: {
                SeekRow(times: full)
            }
            .frame(minWidth: full ? 260 : compact ? 104 : 200, idealWidth: full ? 260 : compact ? 150 : 200, maxWidth: BarZones.centreMax)
            Extras(slider: density == .full, volume: !compact)
                .frame(minWidth: compact ? 0 : 180, maxWidth: .infinity, alignment: .trailing)
        }
        .padding(.leading, Self.leadingInset)
        .padding(.trailing, Self.trailingInset)
    }
}

/// The bar's grid: an upper row for the title and the buttons over a lower row for the artist
/// and the scrubbers, shared by all three zones so their lines meet across the bar. The pair is
/// padded so the midpoint between the two rows' centres, not the middle of their frames, lands
/// on the capsule's centre line.
private struct BarRows<Upper: View, Lower: View>: View {
    private static var upperHeight: CGFloat { 32 }
    private static var lowerHeight: CGFloat { 12 }
    var alignment: HorizontalAlignment = .center
    @ViewBuilder var upper: Upper
    @ViewBuilder var lower: Lower

    var body: some View {
        VStack(alignment: alignment, spacing: 0) {
            upper.frame(height: Self.upperHeight)
            lower.frame(height: Self.lowerHeight)
        }
        .padding(.bottom, (Self.upperHeight - Self.lowerHeight) / 2)
    }
}

/// `ViewThatFits` compares the window with the width needed to keep the transport
/// centred between two equal sides. Its last choice can get less than that width.
private struct BarZones: Layout {
    static let centreMax: CGFloat = 520
    var spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let ideal = subviews.map { $0.sizeThatFits(.unspecified) }
        let height = ideal.map(\.height).max() ?? 0
        guard ideal.count == 3 else { return CGSize(width: proposal.width ?? 0, height: height) }
        let minimum = max(ideal[0].width, ideal[2].width) * 2 + ideal[1].width + spacing * 2
        let width = proposal.width.flatMap { $0.isFinite ? $0 : nil } ?? minimum
        return CGSize(width: width, height: proposal.height ?? height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        guard subviews.count == 3 else { return }
        let ideal = subviews.map { $0.sizeThatFits(.unspecified).width }
        let gaps = spacing * 2
        let side = max(ideal[0], ideal[2], bounds.width / 4, (bounds.width - Self.centreMax - gaps) / 2)
        var leading = side
        var centre = bounds.width - side * 2 - gaps
        if centre < ideal[1] {
            // The compact bar can run out of room for equal sides. Use the space
            // beside the pane buttons before truncating the song or the scrubber.
            let minimum = subviews[1].sizeThatFits(.zero).width
            let available = max(minimum, bounds.width - gaps - ideal[2])
            leading = min(ideal[0], available - minimum)
            centre = min(ideal[1], available - leading)
        }
        let trailing = max(0, bounds.width - gaps - leading - centre)
        let height = bounds.height
        subviews[0].place(at: CGPoint(x: bounds.minX, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(width: leading, height: height))
        subviews[1].place(at: CGPoint(x: bounds.minX + leading + spacing, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(width: centre, height: height))
        subviews[2].place(at: CGPoint(x: bounds.maxX, y: bounds.midY), anchor: .trailing, proposal: ProposedViewSize(width: trailing, height: height))
    }
}

/// The cover, then the title and its favorite button over the artist.
private struct NowPlaying: View {
    @AppStorage("bar.favorite") private var favorite = true
    @AppStorage("bar.quality") private var quality = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }

    var body: some View {
        let track = daemon.track
        HStack(spacing: 10) {
            BarCover(track: track).id(track?.key).transition(.opacity)
            if let track {
                BarRows(alignment: .leading) {
                    HStack(spacing: 4) {
                        Button { shell.openAlbum(of: track) } label: { MovingTitle(title: track.title) }
                            .buttonStyle(.plain)
                            .font(.system(size: 13, weight: .semibold))
                            .lineLimit(1)
                            .help(track.title)
                        if favorite {
                            FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key))
                                .font(.system(size: 12, weight: .medium))
                        }
                    }
                } lower: {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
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
                        } else if quality, !track.qualityLine.isEmpty {
                            Text(track.qualityLine).font(.caption).lineLimit(1).help(track.qualityLine)
                        } else if let from = shell.playingFrom {
                            Button("\u{00B7} \(from.name)") { shell.open(from.route) }
                                .buttonStyle(.plain)
                                .font(.system(size: 12))
                                .foregroundStyle(.tertiary)
                                .lineLimit(1)
                                .help("\(fluent("playing_from")) \(from.name)")
                        }
                    }
                }
                .id(track.key)
                .transition(.opacity)
            } else {
                Text("Not Playing")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
        }
        .animation(reduceMotion || Preferences.shared.config.reduceAnimations ? nil : .easeInOut(duration: 0.2), value: track?.key)
        .contentShape(.rect)
        .contextMenu {
            if let track { TrackMenu(track: track, play: nil) }
            Divider()
            PlaybackOptions()
        }
    }
}

extension Track {
    var qualityLine: String {
        var parts = [format.uppercased()]
        if bitDepth > 0 { parts.append("\(bitDepth)-bit") }
        if khz > 0 { parts.append(String(format: "%.1f kHz", Double(khz) / 1000)) }
        return parts.filter { !$0.isEmpty }.joined(separator: " · ")
    }
}

private struct MovingTitle: View {
    let title: String
    @State private var hovering = false
    @State private var offset: CGFloat = 0
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        Text(title).lineLimit(1)
            .opacity(hovering ? 0 : 1)
            .overlay(alignment: .leading) {
                if hovering {
                    GeometryReader { frame in
                        let width = frame.size.width
                        Text(title)
                            .fixedSize()
                            .onGeometryChange(for: CGFloat.self) { $0.size.width - width } action: { distance in
                                guard distance > 0 else { return }
                                withAnimation(.linear(duration: max(2, distance / 30)).delay(0.7).repeatForever(autoreverses: true)) {
                                    offset = -distance
                                }
                            }
                            .offset(x: offset)
                            .accessibilityHidden(true)
                    }
                    .clipped()
                }
            }
            .onHover { over in
                hovering = over && !reduceMotion && !Preferences.shared.config.reduceAnimations
                if !hovering { offset = 0 }
            }
    }
}

/// The playing song's cover, which opens Now Playing: under the pointer it dims and shows the
/// expand glyph, as Music's does.
private struct BarCover: View {
    @AppStorage("bar.cover") private var cover = 44
    private var size: CGFloat { CGFloat(cover) }
    let track: Track?
    @State private var hovering = false

    var body: some View {
        let open = track != nil
        Artwork(ref: track?.hasArtwork == true ? track?.artwork : nil)
            .aspectRatio(1, contentMode: .fit)
            .frame(width: size, height: size)
            .overlay {
                if open && hovering {
                    ZStack {
                        Color.black.opacity(0.35)
                        Image(systemName: "arrow.up.left.and.arrow.down.right")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(.white)
                    }
                    .transition(.opacity)
                }
            }
            .barCover()
            .shadow(color: .black.opacity(0.16), radius: 2, y: 1)
            .onTapGesture { if open { Shell.shared.fullPlayer.toggle() } }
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

extension View {
    /// A plain rounded square, as music apps show covers; following the capsule's round end
    /// made it lopsided.
    fileprivate func barCover() -> some View {
        coverClip(RoundedRectangle(cornerRadius: 8, style: .continuous))
    }

    private func coverClip(_ shape: some Shape) -> some View {
        clipShape(shape)
            .overlay { shape.stroke(.primary.opacity(0.08), lineWidth: 1).clipShape(shape) }
            .contentShape(shape)
    }
}

/// The elapsed time, the seek bar with its thumb and the total time, redrawn twice a second
/// while playing and the bar is on screen. The thumb has to move with the clock, so the fill
/// sits at the playhead too rather than advancing on its own in Core Animation.
private struct SeekRow: View {
    private var daemon: Daemon { .shared }
    let times: Bool
    @State private var scrub: Double?

    var body: some View {
        let duration = daemon.duration
        let playing = daemon.track != nil
        TimelineView(.playhead(every: 0.5, paused: scrub != nil || !daemon.playing || !Shell.shared.onScreen || (Shell.shared.fullPlayer && !Preferences.shared.config.fullscreenUsePlayerBar))) { _ in
            let position = scrub ?? daemon.position()
            HStack(spacing: 8) {
                if times {
                    Text(Duration.seconds(position).clock)
                        .frame(minWidth: 32, alignment: .trailing)
                        .opacity(playing ? 1 : 0)
                }
                Scrubber(
                    label: "Position",
                    value: duration > 0 ? position / duration : 0,
                    rate: 0,
                    thumb: true,
                    duration: duration,
                    change: { scrub = $0 * duration },
                    commit: {
                        daemon.seek(to: $0 * duration)
                        scrub = nil
                    }
                )
                .frame(height: 12)
                .disabled(daemon.loading || duration <= 0 || daemon.track?.seekable == false)
                if times {
                    PlaybackClock(duration: duration, position: position)
                        .frame(minWidth: 32, alignment: .leading)
                        .opacity(playing ? 1 : 0)
                }
            }
            .font(.system(size: 11).monospacedDigit())
            .foregroundStyle(.secondary)
            .lineLimit(1)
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
            duration: duration,
            change: { scrub = $0 * duration },
            commit: {
                daemon.seek(to: $0 * duration)
                scrub = nil
            }
        )
        .frame(height: 8)
        .disabled(daemon.loading || duration <= 0 || daemon.track?.seekable == false)
    }
}

struct Transport: View {
    @AppStorage("bar.shuffle") private var shuffle = true
    @AppStorage("bar.repeat") private var loop = true
    private var daemon: Daemon { .shared }
    let modes: Bool

    var body: some View {
        HStack(spacing: 6) {
            if modes && shuffle {
                Button("Shuffle", systemImage: "shuffle") { daemon.toggleShuffle() }
                    .buttonStyle(BarButton(size: 28, lit: daemon.shuffle))
                    .font(.system(size: 12, weight: .semibold))
                    .accessibilityValue(daemon.shuffle ? "On" : "Off")
                    .help(Command.shuffle.tooltip)
                    .padding(.trailing, 2)
            }
            Button("Previous", systemImage: "backward.fill") { daemon.previous() }
                .buttonStyle(BarButton(size: 30, primary: true))
                .font(.system(size: 14))
                .help(Command.previous.tooltip)
            Button(daemon.playing ? "Pause" : "Play", systemImage: daemon.playing ? "pause.fill" : "play.fill") {
                daemon.toggle()
            }
            .buttonStyle(BarButton(size: 32, primary: true, filled: true))
            .font(.system(size: 17))
            .contentTransition(.symbolEffect(.replace))
            .help(daemon.playing ? "Pause" : "Play")
            Button("Next", systemImage: "forward.fill") { daemon.next() }
                .buttonStyle(BarButton(size: 30, primary: true))
                .font(.system(size: 14))
                .help(Command.next.tooltip)
            if modes && loop {
                Button("Repeat", systemImage: daemon.loop == .track ? "repeat.1" : "repeat") { daemon.cycleLoop() }
                    .buttonStyle(BarButton(size: 28, lit: daemon.loop == .queue || daemon.loop == .track))
                    .font(.system(size: 12, weight: .semibold))
                    .contentTransition(.symbolEffect(.replace))
                    .accessibilityValue(daemon.loop == .track ? "One Song" : daemon.loop == .queue ? "All Songs" : "Off")
                    .help(Command.loop.tooltip)
                    .padding(.leading, 2)
            }
        }
        .labelStyle(.iconOnly)
        .disabled(daemon.track == nil)
    }
}

private struct Extras: View {
    @AppStorage("bar.volume") private var showVolume = true
    @AppStorage("bar.queue") private var showQueue = true
    @AppStorage("bar.lyrics") private var showLyrics = true
    @Environment(\.openWindow) private var openWindow
    @State private var quick = false
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let slider: Bool
    var volume = true

    var body: some View {
        BarRows(alignment: .trailing) {
            HStack(spacing: 4) {
                if volume {
                    AudioOutputMenu(named: true)
                }
                if showLyrics && volume { paneButton(.lyrics) }
                if showQueue && volume { paneButton(.queue) }
                if daemon.hasQuickControls && volume {
                    Button("Integration Controls", systemImage: "slider.horizontal.3") { quick.toggle() }
                        .buttonStyle(BarButton(size: 28, lit: quick))
                        .popover(isPresented: $quick) {
                            GroupedSettingsForm { IntegrationControls(quick: true) }.frame(width: 380, height: 320)
                        }
                }
                Menu("More", systemImage: "ellipsis") {
                    Button("Mini Player", systemImage: "pip") { openWindow(id: "mini") }
                    if let track = daemon.track {
                        Divider()
                        TrackMenu(track: track, play: nil)
                    }
                    Divider()
                    PlaybackOptions()
                }.menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                if showVolume {
                    Button(daemon.muted ? "Unmute" : "Mute", systemImage: daemon.volumeSymbol) { daemon.toggleMute() }
                        .overlay { VolumeScroll() }
                        .buttonStyle(BarButton(size: 28))
                        .contentTransition(.symbolEffect(.replace))
                        .help(daemon.muted ? "Unmute" : "Mute")
                }
            }
        } lower: {
            if slider && showVolume {
                // Inset by the knob's radius, so the knob stays within the buttons above.
                Scrubber(
                    label: "Volume",
                    value: Double(daemon.muted ? 0 : daemon.volume),
                    thumb: true,
                    change: { daemon.setVolume(Float($0)) },
                    commit: { daemon.setVolume(Float($0)) }
                )
                .frame(maxWidth: .infinity)
                .padding(.horizontal, 5)
                .overlay { VolumeScroll() }
            }
        }
        // Sized by the buttons, so the slider under them spans exactly their row.
        .fixedSize(horizontal: true, vertical: false)
        .labelStyle(.iconOnly)
        .font(.system(size: 12, weight: .medium))
    }

    private func paneButton(_ pane: Pane) -> some View {
        let selected = shell.fullPlayer ? shell.nowPlayingSide == pane : shell.inspector && shell.pane == pane
        return Button(pane.title, systemImage: pane.symbol) {
            if shell.fullPlayer { shell.nowPlayingSide = selected ? nil : pane }
            else { shell.show(pane) }
        }
            .buttonStyle(BarButton(size: 28, lit: selected))
            .accessibilityAddTraits(selected ? .isSelected : [])
            .help(pane == .queue ? Command.queue.tooltip : pane == .lyrics ? Command.lyrics.tooltip : String(localized: "Plugins"))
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
/// it is on, with the hover highlight the system gives toolbar items. A filled one sits on a
/// solid circle, for the main action.
private struct BarButton: ButtonStyle {
    @Environment(\.themeColors) private var colors
    var size: CGFloat
    var lit = false
    var primary = false
    var filled = false
    @State private var hovering = false
    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    func makeBody(configuration: Configuration) -> some View {
        let motion: Animation? = Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
            ? nil : .snappy(duration: 0.15)
        let highlight = (colors["highlight-dark"] ?? Color.primary).opacity(configuration.isPressed ? 0.25 : hovering && enabled ? 0.12 : 0)
        configuration.label
            .foregroundStyle(lit ? AnyShapeStyle(.tint) : primary || hovering ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
            .frame(width: size, height: size)
            .background {
                if filled {
                    Circle().fill(.quaternary)
                } else if lit {
                    Circle().fill(.tint.opacity(0.14))
                }
                Circle().fill(highlight)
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

struct PlaybackClock: View {
    let duration: Double
    let position: Double
    @AppStorage("bar.remaining") private var remaining = false

    var body: some View {
        Button {
            remaining.toggle()
        } label: {
            Text(duration > 0 ? (remaining ? "-" + Duration.seconds(max(0, duration - position)).clock : Duration.seconds(duration).clock) : "")
        }
        .buttonStyle(.plain)
        .help(remaining ? "Show Duration" : "Show Time Remaining")
        .disabled(duration <= 0)
    }
}

struct Scrubber: View {
    static func ranges(_ input: [Kopuz_V1_BufferedRange], played: Double) -> [ClosedRange<Double>] {
        var merged: [ClosedRange<Double>] = []
        for range in input where range.total > 0 {
            let start = min(1, Double(range.start) / Double(range.total))
            let end = min(1, Double(range.end) / Double(range.total))
            guard end > start else { continue }
            if let last = merged.last, start - last.upperBound <= 0.0075 {
                merged[merged.count - 1] = last.lowerBound...max(last.upperBound, end)
            } else {
                merged.append(start...end)
            }
        }
        if let index = merged.firstIndex(where: { $0.upperBound >= played && $0.lowerBound <= played + 0.05 }),
           merged[index].lowerBound > played {
            merged[index] = played...merged[index].upperBound
        }
        return merged
    }

    static func adjusted(_ value: Double, key: KeyEquivalent, duration: Double?) -> Double? {
        let step = duration.map { 5 / max(1, $0) } ?? 0.05
        let result: Double
        switch key {
        case .leftArrow, .downArrow: result = value - step
        case .rightArrow, .upArrow: result = value + step
        case .home: result = 0
        case .end: result = 1
        case .pageUp: result = value + step * 10
        case .pageDown: result = value - step * 10
        default: return nil
        }
        return min(1, max(0, result))
    }
    let label: LocalizedStringKey
    let value: Double
    /// For a playhead: how far `value` moves on its own per second. The fill then advances in
    /// Core Animation instead of the view redrawing with the clock.
    var rate: Double?
    /// The track's resting height; it grows by half under the pointer.
    var thickness: CGFloat = 4
    /// Thicken as if hovered, for a scrubber whose whole surrounding area counts as over it.
    var expanded = false
    /// A round knob at `value`. It does not follow a nonzero `rate`, so a playhead with a knob
    /// passes a `rate` of 0 and redraws with its clock.
    var thumb = false
    var duration: Double?
    @State private var pointer: Double?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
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
            let opening = duration != nil && Daemon.shared.loading
            ZStack(alignment: .leading) {
                Capsule().fill(.primary.opacity(0.2))
                if opening {
                    if reduceMotion {
                        Capsule().fill(.secondary).frame(width: width * 0.3)
                    } else {
                        ProgressView().progressViewStyle(.linear)
                    }
                } else if let rate {
                    let ranges = Self.ranges(Daemon.shared.buffered, played: value)
                    ForEach(ranges, id: \.lowerBound) { range in
                        Capsule().fill(.primary.opacity(0.25))
                            .frame(width: width * (range.upperBound - range.lowerBound))
                            .offset(x: width * range.lowerBound)
                    }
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
            .overlay(alignment: .leading) {
                if thumb && enabled {
                    let diameter: CGFloat = active ? 12 : 10
                    Circle()
                        .fill(.white)
                        .shadow(color: .black.opacity(0.3), radius: 1.5, y: 0.5)
                        .frame(width: diameter, height: diameter)
                        .offset(x: width * min(max(value, 0), 1) - diameter / 2)
                        .allowsHitTesting(false)
                }
            }
            .frame(maxHeight: .infinity)
            .contentShape(.rect)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { drag in
                        if duration == nil { Daemon.shared.holdingVolume = true }
                        dragging = true
                        change(min(max(drag.location.x / width, 0), 1))
                    }
                    .onEnded { drag in
                        dragging = false
                        if duration == nil { Daemon.shared.holdingVolume = false }
                        commit(min(max(drag.location.x / width, 0), 1))
                    }
            )
            .onContinuousHover { phase in
                switch phase {
                case .active(let point):
                    hovering = true
                    if duration != nil { pointer = min(width, max(0, point.x)) }
                case .ended:
                    hovering = false
                    pointer = nil
                }
            }
            .overlay(alignment: .topLeading) {
                if let duration, let pointer, enabled {
                    Text(Duration.seconds(pointer / width * duration).clock)
                        .font(.caption.monospacedDigit()).foregroundStyle(.primary)
                        .padding(.horizontal, 7).padding(.vertical, 3)
                        .background(.regularMaterial, in: .capsule)
                        .fixedSize().position(x: min(width - 22, max(22, pointer)), y: -14)
                        .allowsHitTesting(false)
                }
            }
            .animation(reduceMotion ? nil : .snappy(duration: 0.15), value: active)
        }
        .frame(minHeight: 8, idealHeight: 14)
        .focusable(enabled)
        .onKeyPress(phases: [.down, .repeat]) { press in
            guard enabled, press.modifiers.intersection([.command, .control, .option]).isEmpty else { return .ignored }
            let current = duration.map { Daemon.shared.position() / max($0, 0.001) } ?? value
            guard let next = Self.adjusted(current, key: press.key, duration: duration) else { return .ignored }
            commit(next)
            return .handled
        }
        .onDisappear {
            if duration == nil && dragging { Daemon.shared.holdingVolume = false }
        }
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
        let top = PlayerBar.top
        return modifier(PlayerBarSpacing(top: top))
            .modifier(PageToolbar())
            .background { ArtworkBackground().ignoresSafeArea(.container, edges: .top) }
            .overlay(alignment: top ? .top : .bottom) { PlayerBar() }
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
            modifier(ThemedGlass(shape: .capsule))
        } else {
            background(.bar, in: .capsule)
                .overlay { Capsule().strokeBorder(.primary.opacity(0.08), lineWidth: 0.5) }
                .shadow(color: .black.opacity(0.14), radius: 12, y: 4)
        }
    }

    /// Liquid Glass where the system has it, a material panel before that.
    @ViewBuilder
    func glassPanel(radius: CGFloat) -> some View {
        if #available(macOS 26.0, *) {
            modifier(ThemedGlass(shape: .rect(cornerRadius: radius, style: .continuous)))
        } else {
            background(.bar, in: .rect(cornerRadius: radius, style: .continuous))
                .shadow(color: .black.opacity(0.12), radius: 10, y: 3)
        }
    }

    /// A glass button, tinted when it is the main action or the selected choice.
    @ViewBuilder
    func glassButton(prominent: Bool = false) -> some View {
        if #available(macOS 26.0, *) {
            modifier(ThemedGlassButton(prominent: prominent))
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

    /// Content pinned over a scroll view, which on macOS 26 fades what scrolls beneath it all the
    /// way up to the window's edge.
    @ViewBuilder
    func topBar<Bar: View>(@ViewBuilder _ bar: () -> Bar) -> some View {
        if #available(macOS 26.0, *) {
            safeAreaBar(edge: .top, spacing: 0, content: bar)
        } else {
            safeAreaInset(edge: .top, spacing: 0) { bar().background(.bar) }
        }
    }

    /// A round glass backing for an icon button that floats over content.
    @ViewBuilder
    func glassCircle() -> some View {
        if #available(macOS 26.0, *) {
            modifier(ThemedGlass(glass: .regular.interactive(), shape: .circle))
        } else {
            background(.regularMaterial, in: .circle)
        }
    }

    /// A pressable glass card, for tiles that act as buttons.
    @ViewBuilder
    func glassCard(radius: CGFloat) -> some View {
        if #available(macOS 26.0, *) {
            modifier(ThemedGlass(glass: .regular.interactive(), shape: .rect(cornerRadius: radius, style: .continuous)))
        } else {
            background(.quaternary.opacity(0.6), in: .rect(cornerRadius: radius, style: .continuous))
        }
    }
}

/// A split toolbar gives each column its own title bar material. Keep the page wash
/// visible through it and let the scroll view supply the soft edge.
private struct PageToolbar: ViewModifier {
    @State private var scrolled = false

    @ViewBuilder
    func body(content: Content) -> some View {
        if #available(macOS 26.0, *) {
            content
                .safeAreaBar(edge: .top, spacing: 0) {
                    if scrolled {
                        // SwiftUI needs content in the bar to form a scroll edge. The window
                        // toolbar already reserves its height.
                        Text(verbatim: " ").frame(height: 0).accessibilityHidden(true)
                    }
                }
                .onScrollGeometryChange(for: Bool.self) { geometry in
                    geometry.contentOffset.y + geometry.contentInsets.top > 0
                } action: { _, value in scrolled = value }
                .toolbarBackground(.clear, for: .windowToolbar)
        } else {
            content
        }
    }
}

private struct PlayerBarSpacing: ViewModifier {
    let top: Bool
    @AppStorage("bar.size") private var size = BarSize.normal

    @ViewBuilder func body(content: Content) -> some View {
        let inset = PlayerBar.clearance + PlayerBar.height * (size.scale - 1)
        if #available(macOS 26.0, *) {
            content.scrollEdgeEffectStyle(.soft, for: top ? .top : .bottom)
                .safeAreaBar(edge: top ? .top : .bottom, spacing: 0) {
                    Color.clear.frame(height: inset).allowsHitTesting(false).accessibilityHidden(true)
                }
        } else {
            content.contentMargins(top ? .top : .bottom, inset, for: .scrollContent)
        }
    }
}
