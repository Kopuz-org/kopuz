import AppKit
import KopuzProto
import QuartzCore
import SwiftUI

/// A floating glass capsule across the detail column: the playing song on the left, transport
/// over the seek bar in the middle, the panes and volume on the right. It steps down cleanly
/// across width breakpoints rather than running multi-branch speculative layout passes.
struct PlayerBar: View {
    static let height: CGFloat = 64
    static let bottomInset: CGFloat = 12
    /// How much room scrolling content leaves under itself so its last rows clear the bar.
    static let clearance: CGFloat = height + bottomInset + 14
    /// The cover's gap to the capsule above and below it.
    fileprivate static let coverInset: CGFloat = 10
    /// The square cover sits a little further in than `coverInset`, clear of the round end.
    fileprivate static let leadingInset: CGFloat = 13
    /// Keeps the volume slider's end out of the capsule's round end.
    fileprivate static let trailingInset: CGFloat = 22
    /// Trailing inset when no volume slider sits against the capsule endcap.
    fileprivate static let compactTrailingInset: CGFloat = 14

    private var daemon: Daemon { .shared }
    @State private var width: CGFloat = 900

    var body: some View {
        layout(density(for: width), availableWidth: width)
            .frame(height: Self.height)
            .glassCapsule()
            .padding(.horizontal, 16)
            .padding(.bottom, Self.bottomInset)
            // Take the width offered rather than the content's ideal width, so the bar never holds
            // the detail column open past the window.
            .frame(minWidth: 0, maxWidth: .infinity)
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
            .disabled(!daemon.connected)
    }

    fileprivate enum Density: Equatable {
        case full, noSlider, essential, compact
    }

    private func density(for available: CGFloat) -> Density {
        if available >= 800 { return .full }
        if available >= 640 { return .noSlider }
        if available >= 500 { return .essential }
        return .compact
    }

    private func layout(_ density: Density, availableWidth: CGFloat) -> some View {
        let compact = density == .compact
        let fullTransport = density == .full || density == .noSlider
        let hasSlider = density == .full
        return BarZones(spacing: compact ? 10 : 16, mirrorTrailing: density == .full) {
            BarNowPlaying()
                .frame(minWidth: 44, idealWidth: compact ? 164 : 190, maxWidth: .infinity, alignment: .leading)
            BarRows {
                Transport(modes: fullTransport, size: .bar)
            } lower: {
                SeekRow(times: fullTransport)
            }
            .frame(
                minWidth: fullTransport ? 236 : compact ? 104 : 148,
                idealWidth: fullTransport ? 300 : compact ? 140 : 200,
                maxWidth: BarZones.centreMax
            )
            Extras(slider: hasSlider, volume: !compact, namedOutput: availableWidth >= 940)
                .frame(minWidth: 0, maxWidth: .infinity, alignment: .trailing)
        }
        .padding(.leading, Self.leadingInset)
        .padding(.trailing, hasSlider ? Self.trailingInset : Self.compactTrailingInset)
    }
}

