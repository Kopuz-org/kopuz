import KopuzProto
import SwiftUI

/// A floating glass capsule with transport in the center and controls that fold as it narrows.
struct PlayerBar: View {
    nonisolated static let height: CGFloat = 64
    static let bottomInset: CGFloat = 12
    static var top: Bool { Preferences.shared.window.playerBarAtTop }
    static var clearance: CGFloat { height + bottomInset + 14 }
    @WindowSetting("bar.size") private var size = BarSize.normal
    @WindowSetting("bar.volume") private var volume = true
    @WindowSetting("bar.queue") private var queue = true
    @WindowSetting("bar.lyrics") private var lyrics = true

    private static let leadingInset: CGFloat = 13
    /// Keeps the volume slider's end out of the capsule's round end.
    private static let trailingInset: CGFloat = 24

    private var daemon: Daemon { .shared }

    @State private var density = Density.full

    var body: some View {
        let scale = size.scale
        let fold = fold()
        BarScale(scale: scale) {
            layout(density)
                .frame(height: Self.height)
                .glassCapsule()
                .scaleEffect(scale, anchor: .topLeading)
        }
        // Only a fold changes what the bar holds; a width change alone is a layout of the zones.
        .onGeometryChange(for: Density.self) { fold.density(width: $0.size.width / scale) } action: { density = $0 }
        .padding(.horizontal, 16)
        .padding(Self.top ? .top : .bottom, Self.bottomInset)
        // Take the width offered rather than the widest layout's, so the bar never holds the
        // detail column open past the window.
        .frame(minWidth: 0, maxWidth: .infinity)
        .disabled(!daemon.connected)
    }

    private static let gap: CGFloat = 16
    private static let sideMin: CGFloat = 180
    private static let transportWidth: CGFloat = 260
    private static let essentialWidth: CGFloat = 200
    fileprivate static let sliderWidth: CGFloat = 114

    private func fold() -> Fold {
        let showsOutput = daemon.output != nil || daemon.external != nil
        let wireless = daemon.external != nil || daemon.output?.kind.wireless == true
        // Every transport target has a fixed frame. Reserve the device label at its
        // maximum width when it can appear, so a long route name never overlaps the seek bar.
        let output: CGFloat = wireless ? 136 : showsOutput ? 30 : 0
        let buttons = [queue, lyrics, daemon.hasQuickControls].filter { $0 }.count
        return Fold(buttons: buttons, output: output, volume: volume)
    }

    struct Fold {
        let buttons: Int
        let output: CGFloat
        let volume: Bool

        func density(width: CGFloat) -> Density {
            PlayerBar.density(width: width, buttons: buttons, output: output, volume: volume)
        }
    }

    static func density(width: CGFloat, buttons: Int, output: CGFloat, volume: Bool) -> Density {
        let trailing: CGFloat = 28 + CGFloat(buttons) * 32 + (output > 0 ? output + 4 : 0)
        let padding = leadingInset + trailingInset + 2 * gap
        let full = 2 * max(sideMin, trailing + (volume ? sliderWidth + 4 : 0)) + transportWidth + padding
        if width >= full { return .full }
        let sides = 2 * max(sideMin, trailing + (volume ? 32 : 0))
        if width >= sides + transportWidth + padding { return .noSlider }
        if width >= sides + essentialWidth + padding { return .essential }
        return .compact
    }

    enum Density {
        case full, noSlider, essential, compact
    }

    private func layout(_ density: Density) -> some View {
        let compact = density == .compact
        let full = density == .full || density == .noSlider
        return BarZones(spacing: compact ? 10 : Self.gap) {
            NowPlaying(compact: compact)
                .frame(minWidth: compact ? 0 : Self.sideMin, idealWidth: compact ? 130 : Self.sideMin, maxWidth: .infinity, alignment: .leading)
            BarRows {
                Transport(modes: full)
            } lower: {
                SeekRow(times: full)
            }
            .frame(minWidth: full ? Self.transportWidth : compact ? 104 : Self.essentialWidth,
                   idealWidth: full ? Self.transportWidth : compact ? 150 : Self.essentialWidth, maxWidth: BarZones.centreMax)
            Extras(showVolume: volume, showQueue: queue, showLyrics: lyrics, slider: density == .full, compact: compact)
                .frame(minWidth: compact ? 0 : Self.sideMin, maxWidth: .infinity, alignment: .trailing)
        }
        .padding(.leading, Self.leadingInset)
        .padding(.trailing, Self.trailingInset)
    }
}

/// Align the title and artist with the transport buttons and seek slider. The pair is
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

/// Keep transport centered between equal sides while space allows.
private struct BarZones: Layout {
    static let centreMax: CGFloat = 520
    var spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width.flatMap { $0.isFinite ? $0 : nil } ?? 0
        return CGSize(width: width, height: PlayerBar.height)
    }

    // The bar sits in a bottom-aligned overlay. Without these, SwiftUI answers that alignment
    // query by placing every zone, so each page layout placed the bar twice.
    func explicitAlignment(of guide: HorizontalAlignment, in bounds: CGRect, proposal: ProposedViewSize,
                           subviews: Subviews, cache: inout ()) -> CGFloat? { nil }

    func explicitAlignment(of guide: VerticalAlignment, in bounds: CGRect, proposal: ProposedViewSize,
                           subviews: Subviews, cache: inout ()) -> CGFloat? { nil }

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
    let compact: Bool
    @WindowSetting("bar.favorite") private var favorite = true
    @WindowSetting("bar.quality") private var quality = false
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
                        if favorite && !compact {
                            FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key))
                                .buttonStyle(.plain)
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
                Text(fluent("mac_not_playing"))
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
        }
        .appAnimation(reduceMotion || Preferences.shared.window.reduceAnimations ? nil : .easeInOut(duration: 0.2), value: track?.key)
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
        if bitDepth > 0 { parts.append(fluent("mac_arg1_bit", ["v1": "\(bitDepth)"])) }
        if khz > 0 { parts.append(sampleRateText(khz)) }
        return parts.filter { !$0.isEmpty }.joined(separator: " · ")
    }
}

struct MovingTitle: View {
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
                hovering = over && !reduceMotion && Preferences.shared.window.motion == .full
                if !hovering { offset = 0 }
            }
    }
}