/// The bar's grid: an upper row for the title and transport buttons over a lower row for the
/// artist and scrubbers, shared across zones so their baselines align. Padded so the midpoint
/// between the two rows' centres lands on the capsule's centre line.
private struct BarRows<Upper: View, Lower: View>: View {
    private static var upperHeight: CGFloat { 30 }
    private static var lowerHeight: CGFloat { 18 }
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

/// Keeps the transport centred between the track metadata and trailing extras when room permits,
/// falling back cleanly when narrow without squashing the cover's metadata into a sliver.
private struct BarZones: Layout {
    static let centreMax: CGFloat = 520
    var spacing: CGFloat
    var mirrorTrailing: Bool

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let ideal = subviews.map { $0.sizeThatFits(.unspecified) }
        let height = ideal.map(\.height).max() ?? 0
        guard ideal.count == 3 else { return CGSize(width: proposal.width ?? 0, height: height) }
        let side = mirrorTrailing ? max(ideal[0].width, min(ideal[2].width, 200)) : ideal[0].width
        let minimum = side + ideal[2].width + ideal[1].width + spacing * 2
        let width = proposal.width.flatMap { $0.isFinite ? $0 : nil } ?? minimum
        return CGSize(width: width, height: proposal.height ?? height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        guard subviews.count == 3 else { return }
        let gaps = spacing * 2
        let usable = max(0, bounds.width - gaps)

        let leadingMin = subviews[0].sizeThatFits(.zero).width
        let leadingIdeal = subviews[0].sizeThatFits(.unspecified).width
        let centreMin = subviews[1].sizeThatFits(.zero).width
        let centreIdeal = subviews[1].sizeThatFits(.unspecified).width
        let trailingNeed = subviews[2].sizeThatFits(.unspecified).width

        let maxTrailing = max(0, usable - centreMin - leadingMin)
        var trailing = min(trailingNeed, maxTrailing)
        let leading: CGFloat
        let centre: CGFloat

        let targetSide = max(leadingIdeal, trailing, bounds.width * 0.25, (usable - Self.centreMax) / 2)
        let symmetricCentre = usable - targetSide * 2
        if mirrorTrailing && symmetricCentre >= centreIdeal {
            leading = targetSide
            trailing = targetSide
            centre = symmetricCentre
        } else {
            let remaining = max(0, usable - trailing)
            if remaining >= leadingIdeal + centreIdeal {
                let extra = remaining - leadingIdeal - centreIdeal
                let centreGrow = min(extra / 2, max(0, Self.centreMax - centreIdeal))
                centre = centreIdeal + centreGrow
                leading = remaining - centre
            } else if remaining >= leadingIdeal + centreMin {
                leading = leadingIdeal
                centre = remaining - leading
            } else {
                centre = min(centreMin, remaining)
                leading = max(0, remaining - centre)
            }
        }

        let height = bounds.height
        subviews[0].place(at: CGPoint(x: bounds.minX, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(width: leading, height: height))
        subviews[1].place(at: CGPoint(x: bounds.minX + leading + spacing, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(width: centre, height: height))
        subviews[2].place(at: CGPoint(x: bounds.maxX, y: bounds.midY), anchor: .trailing, proposal: ProposedViewSize(width: trailing, height: height))
    }
}

/// The cover, then the title and its favorite button over the artist. The narrowest bar drops the
/// button to keep the title readable; the context menu and Now Playing still offer it.
private struct BarNowPlaying: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var availableWidth: CGFloat = 180

    var body: some View {
        let track = daemon.track
        let showText = availableWidth >= 120
        HStack(spacing: 10) {
            BarCover(track: track)
            if showText {
                if let track {
                    let hasArtist = track.credits.contains(where: { !$0.key.isEmpty })
                    BarRows(alignment: .leading) {
                        HStack(spacing: 4) {
                            if track.albumID.isEmpty {
                                Text(track.title)
                                    .font(.system(size: 13, weight: .semibold))
                                    .foregroundStyle(.primary)
                                    .lineLimit(1)
                                    .truncationMode(.tail)
                                    .help(track.title)
                            } else {
                                Button(track.title) { shell.openAlbum(of: track) }
                                    .buttonStyle(.plain)
                                    .font(.system(size: 13, weight: .semibold))
                                    .foregroundStyle(.primary)
                                    .lineLimit(1)
                                    .truncationMode(.tail)
                                    .help(track.title)
                            }
                            if availableWidth >= 180 {
                                FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key))
                                    .font(.system(size: 12, weight: .medium))
                                    .fixedSize()
                            }
                        }
                    } lower: {
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            if hasArtist {
                                Button(track.artist) { shell.openArtist(of: track) }
                                    .buttonStyle(.plain)
                                    .font(.system(size: 12))
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                                    .truncationMode(.tail)
                                    .layoutPriority(1)
                                    .help("Go to Artist")
                            } else {
                                Text(track.artist)
                                    .font(.system(size: 12))
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                                    .truncationMode(.tail)
                                    .layoutPriority(1)
                            }
                            if let external = daemon.external {
                                Label(external.hasDevice ? external.device : external.kind, systemImage: "hifispeaker")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                                    .truncationMode(.tail)
                            } else if availableWidth >= 210, let from = shell.playingFrom, from.name != track.artist {
                                Button("\u{00B7} \(from.name)") { shell.open(from.route) }
                                    .buttonStyle(.plain)
                                    .font(.system(size: 12))
                                    .foregroundStyle(.secondary.opacity(0.85))
                                    .lineLimit(1)
                                    .truncationMode(.tail)
                                    .help("\(fluent("playing_from")) \(from.name)")
                            }
                        }
                    }
                } else {
                    Text("Not Playing")
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: 0)
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { availableWidth = $0 }
        .contentShape(.rect)
        .contextMenu {
            if let track { TrackMenu(track: track, play: nil) }
            Divider()
            PlaybackOptions(showIntegrations: false)
        }
    }
}

/// The playing song's cover, which opens Now Playing: under the pointer it dims and shows the
/// expand glyph, as Music's does.
private struct BarCover: View {
    let track: Track?
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    var body: some View {
        let open = track != nil
        let size = PlayerBar.height - PlayerBar.coverInset * 2
        let artwork = track?.hasArtwork == true ? track?.artwork : nil
        Button {
            if open { Shell.shared.fullPlayer = true }
        } label: {
            Artwork(ref: artwork, size: size)
                .cover(size, radius: 8)
                .overlay {
                    if open && hovering {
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
        .disabled(!open)
        .onHover { hovering = $0 }
        .pictureMenu(artwork, name: track.map { "\($0.artist) - \($0.title)" } ?? "") {
            if let track { TrackMenu(track: track, play: nil) }
        }
        .animation(reduceMotion ? nil : .easeOut(duration: 0.12), value: hovering)
        .help(open ? "Open Full Player" : "Not Playing")
        .accessibilityLabel(open ? "Open full player" : "Not playing")
    }
}

/// Isolated elapsed or remaining playhead clock: ticks at 0.5s inside its own `NSHostingView`
/// without capturing `@Environment(\.self)` or laying out the parent window.
struct IsolatedPlayheadClock: View {
    enum Mode: Equatable {
        case elapsed
        case elapsedAndRemaining
    }

    let mode: Mode
    let scrub: Double?
    let inView: Bool
    let fontSize: CGFloat
    let weight: Font.Weight
    let color: Color
    let visible: Bool

    var body: some View {
        Color.clear.overlay {
            IsolatedHost {
                PlayheadClockBody(
                    mode: mode,
                    scrub: scrub,
                    inView: inView,
                    fontSize: fontSize,
                    weight: weight,
                    color: color,
                    visible: visible
                )
            }
        }
    }
}

private struct PlayheadClockBody: View {
    private var daemon: Daemon { .shared }
    let mode: IsolatedPlayheadClock.Mode
    let scrub: Double?
    let inView: Bool
    let fontSize: CGFloat
    let weight: Font.Weight
    let color: Color
    let visible: Bool

    var body: some View {
        let duration = daemon.duration
        TimelineView(.playhead(every: 0.5, paused: scrub != nil || !daemon.advancing || !inView)) { _ in
            let position = scrub ?? daemon.position()
            Group {
                switch mode {
                case .elapsed:
                    Text(Duration.seconds(position).clock)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                case .elapsedAndRemaining:
                    HStack {
                        Text(Duration.seconds(position).clock)
                        Spacer()
                        Text("-" + Duration.seconds(max(0, duration - position)).clock)
                    }
                }
            }
            .font(.system(size: fontSize, weight: weight).monospacedDigit())
            .foregroundStyle(color)
            .lineLimit(1)
            .opacity(visible ? 1 : 0)
        }
    }
}

/// The elapsed time (isolated), Core Animation seek bar with sliding thumb, and static duration.
private struct SeekRow: View {
    private var daemon: Daemon { .shared }
    let times: Bool
    @State private var scrub: Double?
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let duration = daemon.duration
        let playing = daemon.track != nil
        let position = scrub ?? daemon.position()
        let rate = scrub == nil && daemon.advancing && duration > 0 ? daemon.speed / duration : 0
        let timeWidth: CGFloat = duration >= 3600 ? 48 : 36
        HStack(spacing: 8) {
            if times {
                IsolatedPlayheadClock(
                    mode: .elapsed,
                    scrub: scrub,
                    inView: Shell.shared.barInView,
                    fontSize: 11,
                    weight: .regular,
                    color: scheme == .dark ? Color.white.opacity(0.6) : Color.black.opacity(0.55),
                    visible: playing
                )
                .frame(width: timeWidth, height: 16)
            }
            Scrubber(
                label: "Position",
                value: duration > 0 ? position / duration : 0,
                rate: rate,
                thumb: true,
                playhead: duration > 0 ? { daemon.spokenPlayhead(scrub: scrub) } : nil,
                change: { scrub = $0 * duration },
                commit: {
                    daemon.seek(to: $0 * duration)
                    scrub = nil
                },
                cancel: { scrub = nil },
                step: { delta in
                    guard duration > 0 else { return }
                    daemon.seek(to: min(max(0, daemon.position() + delta * 10), duration))
                }
            )
            .frame(height: 18)
            .disabled(duration <= 0 || daemon.track?.seekable == false)
            if times {
                Text(duration > 0 ? Duration.seconds(duration).clock : "")
                    .font(.system(size: 11).monospacedDigit())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .frame(width: timeWidth, alignment: .leading)
                    .opacity(playing ? 1 : 0)
            }
        }
        .onChange(of: daemon.track?.key) { scrub = nil }
    }
}

struct SeekLine: View {
    private var daemon: Daemon { .shared }
    @Binding var scrub: Double?

    var body: some View {
        let duration = daemon.duration
        let position = scrub ?? daemon.position()
        Scrubber(
            label: "Position",
            value: duration > 0 ? position / duration : 0,
            rate: scrub == nil && daemon.advancing && duration > 0 ? daemon.speed / duration : 0,
            thickness: 3,
            expanded: true,
            playhead: duration > 0 ? { daemon.spokenPlayhead(scrub: scrub) } : nil,
            change: { scrub = $0 * duration },
            commit: {
                daemon.seek(to: $0 * duration)
                scrub = nil
            },
            cancel: { scrub = nil },
            step: { delta in
                guard duration > 0 else { return }
                daemon.seek(to: min(max(0, daemon.position() + delta * 10), duration))
            }
        )
        .disabled(duration <= 0 || daemon.track?.seekable == false)
        .onChange(of: daemon.track?.key) { scrub = nil }
    }
}

/// Unified playback transport controls shared across PlayerBar, MiniPlayer, and NowPlaying.
struct Transport: View {
    enum Size { case bar, compact, large }

    private var daemon: Daemon { .shared }
    let modes: Bool
    var size: Size = .bar

    private var tone: CircleGlyphButtonStyle.Tone { size == .large ? .dark : .bar }
    private var modeLit: CircleGlyphButtonStyle.Lit { size == .large ? .strong : .accent }

    var body: some View {
        HStack(spacing: size == .large ? 0 : size == .compact ? 4 : 6) {
            if modes {
                Button("Shuffle", systemImage: "shuffle") { daemon.toggleShuffle() }
                    .buttonStyle(CircleGlyphButtonStyle(
                        size: size == .large ? 34 : 28,
                        tone: tone,
                        lit: daemon.shuffle ? modeLit : nil
                    ))
                    .font(.system(size: size == .large ? 14 : 12, weight: .semibold))
                    .accessibilityValue(daemon.shuffle ? "On" : "Off")
                    .help(daemon.shuffle ? "Turn Shuffle Off" : "Turn Shuffle On")
                    .padding(.trailing, size == .large ? 0 : 2)
                if size == .large { Spacer(minLength: 4) }
            }
            Button("Previous", systemImage: "backward.fill") { daemon.previous() }
                .buttonStyle(CircleGlyphButtonStyle(
                    size: size == .large ? 52 : size == .compact ? 28 : 30,
                    tone: tone,
                    primary: true
                ))
                .font(.system(size: size == .large ? 24 : size == .compact ? 13 : 14))
                .help("Previous")
            if size == .large { Spacer(minLength: 4) }
            Button(daemon.playing ? "Pause" : "Play", systemImage: daemon.playing ? "pause.fill" : "play.fill") {
                daemon.toggle()
            }
            .buttonStyle(CircleGlyphButtonStyle(
                size: size == .large ? 64 : size == .compact ? 30 : 32,
                tone: tone,
                primary: true,
                filled: size != .large
            ))
            .font(.system(size: size == .large ? 36 : size == .compact ? 16 : 17))
            .contentTransition(.symbolEffect(.replace))
            .help(daemon.playing ? "Pause" : "Play")
            if size == .large { Spacer(minLength: 4) }
            Button("Next", systemImage: "forward.fill") { daemon.next() }
                .buttonStyle(CircleGlyphButtonStyle(
                    size: size == .large ? 52 : size == .compact ? 28 : 30,
                    tone: tone,
                    primary: true
                ))
                .font(.system(size: size == .large ? 24 : size == .compact ? 13 : 14))
                .help("Next")
            if modes {
                if size == .large { Spacer(minLength: 4) }
                Button("Repeat", systemImage: daemon.loop == .track ? "repeat.1" : "repeat") { daemon.cycleLoop() }
                    .buttonStyle(CircleGlyphButtonStyle(
                        size: size == .large ? 34 : 28,
                        tone: tone,
                        lit: daemon.loop == .queue || daemon.loop == .track ? modeLit : nil
                    ))
                    .font(.system(size: size == .large ? 14 : 12, weight: .semibold))
                    .contentTransition(.symbolEffect(.replace))
                    .accessibilityValue(daemon.loop == .track ? "One Song" : daemon.loop == .queue ? "All Songs" : "Off")
                    .help(loopHelp)
                    .padding(.leading, size == .large ? 0 : 2)
            }
        }
        .labelStyle(.iconOnly)
        .disabled(daemon.track == nil)
    }

    private var loopHelp: String {
        switch daemon.loop {
        case .track: String(localized: "Repeat: One Song")
        case .queue: String(localized: "Repeat: All Songs")
        default: String(localized: "Repeat: Off")
        }
    }
}

private struct Extras: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    private var hub: Hub { .shared }
    let slider: Bool
    var volume = true
    var namedOutput = true

    var body: some View {
        BarRows(alignment: .trailing) {
            HStack(spacing: 4) {
                ActivePlaybackBadge(inPlayer: false)
                if volume {
                    AudioOutputMenu(height: 28, named: namedOutput)
                }
                if hub.room != nil {
                    paneButton(.jam)
                }
                paneButton(.lyrics)
                paneButton(.queue)
                if volume {
                    Button(daemon.muted ? "Unmute" : "Mute", systemImage: volumeSymbol) { daemon.toggleMute() }
                        .buttonStyle(CircleGlyphButtonStyle(size: 28))
                        .contentTransition(.symbolEffect(.replace))
                        .help(daemon.muted ? "Unmute" : "Mute")
                }
            }
            .fixedSize(horizontal: true, vertical: false)
        } lower: {
            if slider {
                Scrubber(
                    label: "Volume",
                    value: Double(daemon.muted ? 0 : daemon.volume),
                    thumb: true,
                    accessibilityValueText: daemon.muted ? "Muted" : "\(Int((Double(daemon.volume) * 100).rounded()))%",
                    change: { daemon.setVolume(Float($0)) },
                    commit: { daemon.setVolume(Float($0)) },
                    step: { delta in
                        daemon.setVolume(Float(min(max(Double(daemon.muted ? 0 : daemon.volume) + delta * 0.05, 0), 1)))
                    }
                )
                .frame(width: 124, height: 18)
            }
        }
        .labelStyle(.iconOnly)
        .font(.system(size: 12, weight: .medium))
    }

    private func paneButton(_ pane: Pane) -> some View {
        let active = shell.inspector && shell.pane == pane
        return Button(pane.title, systemImage: pane.symbol) { shell.show(pane) }
            .buttonStyle(CircleGlyphButtonStyle(size: 28, lit: active ? .accent : nil))
            .accessibilityAddTraits(active ? .isSelected : [])
            .help(pane.title)
    }

    /// The same glyph width at every level, so the buttons beside it do not shift.
    private var volumeSymbol: String {
        daemon.muted || daemon.volume == 0 ? "speaker.slash.fill" : "speaker.wave.3.fill"
    }
}

/// Unified circular glyph button style used across PlayerBar, MiniPlayer, and NowPlaying,
/// honoring both Reduce Animations and macOS Accessibility Reduce Motion.
struct CircleGlyphButtonStyle: ButtonStyle {
    enum Tone { case bar, dark, onGlass }
    enum Lit { case accent, soft, strong }