/// The playing song's cover, which opens Now Playing: under the pointer it dims and shows the
/// expand glyph, as Music's does.
private struct BarCover: View {
    @WindowSetting("bar.cover") private var cover = 44
    private var size: CGFloat { CGFloat(cover) }
    let track: Track?
    @State private var hovering = false
    @FocusState private var focused: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let open = track != nil
        let reveal = open && (hovering || focused)
        Button {
            Shell.shared.fullPlayer = true
        } label: {
            Artwork(ref: track?.hasArtwork == true ? track?.artwork : nil)
                .aspectRatio(1, contentMode: .fit)
                .frame(width: size, height: size)
                .overlay {
                    if reveal {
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
        }
        .buttonStyle(.plain)
        .disabled(!open)
        .focusable(open)
        .focused($focused)
        .onHover { hovering = $0 }
        .pictureMenu(track?.hasArtwork == true ? track?.artwork : nil, name: track.map { "\($0.artist) - \($0.title)" } ?? "") {
            if let track { TrackMenu(track: track, play: nil) }
        }
        .appAnimation(reduceMotion || Preferences.shared.window.reduceAnimations ? nil : .easeOut(duration: 0.12), value: reveal)
        .help(open ? fluent("mac_open_full_player") : fluent("mac_not_playing"))
        .accessibilityHidden(!open)
        .accessibilityLabel(Strings.label("mac_open_full_player", "Open full player"))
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
/// while playing and the bar is on screen.
private struct SeekRow: View {
    private var daemon: Daemon { .shared }
    let times: Bool
    @State private var scrub: Double?

    var body: some View {
        let duration = daemon.duration
        let playing = daemon.track != nil
        TimelineView(.playhead(every: 0.5, paused: scrub != nil || !daemon.playing || !Shell.shared.onScreen || (Shell.shared.fullPlayer && !Preferences.shared.window.fullscreenUsePlayerBar))) { _ in
            let position = scrub ?? daemon.position()
            HStack(spacing: 8) {
                if times {
                    Text(Duration.seconds(position).clock)
                        .frame(minWidth: 32, alignment: .trailing)
                        .opacity(playing ? 1 : 0)
                }
                Scrubber(duration: duration, position: position, scrub: $scrub)
                    .controlSize(.mini)
                    .frame(height: 14)
                if times {
                    PlaybackClock(duration: duration, position: position)
                        .frame(minWidth: 32, alignment: .leading)
                        .opacity(playing ? 1 : 0)
                }
            }
            .font(.system(size: 11).monospacedDigit())
            .foregroundStyle(.secondary)
            .lineLimit(1)
            .playbackDirection()
        }
    }
}

struct Transport: View {
    @WindowSetting("bar.shuffle") private var shuffle = true
    @WindowSetting("bar.repeat") private var loop = true
    private var daemon: Daemon { .shared }
    let modes: Bool

    var body: some View {
        HStack(spacing: 6) {
            if modes && shuffle {
                Button(fluent("shuffle"), systemImage: "shuffle") { daemon.toggleShuffle() }
                    .transportStyle(size: 28, lit: daemon.shuffle)
                    .font(.system(size: 12, weight: .semibold))
                    .accessibilityValue(daemon.shuffle ? fluent("mac_on") : fluent("mac_off"))
                    .help(Command.shuffle.tooltip)
                    .padding(.trailing, 2)
            }
            Button(fluent("mac_previous"), systemImage: "backward.fill") { daemon.previous() }
                .transportStyle(size: 30, primary: true)
                .font(.system(size: 14))
                .help(Command.previous.tooltip)
            Button(daemon.playing ? fluent("pause") : fluent("play"), systemImage: daemon.playing ? "pause.fill" : "play.fill") {
                daemon.toggle()
            }
            .transportStyle(size: 32, primary: true)
            .font(.system(size: 17))
            .contentTransition(.symbolEffect(.replace))
            .help(daemon.playing ? fluent("pause") : fluent("play"))
            Button(fluent("mac_next"), systemImage: "forward.fill") { daemon.next() }
                .transportStyle(size: 30, primary: true)
                .font(.system(size: 14))
                .help(Command.next.tooltip)
            if modes && loop {
                Button(fluent("mac_repeat"), systemImage: daemon.loop == .track ? "repeat.1" : "repeat") { daemon.cycleLoop() }
                    .transportStyle(size: 28, lit: daemon.loop == .queue || daemon.loop == .track)
                    .font(.system(size: 12, weight: .semibold))
                    .contentTransition(.symbolEffect(.replace))
                    .accessibilityValue(daemon.loop == .track ? fluent("mac_one_song") : daemon.loop == .queue ? fluent("mac_all_songs") : fluent("mac_off"))
                    .help(Command.loop.tooltip)
                    .padding(.leading, 2)
            }
        }
        .labelStyle(.iconOnly)
        .disabled(daemon.track == nil)
        .playbackDirection()
    }
}

extension View {
    /// Transport buttons and the timeline follow tape direction, which the HIG keeps left to right in right-to-left languages.
    func playbackDirection() -> some View {
        environment(\.layoutDirection, .leftToRight)
    }
}

private struct Extras: View {
    @Environment(\.openWindow) private var openWindow
    @State private var quick = false
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let showVolume: Bool
    let showQueue: Bool
    let showLyrics: Bool
    let slider: Bool
    let compact: Bool

    var body: some View {
        HStack(spacing: 4) {
            if !compact {
                AudioOutputMenu(named: true)
                if showLyrics { paneButton(.lyrics) }
                if showQueue { paneButton(.queue) }
                if daemon.hasQuickControls {
                    Button(fluent("mac_integration_controls"), systemImage: "slider.horizontal.3") { quick.toggle() }
                        .transportStyle(size: 28, lit: quick)
                        .popover(isPresented: $quick) {
                            PopoverContent {
                                VStack(alignment: .leading, spacing: 10) { IntegrationControls(quick: true) }
                            }
                            .padding(16)
                            .frame(width: 344)
                        }
                }
            }
            Menu(fluent("mac_more"), systemImage: "ellipsis") {
                if compact {
                    if showLyrics { paneButton(.lyrics) }
                    if showQueue { paneButton(.queue) }
                }
                Button(Strings.label("mini_player", "Mini Player"), systemImage: "pip") { openWindow(id: "mini") }
                if let track = daemon.track {
                    Divider()
                    TrackMenu(track: track, play: nil)
                }
                Divider()
                PlaybackOptions()
            }
            .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
            if showVolume {
                // Both stay built and the bar's width picks which one shows: swapping them in and
                // out made every resize that crossed the threshold, a sidebar closing among them,
                // build a slider in the frame that has to land the new layout.
                ZStack(alignment: .trailing) {
                    VolumeRow(showsMaximum: false)
                        .controlSize(.small)
                        .frame(width: slider ? PlayerBar.sliderWidth : 0)
                        .opacity(slider ? 1 : 0)
                        .disabled(!slider)
                        .accessibilityHidden(!slider)
                    VolumeButton(showsOutput: compact)
                        .frame(width: slider ? 0 : nil)
                        .opacity(slider ? 0 : 1)
                        .disabled(slider)
                        .accessibilityHidden(slider)
                }
            }
        }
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
            .transportStyle(size: 28, lit: selected)
            .accessibilityAddTraits(selected ? .isSelected : [])
            .help(pane == .queue ? Command.queue.tooltip : pane == .lyrics ? Command.lyrics.tooltip : fluent("plugins"))
    }
}

/// AppKit animates split columns by changing the detail's safe area every frame.
/// Keep the document stationary under the moving glass and reflow at the new edge.
/// Direct manipulation of the divider and live window sizing still track the pointer.
@MainActor @Observable
final class PageInsets {
    private(set) var value: EdgeInsets?
    @ObservationIgnored private var pending: EdgeInsets?
    @ObservationIgnored private(set) var settlement: Task<Void, Never>?

    func update(_ next: EdgeInsets, resizing: Bool) {
        guard var current = value, !resizing else {
            settlement?.cancel()
            settlement = nil
            value = next
            return
        }
        // A disappearing pane uncovers the entire edge. Lay that out once up front
        // so the sidebar never uncovers an empty strip.
        if next.leading < current.leading { current.leading = 0 }
        if next.trailing < current.trailing { current.trailing = 0 }
        if value != current { value = current }
        pending = next
        guard settlement == nil, current != next else { return }
        settlement = Task { [weak self] in
            while let target = self?.pending {
                do { try await Task.sleep(for: .milliseconds(50)) } catch { return }
                if target == self?.pending {
                    if self?.value != target { self?.value = target }
                    self?.settlement = nil
                    return
                }
            }
        }
    }
}

struct SplitPage: ViewModifier {
    @State private var insets = PageInsets()
    @State private var column = PageColumn()
    @Environment(\.paneMotion) private var motion

    func body(content: Content) -> some View {
        GeometryReader { proxy in
            let edges = EdgeInsets(top: 0, leading: proxy.safeAreaInsets.leading,
                                   bottom: 0, trailing: proxy.safeAreaInsets.trailing)
            // A pane motion's single layout takes the new edges in this pass instead of a second one.
            let covered = motion?.covered ?? []
            let stable = Self.uncovered(motion?.layingOut == true ? edges : insets.value ?? edges, by: covered)
            let leading = stable.leading - edges.leading
            let trailing = stable.trailing - edges.trailing
            #if KOPUZ_PERF
            let width = max(0, proxy.size.width - leading - trailing - PerfReflow.shared.narrow)
            #else
            let width = max(0, proxy.size.width - leading - trailing)
            #endif
            let margin = Self.margin(width: width)
            content
                // The Page Width setting caps the content, not the scroll views, so the wheel and
                // the scroll edge effect still reach the column's edges.
                .contentMargins(.horizontal, margin, for: .scrollContent)
                .environment(\.pageColumn, column)
                .frame(width: width, height: proxy.size.height)
                // Only the moving inspector can cover the document's trailing edge.
                // Keep this path fixed when the sidebar changes the leading safe area.
                .clipShape(TrailingEdge(inset: covered.contains(.inspector) ? 0 : max(0, -trailing)))
                .position(x: stable.leading + width / 2, y: proxy.size.height / 2)
                .ignoresSafeArea(.container, edges: .horizontal)
                .onChange(of: PageColumn.Span(width: width, margin: margin), initial: true) { _, span in column.span = span }
                // In this update, before it is drawn, so the page's layer is placed with it.
                .onChange(of: stable) { motion?.pageLaidOut() }
                .onChange(of: edges, initial: true) {
                    motion?.pageRoom(edges.leading)
                    let resizing = PlayerWindow.library?.inLiveResize == true || NSEvent.pressedMouseButtons != 0
                        || motion?.layingOut == true
                    insets.update(edges, resizing: resizing)
                }
        }
    }

    /// A collapsed pane leaves no safe area, so a moving pane's room is laid out as if it were.
    private static func uncovered(_ insets: EdgeInsets, by covered: Set<PaneMotion.Side>) -> EdgeInsets {
        var insets = insets
        if covered.contains(.sidebar) { insets.leading = 0 }
        if covered.contains(.inspector) { insets.trailing = 0 }
        return insets
    }
}

/// Lines chrome pinned outside a page's scroll view up with the content the Page Width
/// setting caps inside it.
private struct PageInset: ViewModifier {
    @PageWidth private var width

    func body(content: Content) -> some View {
        content.padding(.horizontal, $width.margin)
    }
}

extension View {
    func pageInset() -> some View { modifier(PageInset()) }

    /// A native Table ignores horizontal content margins, so a page built on one fills the
    /// column the way Music's song lists do, its header included.
    func uncappedPage() -> some View {
        contentMargins(.horizontal, 0, for: .scrollContent).environment(\.pageUncapped, true)
    }
}

/// The detail column's width and the Page Width cap's side margin, set where the page is laid
/// out. One object for the page's life: a width change updates the views that read it, where an
/// environment value would make every view under the page check its environment again.
@MainActor @Observable
final class PageColumn {
    struct Span: Equatable {
        var width: CGFloat
        var margin: CGFloat
    }

    var span = Span(width: .infinity, margin: 0)
}

/// The width a page's content gets inside the Page Width cap, and that cap's side margin.
@MainActor @propertyWrapper
struct PageWidth: DynamicProperty {
    @Environment(\.pageColumn) private var column
    @Environment(\.pageUncapped) private var uncapped

    var margin: CGFloat { uncapped ? 0 : column?.span.margin ?? 0 }
    var wrappedValue: CGFloat { column.map { max(0, $0.span.width - 2 * margin) } ?? .infinity }
    var projectedValue: Self { self }
}

extension EnvironmentValues {
    @Entry var paneMotion: PaneMotion?
    @Entry var pageColumn: PageColumn?
    /// A page built on a table fills the column whatever the Page Width cap is.
    @Entry var pageUncapped = false
}

extension SplitPage {
    /// The side margin that centres a page's content in the Page Width setting's cap.
    static func margin(width: CGFloat, cap: Int = SidebarLayout.shared.pageWidth) -> CGFloat {
        cap > 0 ? max(0, (width - CGFloat(cap)) / 2) : 0
    }
}

/// Clips a page at its trailing edge only. Shelves and header washes run on under the floating
/// sidebar on purpose, but under the inspector a sliver of an overflowing tile smears into a
/// blurred blob behind its content, so they stop at the inspector's edge (or the window's).
struct TrailingEdge: Shape {
    let inset: CGFloat

    func path(in rect: CGRect) -> Path {
        let reach: CGFloat = 100_000
        return Path(CGRect(x: rect.minX - reach, y: rect.minY - reach, width: rect.width + reach - inset, height: rect.height + reach * 2))
    }
}

extension View {
    fileprivate func transportStyle(size: CGFloat, lit: Bool = false, primary: Bool = false) -> some View {
        buttonStyle(.borderless)
            .foregroundStyle(lit ? AnyShapeStyle(.tint) : primary ? AnyShapeStyle(.primary) : AnyShapeStyle(.secondary))
            .frame(width: size, height: size)
    }
}

struct VolumeButton: View {
    var showsOutput = false
    @State private var open = false
    private var daemon: Daemon { .shared }

    var body: some View {
        Button(fluent("volume"), systemImage: daemon.volumeSymbol) { open.toggle() }
            .transportStyle(size: 28)
            .overlay { VolumeScroll() }
            .accessibilityValue(Text(Double(daemon.muted ? 0 : daemon.volume), format: .percent))
            .help(fluent("volume"))
            .popover(isPresented: $open) {
                HStack(spacing: 12) {
                    if showsOutput { AudioOutputMenu() }
                    VolumeRow()
                }
                .padding(16)
                .frame(width: 264)
            }
    }
}

struct VolumeRow: View {
    var showsMaximum = true
    private var daemon: Daemon { .shared }

    var body: some View {
        let volume = Binding(
            get: { Double(daemon.muted ? 0 : daemon.volume) },
            set: { daemon.setVolume(Float($0)) }
        )
        HStack(spacing: 8) {
            Button(daemon.muted ? fluent("unmute") : fluent("toggle_mute"), systemImage: daemon.muted ? "speaker.slash.fill" : "speaker.fill") {
                daemon.toggleMute()
            }
            .buttonStyle(.plain)
            .labelStyle(.iconOnly)
            .frame(width: 18)
            Slider(value: volume, in: 0...1, onEditingChanged: { daemon.holdingVolume = $0 }) {
                Text(fluent("volume"))
            }
            .labelsHidden()
            .frame(minWidth: showsMaximum ? 128 : 76, maxWidth: .infinity)
            if showsMaximum {
                Image(systemName: "speaker.wave.3.fill").accessibilityHidden(true)
            }
        }
        .overlay { VolumeScroll() }
        .onKeyPress(phases: [.down, .repeat]) { key in
            guard key.modifiers.intersection([.command, .control, .option]).isEmpty,
                  let next = Scrubber.adjusted(Double(daemon.volume), key: key.key, duration: nil) else { return .ignored }
            daemon.setVolume(Float(next))
            return .handled
        }
        .onDisappear { daemon.holdingVolume = false }
    }
}

struct PlaybackClock: View {
    let duration: Double
    let position: Double
    @WindowSetting("bar.remaining") private var remaining = false

    var body: some View {
        Button {
            remaining.toggle()
        } label: {
            Text(duration > 0 ? (remaining ? "-" + Duration.seconds(max(0, duration - position)).clock : Duration.seconds(duration).clock) : "")
        }
        .buttonStyle(.plain)
        .help(remaining ? fluent("mac_show_duration") : fluent("mac_show_time_remaining"))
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

    let duration: Double
    let position: Double
    @Binding var scrub: Double?
    @State private var dragging = false
    @State private var pointer: Double?
    private var daemon: Daemon { .shared }
    private var fraction: Double { duration > 0 ? min(1, max(0, position / duration)) : 0 }

    var body: some View {
        let enabled = duration > 0 && !daemon.loading && daemon.track?.seekable != false
        Slider(value: Binding(
            get: { fraction },
            set: { value in
                if dragging { scrub = value * duration }
                else { daemon.seek(to: value * duration) }
            }
        ), in: 0...1, onEditingChanged: { editing in
            dragging = editing
            if !editing, let target = scrub {
                daemon.seek(to: target)
                scrub = nil
            }
        }) {
            Text(fluent("mac_position"))
        }
        .labelsHidden()
        .accessibilityValue(Text(Duration.seconds(position).clock))
        .disabled(!enabled)
        .onDisappear {
            dragging = false
            scrub = nil
        }
        .onKeyPress(phases: [.down, .repeat]) { key in
            guard enabled, key.modifiers.intersection([.command, .control, .option]).isEmpty,
                  let next = Self.adjusted(fraction, key: key.key, duration: duration) else { return .ignored }
            daemon.seek(to: next * duration)
            return .handled
        }
        .onContinuousHover { phase in
            if case .active(let point) = phase { pointer = point.x } else { pointer = nil }
        }
        .overlay(alignment: .bottom) {
            if daemon.loading {
                ProgressView().progressViewStyle(.linear).controlSize(.mini)
            } else if enabled {
                GeometryReader { proxy in
                    let width = max(proxy.size.width, 1)
                    ForEach(Self.ranges(daemon.buffered, played: fraction), id: \.lowerBound) { range in
                        Rectangle().fill(.secondary.opacity(0.5))
                            .frame(width: width * (range.upperBound - range.lowerBound), height: 1)
                            .offset(x: width * range.lowerBound, y: proxy.size.height)
                    }
                    if let pointer {
                        Text(Duration.seconds(min(1, max(0, pointer / width)) * duration).clock)
                            .font(.caption.monospacedDigit())
                            .padding(.horizontal, 7).padding(.vertical, 3)
                            .background(.regularMaterial, in: .capsule)
                            .fixedSize().position(x: min(width - 22, max(22, pointer)), y: -14)
                    }
                }
                .allowsHitTesting(false)
                .accessibilityHidden(true)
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
            .topBar { StatusBanners() }
            .modifier(SplitPage())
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
    func glassPanel(radius: CGFloat, tint: Color? = nil) -> some View {
        if #available(macOS 26.0, *) {
            glassEffect(.regular.themed(tint), in: .rect(cornerRadius: radius, style: .continuous))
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
                .toolbarBackgroundVisibility(.hidden, for: .windowToolbar)
        } else {
            content
        }
    }
}

private struct PlayerBarSpacing: ViewModifier {
    let top: Bool
    @WindowSetting("bar.size") private var size = BarSize.normal

    @ViewBuilder func body(content: Content) -> some View {
        let inset = PlayerBar.clearance + PlayerBar.height * (size.scale - 1)
        if #available(macOS 26.0, *) {
            content.scrollEdgeEffectStyle(.soft, for: .vertical)
                .safeAreaPadding(.bottom, top ? 28 : 0)
                .safeAreaBar(edge: top ? .top : .bottom, spacing: 0) {
                    Color.clear.frame(height: inset).allowsHitTesting(false).accessibilityHidden(true)
                }
                .mask {
                    VStack(spacing: 0) {
                        LinearGradient(colors: [.clear, .black.opacity(0.3), .black],
                                       startPoint: .top, endPoint: .bottom)
                            .frame(height: top ? inset + 56 : 70)
                        Color.black
                        LinearGradient(colors: [.black, .black.opacity(0.3), .clear],
                                       startPoint: .top, endPoint: .bottom)
                            .frame(height: top ? 28 : inset + 12)
                    }
                    .ignoresSafeArea(.container, edges: .top)
                }
        } else {
            content.contentMargins(top ? .top : .bottom, inset, for: .scrollContent)
        }
    }
}

extension View {
    func belowPinnedControls() -> some View {
        modifier(PinnedScrollEdge())
    }

    /// SwiftUI's table header sits inside the scroll view. Keep it opaque and let the
    /// scrolling rows recede below it without clipping the area under the floating player.
    func pinnedScrollEdge(scrolled: Bool, header: CGFloat = 0) -> some View {
        mask {
            VStack(spacing: 0) {
                if scrolled {
                    Color.black.frame(height: header)
                    LinearGradient(colors: [.clear, .black.opacity(0.28), .black],
                                   startPoint: .top, endPoint: .bottom)
                        .frame(height: 36)
                }
                Color.black.padding(.bottom, -PlayerBar.clearance)
            }
            .ignoresSafeArea(.container, edges: .bottom)
        }
    }

    /// A Table sends SwiftUI no scroll geometry, so a probe watches its clip view.
    func reportsTableScroll() -> some View {
        modifier(TableScrollReport())
    }
}

private struct PinnedScrollEdge: ViewModifier {
    @State private var scrolled = false

    func body(content: Content) -> some View {
        content
            .onScrollGeometryChange(for: Bool.self) { $0.contentOffset.y + $0.contentInsets.top > 0.5 } action: { _, value in
                scrolled = value
            }
            .pinnedScrollEdge(scrolled: scrolled)
            .contentMargins(.trailing, 6, for: .scrollIndicators)
    }
}

private struct TableScrollReport: ViewModifier {
    @State private var scrolled = false
    @State private var header: CGFloat = 0

    func body(content: Content) -> some View {
        content
            .contentMargins(.trailing, 6, for: .scrollIndicators)
            // With a transparent toolbar, give AppKit one drag exclusion for the entire table.
            // Otherwise it walks every hosted cell to derive that region on each scroll frame.
            .contentShape(.interaction, Rectangle())
            .background(TableScrollProbe(scrolled: $scrolled, header: $header))
            .pinnedScrollEdge(scrolled: scrolled, header: header)
    }
}

private struct TableScrollProbe: NSViewRepresentable {
    @Binding var scrolled: Bool
    @Binding var header: CGFloat

    func makeNSView(context: Context) -> Probe { Probe() }

    func updateNSView(_ probe: Probe, context: Context) {
        probe.report = { value in if scrolled != value { scrolled = value } }
        probe.measure = { value in if header != value { header = value } }
        probe.attach()
    }

    final class Probe: NSView {
        var report: (Bool) -> Void = { _ in }
        var measure: (CGFloat) -> Void = { _ in }
        private weak var scroll: NSScrollView?
        private var headerHeight: CGFloat = 0
        private var observer: NSObjectProtocol?
        private var pending = false

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            attach()
        }

        override func setFrameSize(_ size: NSSize) {
            super.setFrameSize(size)
            attach()
        }

        /// Runs after the current update, once the table is in the window and laid out.
        func attach() {
            guard !pending else { return }
            pending = true
            DispatchQueue.main.async { [weak self] in
                self?.pending = false
                self?.find()
            }
        }

        /// A hit test can miss an inactive or masked table. Walk nearby siblings once at
        /// attachment and keep the clip-view observer until the table leaves the window.
        private func tableScrollView() -> NSScrollView? {
            let center = NSPoint(x: bounds.midX, y: bounds.midY)
            var child: NSView = self
            while let parent = child.superview {
                var stack = parent.subviews.filter { $0 !== child }
                while let view = stack.popLast() {
                    guard !view.isHidden, view.bounds.contains(view.convert(center, from: self)) else { continue }
                    if let scroll = view as? NSScrollView, scroll.documentView is NSTableView { return scroll }
                    stack.append(contentsOf: view.subviews)
                }
                child = parent
            }
            return nil
        }

        private func find() {
            guard let window else { return detach() }
            let candidate = scroll?.window === window ? scroll : tableScrollView()
            guard let found = candidate, let table = found.documentView as? NSTableView else { return detach() }
            headerHeight = table.headerView?.bounds.height ?? 0
            measure(headerHeight)
            // The favorite column is fixed. Let the last resizable text column take the delta.
            if table.columnAutoresizingStyle != .lastColumnOnlyAutoresizingStyle {
                table.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
            }
            guard found !== scroll else { return }
            detach()
            scroll = found
            // A table reopened in a smaller window can inherit wider columns than its viewport.
            if bounds.width > 0, table.bounds.width > bounds.width + 1 { table.sizeToFit() }
            observer = NotificationCenter.default.addObserver(
                forName: NSView.boundsDidChangeNotification, object: found.contentView, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.update() }
            }
            update()
        }

        private func update() {
            guard let scroll else { return }
            report(scroll.contentView.bounds.minY + scroll.contentInsets.top + headerHeight > 0.5)
        }

        private func detach() {
            if let observer { NotificationCenter.default.removeObserver(observer) }
            observer = nil
            scroll = nil
            report(false)
        }
    }
}

/// Lays the bar out at the width offered divided by its scale, for the scale effect to bring back
/// to the width offered.
private struct BarScale: Layout {
    let scale: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        CGSize(width: proposal.width.flatMap { $0.isFinite ? $0 : nil } ?? 0, height: PlayerBar.height * scale)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for subview in subviews {
            subview.place(at: bounds.origin, anchor: .topLeading, proposal: ProposedViewSize(width: bounds.width / scale, height: PlayerBar.height))
        }
    }

    func explicitAlignment(of guide: HorizontalAlignment, in bounds: CGRect, proposal: ProposedViewSize,
                           subviews: Subviews, cache: inout ()) -> CGFloat? { nil }

    func explicitAlignment(of guide: VerticalAlignment, in bounds: CGRect, proposal: ProposedViewSize,
                           subviews: Subviews, cache: inout ()) -> CGFloat? { nil }
}