    var size: CGFloat
    var tone: Tone = .bar
    var lit: Lit?
    var primary = false
    var filled = false
    @State private var hovering = false
    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    func makeBody(configuration: Configuration) -> some View {
        let motion: Animation? = Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
            ? nil : .snappy(duration: 0.15)
        configuration.label
            .labelStyle(.iconOnly)
            .foregroundStyle(foreground)
            .frame(width: size, height: size)
            .background {
                background(pressed: configuration.isPressed)
            }
            .contentShape(.circle)
            .scaleEffect(configuration.isPressed && motion != nil ? 0.9 : 1)
            .opacity(enabled ? 1 : 0.35)
            .onHover { hovering = $0 }
            .animation(motion, value: configuration.isPressed)
            .animation(motion, value: hovering)
            .animation(motion, value: lit != nil)
    }

    private var foreground: AnyShapeStyle {
        switch tone {
        case .bar:
            if lit == .accent { return AnyShapeStyle(.tint) }
            return primary || hovering ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary)
        case .dark:
            return lit == .strong ? AnyShapeStyle(Color.black.opacity(0.82)) : AnyShapeStyle(Color.white)
        case .onGlass:
            return AnyShapeStyle(.primary)
        }
    }

    @ViewBuilder
    private func background(pressed: Bool) -> some View {
        switch tone {
        case .bar:
            if filled {
                Circle().fill(.quaternary)
            } else if lit == .accent {
                Circle().fill(.tint.opacity(0.14))
            }
            Circle().fill(Color.primary.opacity(pressed ? 0.2 : hovering && enabled ? 0.1 : 0))
        case .dark:
            Circle().fill(Color.white.opacity(darkFill(pressed: pressed)))
        case .onGlass:
            Circle().fill(Color.primary.opacity(darkFill(pressed: pressed)))
        }
    }

    private func darkFill(pressed: Bool) -> Double {
        switch lit {
        case .strong: pressed ? 0.75 : 0.92
        case .soft, .accent: pressed ? 0.3 : 0.22
        case nil: pressed ? 0.2 : hovering && enabled ? 0.12 : 0
        }
    }
}

/// Core Animation track and optional round thumb that advance smoothly at `rate` with zero
/// SwiftUI layout redraws, resuming from elapsed wall time when resized.
private struct PlayheadTrack: NSViewRepresentable {
    let value: Double
    let rate: Double
    let opacity: Double
    let dark: Bool
    let thickness: CGFloat
    let thumbDiameter: CGFloat?
    let accent: Color?

    func makeNSView(context: Context) -> TrackView { TrackView() }

    func updateNSView(_ view: TrackView, context: Context) {
        let resolvedFill: CGColor = accent
            .flatMap { NSColor($0).usingColorSpace(.sRGB)?.withAlphaComponent(opacity).cgColor }
            ?? CGColor(gray: dark ? 1 : 0, alpha: opacity)
        let resolvedTrack = CGColor(gray: dark ? 1 : 0, alpha: 0.2)
        view.update(
            value: value,
            rate: rate,
            fillColor: resolvedFill,
            trackColor: resolvedTrack,
            thickness: thickness,
            thumbDiameter: thumbDiameter
        )
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: TrackView, context: Context) -> CGSize? {
        CGSize(width: proposal.width ?? 0, height: proposal.height ?? 0)
    }

    final class TrackView: NSView {
        private let trackMask = CALayer()
        private let fill = CALayer()
        private let thumb = CALayer()
        private var baseValue = 0.0
        private var rate = 0.0
        private var startedAt: CFTimeInterval = 0
        private var initialized = false
        private var thickness: CGFloat = 4
        private var thumbDiameter: CGFloat?

        override init(frame: NSRect) {
            super.init(frame: frame)
            wantsLayer = true
            layer?.masksToBounds = false
            trackMask.masksToBounds = true
            fill.anchorPoint = .zero
            trackMask.addSublayer(fill)
            layer?.addSublayer(trackMask)

            thumb.backgroundColor = CGColor(gray: 1, alpha: 1)
            thumb.borderColor = CGColor(gray: 0, alpha: 0.16)
            thumb.borderWidth = 0.5
            thumb.shadowColor = CGColor(gray: 0, alpha: 1)
            thumb.shadowOpacity = 0.28
            thumb.shadowRadius = 2
            thumb.shadowOffset = CGSize(width: 0, height: -0.5)
            thumb.isHidden = true
            layer?.addSublayer(thumb)
        }

        required init?(coder: NSCoder) { nil }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func layout() {
            super.layout()
            restart(from: currentFraction())
        }

        func update(
            value: Double,
            rate: Double,
            fillColor: CGColor,
            trackColor: CGColor,
            thickness: CGFloat,
            thumbDiameter: CGFloat?
        ) {
            let clamped = min(max(value, 0), 1)
            let motionChanged = !initialized
                || abs(clamped - baseValue) > 1e-6
                || abs(rate - self.rate) > 1e-9
            let geometryChanged = abs(self.thickness - thickness) > 0.01 || self.thumbDiameter != thumbDiameter
            self.thickness = thickness
            self.thumbDiameter = thumbDiameter

            CATransaction.begin()
            CATransaction.setDisableActions(true)
            trackMask.backgroundColor = trackColor
            fill.backgroundColor = fillColor
            CATransaction.commit()

            if motionChanged {
                initialized = true
                baseValue = clamped
                self.rate = rate
                startedAt = CACurrentMediaTime()
                restart(from: clamped)
            } else if geometryChanged {
                restart(from: currentFraction())
            }
        }

        private func currentFraction(at now: CFTimeInterval = CACurrentMediaTime()) -> Double {
            guard initialized else { return 0 }
            let elapsed = rate > 0 ? max(0, now - startedAt) : 0
            return min(max(baseValue + elapsed * rate, 0), 1)
        }

        private func restart(from start: Double) {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            let size = bounds.size
            let clamped = min(max(start, 0), 1)
            let trackY = (size.height - thickness) / 2
            trackMask.frame = CGRect(x: 0, y: trackY, width: size.width, height: thickness)
            trackMask.cornerRadius = thickness / 2

            fill.cornerRadius = thickness / 2
            fill.bounds = CGRect(origin: .zero, size: CGSize(width: size.width, height: thickness))
            fill.position = CGPoint(x: -size.width * (1 - clamped), y: 0)
            fill.removeAnimation(forKey: "advance")

            if let diameter = thumbDiameter {
                thumb.isHidden = false
                thumb.bounds = CGRect(origin: .zero, size: CGSize(width: diameter, height: diameter))
                thumb.cornerRadius = diameter / 2
                thumb.position = CGPoint(x: size.width * clamped, y: size.height / 2)
                thumb.removeAnimation(forKey: "advance")
            } else {
                thumb.isHidden = true
                thumb.removeAnimation(forKey: "advance")
            }

            if rate > 0, clamped < 1, size.width > 0 {
                let duration = (1 - clamped) / rate
                let advanceFill = CABasicAnimation(keyPath: "position.x")
                advanceFill.fromValue = -size.width * (1 - clamped)
                advanceFill.toValue = 0
                advanceFill.duration = duration
                advanceFill.fillMode = .forwards
                advanceFill.isRemovedOnCompletion = false
                fill.add(advanceFill, forKey: "advance")

                if thumbDiameter != nil {
                    let advanceThumb = CABasicAnimation(keyPath: "position.x")
                    advanceThumb.fromValue = size.width * clamped
                    advanceThumb.toValue = size.width
                    advanceThumb.duration = duration
                    advanceThumb.fillMode = .forwards
                    advanceThumb.isRemovedOnCompletion = false
                    thumb.add(advanceThumb, forKey: "advance")
                }
            }
            CATransaction.commit()
        }
    }
}

/// A thin track that thickens under the pointer, the way Music draws its scrubbers. Advances both
/// fill and optional thumb in Core Animation when `rate != nil`, cleans up cancelled drags via
/// `@GestureState`, supports keyboard arrows, and exposes formatted VoiceOver values.
struct Scrubber: View {
    let label: LocalizedStringKey
    let value: Double
    /// For a playhead: fractions of the bar per second. Nil renders a static scrubber (volume).
    var rate: Double?
    /// The track's resting height; it grows under the pointer.
    var thickness: CGFloat = 4
    /// Thicken as if hovered, for a compact scrubber whose area counts as active.
    var expanded = false
    /// Show a round knob at `value` (animated in Core Animation when `rate != nil`).
    var thumb = false
    var accessibilityValueText: String?
    /// Where a playhead is now, for VoiceOver: Core Animation moves the fill without redrawing this
    /// view, so `value` is as old as the last redraw.
    var playhead: (() -> (value: Double, text: String))?
    var change: (Double) -> Void
    var commit: (Double) -> Void
    var cancel: (() -> Void)?
    var step: ((Double) -> Void)?

    @State private var hovering = false
    @GestureState private var isDragging = false
    @State private var committed = false
    @Environment(\.artworkAccent) private var accent
    @Environment(\.isEnabled) private var enabled
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    var body: some View {
        let inset: CGFloat = thumb ? 6 : 0
        GeometryReader { proxy in
            let width = max(proxy.size.width - inset * 2, 1)
            let active = (hovering || isDragging || expanded) && enabled
            let trackHeight = active ? (thickness * 1.6).rounded() : thickness
            let thumbSize: CGFloat? = thumb && enabled ? (active ? 12 : 10) : nil
            let clamped = min(max(value, 0), 1)
            let fillColor = accent ?? (scheme == .dark ? Color.white : Color.primary)

            Group {
                if let rate {
                    PlayheadTrack(
                        value: clamped,
                        rate: rate,
                        opacity: active ? 0.95 : 0.75,
                        dark: scheme == .dark,
                        thickness: trackHeight,
                        thumbDiameter: thumbSize,
                        accent: accent
                    )
                } else {
                    ZStack(alignment: .leading) {
                        Capsule().fill(.primary.opacity(0.2))
                        Rectangle()
                            .fill(fillColor.opacity(active ? 0.95 : 0.75))
                            .frame(width: width * clamped)
                    }
                    .frame(height: trackHeight)
                    .clipShape(.capsule)
                    .overlay(alignment: .leading) {
                        if let diameter = thumbSize {
                            Circle()
                                .fill(.white)
                                .overlay {
                                    Circle().strokeBorder(.black.opacity(0.16), lineWidth: 0.5)
                                }
                                .shadow(color: .black.opacity(0.28), radius: 2, y: 0.5)
                                .frame(width: diameter, height: diameter)
                                .offset(x: width * clamped - diameter / 2)
                                .allowsHitTesting(false)
                        }
                    }
                }
            }
            .opacity(enabled ? 1 : 0.45)
            .padding(.horizontal, inset)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(.rect)
            .gesture(
                DragGesture(minimumDistance: 0)
                    .updating($isDragging) { _, state, _ in state = true }
                    .onChanged { drag in
                        committed = false
                        change(min(max((drag.location.x - inset) / width, 0), 1))
                    }
                    .onEnded { drag in
                        committed = true
                        commit(min(max((drag.location.x - inset) / width, 0), 1))
                    }
            )
            .onHover { hovering = $0 }
            .animation(reduceMotion ? nil : .snappy(duration: 0.15), value: active)
        }
        .frame(minHeight: 16, idealHeight: 18)
        .focusable()
        .onKeyPress(.leftArrow) {
            if let step { step(-1); return .handled }
            commit(max(0, value - 0.05))
            return .handled
        }
        .onKeyPress(.rightArrow) {
            if let step { step(1); return .handled }
            commit(min(1, value + 0.05))
            return .handled
        }
        .onChange(of: isDragging) { was, now in
            if was && !now && !committed { cancel?() }
            if !now { committed = false }
        }
        .onChange(of: enabled) { _, isEnabled in
            if !isEnabled { cancel?() }
        }
        .onDisappear { cancel?() }
        .accessibilityRepresentation {
            TimelineView(.playhead(every: 1, paused: playhead == nil || (rate ?? 0) == 0)) { _ in
                let live = playhead?()
                let value = min(max(live?.value ?? value, 0), 1)
                Slider(value: Binding(get: { value }, set: { commit($0) }), in: 0...1) {
                    Text(label)
                }
                .accessibilityValue(Text(verbatim: live?.text ?? accessibilityValueText ?? "\(Int((value * 100).rounded()))%"))
            }
        }
    }
}

extension View {
    /// Floats the `PlayerBar` over the page with room under its content to clear it, and applies
    /// the page's subtle artwork wash and clear toolbar without custom-path masks.
    func withPlayerBar() -> some View {
        playerBarClearance()
            .overlay(alignment: .bottom) { PlayerBar() }
            .modifier(PageToolbar())
            .background { ArtworkBackground().ignoresSafeArea(.container, edges: .top) }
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

    /// Lightweight bottom clearance under scrolling and non-scrolling pages without stacking a
    /// full-width soft scroll-edge blur mask beneath the floating glass `PlayerBar`.
    @ViewBuilder
    fileprivate func playerBarClearance() -> some View {
        safeAreaInset(edge: .bottom, spacing: 0) {
            Color.clear
                .frame(height: PlayerBar.clearance)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
    }

    /// Liquid Glass where the system has it, a material panel before that.
    @ViewBuilder
    func glassPanel(radius: CGFloat) -> some View {
        if #available(macOS 26.0, *) {
            modifier(ThemedGlass(shape: .rect(cornerRadius: radius, style: .continuous)))
        } else {
            background(.bar, in: .rect(cornerRadius: radius, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: radius, style: .continuous)
                        .strokeBorder(.primary.opacity(0.08), lineWidth: 0.5)
                }
                .shadow(color: .black.opacity(0.12), radius: 10, y: 3)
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
                .overlay { Circle().strokeBorder(.primary.opacity(0.1), lineWidth: 0.5) }
        }
    }
}

/// Lets the macOS 26 unified toolbar stay transparent at scroll top and preserve native
/// legibility over scrolled content in both Light and Dark modes without stacking an extra
/// `.safeAreaBar` live-blur pass.
private struct PageToolbar: ViewModifier {
    @ViewBuilder
    func body(content: Content) -> some View {
        if #available(macOS 26.0, *) {
            content
                .toolbarBackgroundVisibility(.automatic, for: .windowToolbar)
        } else {
            content
        }
    }
}
