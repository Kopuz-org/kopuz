import KopuzProto
import SwiftUI

enum SheetBackdrop: String, CaseIterable {
    case artwork, palette, solid
}

struct NowPlayingSettings: View {
    @AppStorage("queue.classic") private var classic = false
    @AppStorage("queue.left") private var queueLeft = false
    @AppStorage("sheet.left") private var sheetLeft = false
    @AppStorage("sheet.backdrop") private var backdrop = SheetBackdrop.palette
    @AppStorage("sheet.hero") private var hero = 0
    @AppStorage("lyrics.size") private var lyricsSize = 100.0

    var body: some View {
        @Bindable var shell = Shell.shared
        Section("Now Playing") {
            Picker("Opens on", selection: $shell.nowPlayingSide) {
                Text("Artwork Only").tag(Pane?.none)
                ForEach(Pane.allCases.filter { $0 != .panels || !Plugins.shared.panels(for: .nowPlaying).isEmpty }) { pane in
                    Text(pane.title).tag(Optional(pane))
                }
            }
            .settingTarget("sheet")
            Picker("Panel side", selection: $sheetLeft) {
                Text("Left").tag(true)
                Text("Right").tag(false)
            }
            Picker("Queue and lyrics column", selection: $queueLeft) {
                Text("Left").tag(true)
                Text("Right").tag(false)
            }
            Picker("Queue style", selection: $classic) {
                Text("Sections").tag(false)
                Text("Classic").tag(true)
            }
            LabeledContent("Lyrics size") {
                Slider(value: $lyricsSize, in: 80...300, step: 10)
                    .accessibilityLabel("Lyrics size")
                    .accessibilityValue(Text("\(Int(lyricsSize))%"))
                Text("\(Int(lyricsSize))%").monospacedDigit().frame(width: 44, alignment: .trailing)
            }
            Picker("Backdrop", selection: $backdrop) {
                ForEach(SheetBackdrop.allCases, id: \.self) { Text($0.rawValue.capitalized).tag($0) }
            }
            Picker("Cover size", selection: $hero) {
                Text("Automatic").tag(0)
                Text("Small").tag(260)
                Text("Medium").tag(360)
                Text("Large").tag(480)
                Text("Extra Large").tag(700)
            }
        }
    }
}

/// The playing song filling the window: large artwork over its own colors, transport under it,
/// and the lyrics or queue beside it.
struct NowPlayingView: View {
    var separateWindow = false
    @AppStorage("sheet.left") private var left = false
    @AppStorage("sheet.backdrop") private var backdrop = SheetBackdrop.palette
    @AppStorage("sheet.hero") private var hero = 0
    private var daemon: Daemon { .shared }
    @Environment(\.windowIsFullScreen) private var fullScreen
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    /// How Now Playing opens and closes, and how what sits beside the artwork comes and goes, so
    /// the lyrics travel with the cover: a plain fade when motion is reduced.
    static func motion(reduced: Bool) -> Animation {
        reduced ? .easeInOut(duration: 0.2) : .smooth(duration: 0.35)
    }

    var body: some View {
        @Bindable var shell = Shell.shared
        let side = shell.nowPlayingSide
        let track = daemon.track
        let artwork = track?.hasArtwork == true ? track?.artwork : nil
        GeometryReader { proxy in
            let stacked = side != nil && proxy.size.height > proxy.size.width * 1.2
            let metrics = Metrics(size: proxy.size, split: side != nil, useBar: useBar, stacked: stacked, hero: hero)
            let layout = stacked ? AnyLayout(VStackLayout(spacing: metrics.gap)) : AnyLayout(HStackLayout(spacing: metrics.gap))
            layout {
                if let side, left && !stacked { panel(side, track: track, metrics: metrics) }
                PlayerColumn(track: track, artwork: artwork, metrics: metrics, reduceMotion: reduceMotion)
                    .frame(width: metrics.column, height: metrics.height)
                    .overlay(alignment: .top) {
                        CutPicker()
                            .frame(height: Metrics.controlHeight)
                            .offset(y: Metrics.controlInset - Metrics.top)
                    }
                    .padding(.bottom, stacked ? 0 : Metrics.bottom)
                    .transaction { if reduceMotion { $0.animation = nil } }
                if let side, !left || stacked { panel(side, track: track, metrics: metrics) }
            }
            .padding(.horizontal, metrics.margin)
            .padding(.top, Metrics.top)
            .frame(width: proxy.size.width, height: proxy.size.height)
        }
        .overlay {
            NowPlayingControls(side: $shell.nowPlayingSide, separateWindow: separateWindow)
                .padding(.horizontal, 16)
                .padding(.vertical, Metrics.controlInset)
        }
        .safeAreaInset(edge: PlayerBar.top ? .top : .bottom, spacing: 0) {
            if useBar { PlayerBar() }
        }
        // The full-screen title bar slides over the content when the pointer reaches the top.
        .padding(.top, fullScreen ? 52 : 0)
        .background {
            ZStack {
                Color.black
                switch backdrop {
                case .artwork:
                    Artwork(ref: artwork, hq: true, showsPlaceholder: false)
                        .scaleEffect(1.15).blur(radius: 56).opacity(0.45)
                case .palette:
                    CoverWash(ref: artwork, animate: daemon.playing && !reduceMotion)
                case .solid: Color(white: 0.095)
                }
            }
            .id(artwork)
            .transition(.opacity)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.25), value: artwork)
            .ignoresSafeArea()
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
        .ignoresSafeArea(edges: fullScreen ? [] : .all)
        .animation(Self.motion(reduced: reduceMotion), value: side)
    }

    private func panel(_ side: Pane, track: Track?, metrics: Metrics) -> some View {
        ZStack {
            switch side {
            case .lyrics: LyricsPane(large: true).playingPaneEdges(bottom: Metrics.bottom).transition(.opacity)
            case .queue: QueuePane(bottom: Metrics.bottom).transition(.opacity)
            case .panels: panels(track).playingPaneEdges(bottom: Metrics.bottom).transition(.opacity)
            }
        }
        .environment(\.colorScheme, .dark)
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: side)
        .frame(width: metrics.column, height: metrics.height + Metrics.bottom)
        .transition(reduceMotion ? .opacity : .move(edge: left ? .leading : .trailing).combined(with: .opacity))
    }

    private var useBar: Bool { Preferences.shared.config.fullscreenUsePlayerBar && !separateWindow }

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    @ViewBuilder
    private func panels(_ track: Track?) -> some View {
        if let track {
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    PluginPanels(place: .nowPlaying, target: .trackKey(track.key))
                }
                .padding(.vertical, 20)
            }
        } else {
            ContentUnavailableView("Not Playing", systemImage: "puzzlepiece.extension")
        }
    }
}

/// Sizes the cover from the window, so it fills its half on a large window and the controls
/// under it still fit on the smallest one.
private struct Metrics {
    /// Keeps the artwork clear of the window controls and volume slider.
    static let controlInset: CGFloat = 10
    static let controlHeight: CGFloat = 36
    static let top: CGFloat = 64
    static let bottom: CGFloat = 54
    /// Everything stacked under the cover: info, seek bar, transport and the gaps between them.
    static let chrome: CGFloat = 24 + 90 + 16 + 32 + 12 + 64

    let margin: CGFloat
    let gap: CGFloat
    let column: CGFloat
    let height: CGFloat
    let cover: CGFloat

    let useBar: Bool

    init(size: CGSize, split: Bool, useBar: Bool, stacked: Bool, hero: Int) {
        self.useBar = useBar
        margin = min(max(size.width * 0.045, 36), 72)
        let width = max(size.width - margin * 2, 1)
        gap = split ? min(max(width * 0.05, 32), 80) : 0
        height = max(size.height - Self.top - Self.bottom - (stacked ? gap : 0), 1) / (stacked ? 2 : 1)
        column = split && !stacked ? (width - gap) / 2 : width
        let room = height - (useBar ? 130 : Self.chrome)
        let across = hero > 0 ? min(CGFloat(hero), column) : split ? column * 0.86 : min(column * 0.6, 760)
        cover = max(min(across, room), 96).rounded()
    }
}

/// The cover with the song, seek bar, transport and volume under it, all aligned to the cover's
/// edges.
private struct PlayerColumn: View {
    @AppStorage("bar.quality") private var quality = false
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    let track: Track?
    let artwork: Kopuz_V1_ArtworkRef?
    let metrics: Metrics
    let reduceMotion: Bool

    var body: some View {
        let cover = metrics.cover
        // The transport needs about 260pt; below that the text runs a little past the cover.
        let width = max(cover, 260)
        VStack(spacing: 0) {
            ZStack {
                if daemon.capabilities.musicVideos, let track, track.cut == .video {
                    MusicVideo(key: track.key, bounds: CGSize(width: width, height: cover))
                        .id(track.key)
                } else {
                    Artwork(ref: artwork, hq: true)
                        .cover(cover, radius: min(max(cover * 0.025, 10), 16))
                        .id(artwork).transition(.opacity)
                }
            }
            .pictureMenu(artwork, name: track.map { "\($0.artist) - \($0.title)" } ?? "") {
                if let track = daemon.track { TrackMenu(track: track, play: nil) }
            }
            .shadow(color: .black.opacity(0.45), radius: cover * 0.07, y: cover * 0.04)
            .scaleEffect(daemon.playing ? 1 : 0.95)
            .animation(reduceMotion ? nil : .spring(duration: 0.45, bounce: 0.2), value: daemon.playing)
            .padding(.bottom, 24)
            info
                .id(track?.key).transition(.opacity)
                .frame(height: 90)
                .padding(.bottom, 16)
            if !metrics.useBar {
                LargeSeekBar()
                    .environment(\.colorScheme, .dark)
                    .frame(height: 32)
                    .padding(.bottom, 12)
                LargeTransport()
                    .environment(\.colorScheme, .dark)
                    .frame(height: 64)
            }
        }
        .frame(width: width)
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.22), value: track?.key)
    }

    private var info: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(track?.title ?? String(localized: "Not Playing"))
                    .font(.system(size: cover >= 380 ? 20 : 17, weight: .semibold))
                    .lineLimit(1)
                if let track {
                    Button(track.artist) { shell.openArtist(of: track) }
                        .buttonStyle(.plain)
                        .font(.system(size: cover >= 380 ? 17 : 15))
                        .foregroundStyle(.white.opacity(0.65))
                        .lineLimit(1)
                        .help("Go to Artist")
                    if !track.albumID.isEmpty, !track.album.isEmpty {
                        Button(track.album) { shell.openAlbum(of: track) }
                            .buttonStyle(.plain)
                            .font(.system(size: cover >= 380 ? 15 : 13))
                            .foregroundStyle(.white.opacity(0.5))
                            .lineLimit(1)
                            .help("Go to Album")
                    }
                    let bitrate = track.bitrate > 0 ? "\(track.bitrate) kbps" : ""
                    let detail = [quality ? track.qualityLine : "", bitrate].filter { !$0.isEmpty }.joined(separator: " · ")
                    if !detail.isEmpty {
                        Text(detail).font(.caption.monospacedDigit()).foregroundStyle(.white.opacity(0.75)).lineLimit(1)
                    }
                    if let from = shell.playingFrom, from.route != .album(id: track.albumID, title: track.album) {
                        Button("\(fluent("playing_from")) \(from.name)") { shell.open(from.route) }
                            .buttonStyle(.plain)
                            .font(.system(size: cover >= 380 ? 13 : 12))
                            .foregroundStyle(.white.opacity(0.4))
                            .lineLimit(1)
                    }
                }
            }
            .foregroundStyle(.white)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let track {
                FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key))
                    .font(.system(size: 13, weight: .semibold))
                    .frame(width: 30, height: 30)
                    .glassCircle()
                Menu {
                    TrackMenu(track: track, play: nil)
                    Divider()
                    PlaybackOptions()
                } label: {
                    Image(systemName: "ellipsis")
                        .font(.system(size: 13, weight: .bold))
                        .frame(width: 30, height: 30)
                        .glassCircle()
                        .contentShape(.circle)
                }
                .menuStyle(.button)
                .buttonStyle(.plain)
                .menuIndicator(.hidden)
                .fixedSize()
                .help("More")
                .accessibilityLabel("More")
            }
        }
    }

    private var cover: CGFloat { metrics.cover }
}

private struct NowPlayingControls: View {
    private var shell: Shell { .shared }
    private var daemon: Daemon { .shared }
    @Binding var side: Pane?
    let separateWindow: Bool
    @Environment(\.dismissWindow) private var dismissWindow
    @Environment(\.openWindow) private var openWindow
    @State private var windowButtonInset: CGFloat = 0
    @Environment(\.layoutDirection) private var direction

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                HStack(spacing: 0) {
                    Button("Close Now Playing", systemImage: "xmark") { close() }
                        .keyboardShortcut(.cancelAction)
                        .help("Close Now Playing")
                    Button("Mini Player", systemImage: "pip.enter") {
                        openWindow(id: "mini")
                        close()
                    }
                    .help("Open Mini Player")
                }
                .buttonStyle(GlyphButton(size: 32, onGlass: true))
                .padding(2)
                .glassCapsule()
                Spacer()
                if separateWindow || !Preferences.shared.config.fullscreenUsePlayerBar {
                    HStack(spacing: 6) {
                        output
                        Divider().frame(height: 16)
                        VolumeRow().frame(width: 152)
                    }
                    .padding(.leading, 4)
                    .padding(.trailing, 10)
                    .frame(height: Metrics.controlHeight)
                    .glassCapsule()
                }
            }
            .padding(direction == .leftToRight ? .leading : .trailing, windowButtonInset)
            .background {
                WindowButtonInset(inset: $windowButtonInset)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
            Spacer()
            HStack(spacing: 2) {
                ForEach(panes) { pane in
                    toggle(pane)
                        .buttonStyle(GlyphButton(size: 32, onGlass: true, lit: side == pane ? .soft : nil))
                }
            }
            .padding(2)
            .glassCapsule()
            .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .labelStyle(.iconOnly)
        .font(.system(size: 14, weight: .semibold))
        .foregroundStyle(.primary)
    }

    private var output: some View {
        AudioOutputMenu(height: 32, idle: .primary)
    }

    private func close() {
        if separateWindow { dismissWindow(id: "presentation") }
        else { shell.fullPlayer = false }
    }

    private var panes: [Pane] {
        [.lyrics, .queue] + (Plugins.shared.panels(for: .nowPlaying).isEmpty ? [] : [.panels])
    }

    private func toggle(_ pane: Pane) -> some View {
        Button(pane.title, systemImage: pane == .lyrics ? "quote.bubble.fill" : pane.symbol) {
            side = side == pane ? nil : pane
        }
        .help(side == pane ? "Hide \(Text(pane.title))" : "Show \(Text(pane.title))")
        .accessibilityAddTraits(side == pane ? .isSelected : [])
    }
}

/// A round glyph button for the dark Now Playing surface: a faint circle under the pointer, a
/// smaller scale while pressed. `strong` fills the circle white and cuts the glyph out of it,
/// which stays legible on a cover of any color where the accent would not.
private struct GlyphButton: ButtonStyle {
    enum Lit { case soft, strong }

    var size: CGFloat
    var onGlass = false
    var lit: Lit?
    @State private var hovering = false
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .labelStyle(.iconOnly)
            .foregroundStyle(onGlass ? AnyShapeStyle(.primary) : AnyShapeStyle(lit == .strong ? Color.black.opacity(0.78) : Color.white))
            .frame(width: size, height: size)
            .background {
                Circle().fill((onGlass ? Color.primary : Color.white).opacity(fill(pressed: configuration.isPressed)))
            }
            .contentShape(.circle)
            .scaleEffect(configuration.isPressed ? 0.9 : 1)
            .opacity(enabled ? 1 : 0.35)
            .onHover { hovering = $0 }
            .animation(.snappy(duration: 0.15), value: configuration.isPressed)
            .animation(.snappy(duration: 0.15), value: hovering)
            .animation(.snappy(duration: 0.2), value: lit)
    }

    private func fill(pressed: Bool) -> Double {
        switch lit {
        case .strong: pressed ? 0.75 : 0.92
        case .soft: pressed ? 0.3 : 0.22
        case nil: pressed ? 0.2 : hovering && enabled ? 0.12 : 0
        }
    }
}

private struct LargeSeekBar: View {
    private var daemon: Daemon { .shared }
    @State private var scrub: Double?

    var body: some View {
        let duration = daemon.duration
        VStack(spacing: 4) {
            Scrubber(
                label: "Position",
                value: duration > 0 ? (scrub ?? daemon.position()) / duration : 0,
                rate: scrub == nil && daemon.playing && duration > 0 ? daemon.speed / duration : 0,
                thickness: 5,
                duration: duration,
                change: { scrub = $0 * duration },
                commit: {
                    daemon.seek(to: $0 * duration)
                    scrub = nil
                }
            )
            .frame(height: 14)
            .disabled(daemon.loading || duration <= 0 || daemon.track?.seekable == false)
            TimelineView(.playhead(every: 0.5, paused: scrub != nil || !daemon.playing || !Shell.shared.onScreen)) { _ in
                let position = scrub ?? daemon.position()
                HStack {
                    Text(Duration.seconds(position).clock)
                    Spacer()
                    PlaybackClock(duration: duration, position: position)
                }
                .font(.system(size: 11, weight: .medium).monospacedDigit())
                .foregroundStyle(.white.opacity(0.6))
            }
        }
    }
}

private struct LargeTransport: View {
    private var daemon: Daemon { .shared }

    var body: some View {
        HStack(spacing: 0) {
            Button("Shuffle", systemImage: "shuffle") { daemon.toggleShuffle() }
                .buttonStyle(GlyphButton(size: 34, lit: daemon.shuffle ? .strong : nil))
                .font(.system(size: 14, weight: .semibold))
                .help(daemon.shuffle ? "Turn Shuffle Off" : "Turn Shuffle On")
            Spacer(minLength: 4)
            Button("Previous", systemImage: "backward.end.fill") { daemon.previous() }
                .buttonStyle(GlyphButton(size: 52))
                .font(.system(size: 26))
            Spacer(minLength: 4)
            Button(daemon.playing ? "Pause" : "Play", systemImage: daemon.playing ? "pause.fill" : "play.fill") { daemon.toggle() }
                .buttonStyle(GlyphButton(size: 64))
                .font(.system(size: 38))
                .contentTransition(.symbolEffect(.replace))
            Spacer(minLength: 4)
            Button("Next", systemImage: "forward.end.fill") { daemon.next() }
                .buttonStyle(GlyphButton(size: 52))
                .font(.system(size: 26))
            Spacer(minLength: 4)
            Button("Repeat", systemImage: daemon.loop == .track ? "repeat.1" : "repeat") { daemon.cycleLoop() }
                .buttonStyle(GlyphButton(size: 34, lit: daemon.loop == .queue || daemon.loop == .track ? .strong : nil))
                .font(.system(size: 14, weight: .semibold))
                .contentTransition(.symbolEffect(.replace))
                .help("Repeat")
        }
        .labelStyle(.iconOnly)
        .disabled(daemon.track == nil)
    }
}

private struct VolumeRow: View {
    private var daemon: Daemon { .shared }

    var body: some View {
        HStack(spacing: 10) {
            Button(daemon.muted ? "Unmute" : "Mute", systemImage: daemon.volumeSymbol) {
                daemon.toggleMute()
            }
            .buttonStyle(.plain)
            .labelStyle(.iconOnly)
            .frame(width: 18)
            .contentTransition(.symbolEffect(.replace))
            .help(daemon.muted ? "Unmute" : "Mute")
            Scrubber(
                label: "Volume",
                value: Double(daemon.muted ? 0 : daemon.volume),
                change: { daemon.setVolume(Float($0)) },
                commit: { daemon.setVolume(Float($0)) }
            )
            .frame(height: 18)
            Image(systemName: "speaker.wave.3.fill")
                .frame(width: 22)
                .accessibilityHidden(true)
        }
        .background(VolumeScroll())
        .font(.system(size: 12))
        .foregroundStyle(.primary.opacity(0.9))
    }
}

/// A slowly drifting wash of the cover's colors: a mesh gradient over a 4x4 sample of the cover,
/// its inner points wandering on slow, unrelated cycles. It stops when `animate` is off and
/// picks up where it stopped. The colors are capped in brightness so white text holds contrast
/// on a white cover.
struct CoverWash: View {
    let ref: Kopuz_V1_ArtworkRef?
    let animate: Bool
    @State private var colors: [Color]
    @State private var elapsed: TimeInterval = 0
    @State private var since: Date?

    @MainActor private static var cache: [Kopuz_V1_ArtworkRef: [Color]] = [:]
    private static let fallback = Array(repeating: Color(white: 0.16), count: 16)

    init(ref: Kopuz_V1_ArtworkRef?, animate: Bool) {
        self.ref = ref
        self.animate = animate
        _colors = State(initialValue: ref.flatMap { Self.cache[$0] } ?? Self.fallback)
    }

    var body: some View {
        // The points drift a point or two per frame at 10 fps over a soft blend, which reads as
        // smooth; a faster rate only costs CPU.
        IsolatedHost {
            TimelineView(.playhead(every: 1.0 / 10, paused: !animate || !Shell.shared.onScreen)) { context in
                MeshGradient(width: 4, height: 4, points: points(at: time(at: context.date)), colors: colors)
            }
            .animation(.easeInOut(duration: 0.8), value: colors)
        }
        .overlay {
            LinearGradient(colors: [.black.opacity(0.12), .black.opacity(0.38)], startPoint: .top, endPoint: .bottom)
        }
        .background(.black)
        .onChange(of: animate && Shell.shared.onScreen, initial: true) { _, running in
            if running {
                since = .now
            } else if let since {
                elapsed += Date.now.timeIntervalSince(since)
                self.since = nil
            }
        }
        .task(id: ref) {
            guard let ref else {
                colors = Self.fallback
                return
            }
            if let cached = Self.cache[ref] {
                colors = cached
                return
            }
            guard let image = await ArtworkStore.shared.image(for: ref, hq: false, pixels: 64, scale: 1, api: Daemon.shared.api),
                  let sampled = Self.sample(image)
            else { return }
            Self.cache[ref] = sampled
            colors = sampled
        }
    }

    private func time(at date: Date) -> TimeInterval {
        elapsed + (since.map { date.timeIntervalSince($0) } ?? 0)
    }

    private func points(at t: TimeInterval) -> [SIMD2<Float>] {
        var points: [SIMD2<Float>] = []
        for row in 0..<4 {
            for column in 0..<4 {
                var x = Float(column) / 3
                var y = Float(row) / 3
                let seed = Double(row * 4 + column)
                let dx = Float(sin(t / (11 + seed * 1.7) + seed * 2.1)) * 0.14
                let dy = Float(cos(t / (13 + seed * 1.3) + seed * 1.4)) * 0.14
                // Edge points slide only along their edge, so the mesh always covers the view.
                if column != 0 && column != 3 { x += dx }
                if row != 0 && row != 3 { y += dy }
                points.append(SIMD2(x, y))
            }
        }
        return points
    }

    /// The cover averaged down to 4x4, more saturated and no brighter than mid grey-white.
    static func sample(_ image: NSImage) -> [Color]? {
        guard let cgImage = image.cgImage(forProposedRect: nil, context: nil, hints: nil),
              let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(
                  data: nil, width: 4, height: 4, bitsPerComponent: 8, bytesPerRow: 16, space: space,
                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
              )
        else { return nil }
        context.interpolationQuality = .high
        context.draw(cgImage, in: CGRect(x: 0, y: 0, width: 4, height: 4))
        guard let data = context.data?.assumingMemoryBound(to: UInt8.self) else { return nil }
        return (0..<16).map { index in
            let red = CGFloat(data[index * 4]) / 255
            let green = CGFloat(data[index * 4 + 1]) / 255
            let blue = CGFloat(data[index * 4 + 2]) / 255
            var hue: CGFloat = 0, saturation: CGFloat = 0, brightness: CGFloat = 0
            NSColor(srgbRed: red, green: green, blue: blue, alpha: 1)
                .getHue(&hue, saturation: &saturation, brightness: &brightness, alpha: nil)
            return Color(
                hue: hue,
                saturation: min(saturation * 1.35, 1),
                brightness: min(max(brightness, 0.14), 0.62)
            )
        }
    }
}

/// Asks for a playlist's name, to create one (with songs, from a menu) or rename one.
struct PlaylistNamePrompt: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    let prompt: Prompt
    @State private var name = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(title)
                .font(.headline)
            TextField("Name", text: $name, prompt: Text("Playlist Name"))
                .textFieldStyle(.roundedBorder)
                .labelsHidden()
                .focused($focused)
                .onSubmit(submit)
            HStack {
                if case .newPlaylist(let tracks) = prompt, tracks.isEmpty, daemon.capabilities.folders {
                    Button("Add Folder…", systemImage: "folder", action: importFolder)
                }
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(isNew ? "Create" : "Rename", action: submit)
                    .keyboardShortcut(.defaultAction)
                    .disabled(trimmed.isEmpty)
            }
            .controlSize(.regular)
        }
        .padding(20)
        .frame(minWidth: 360, idealWidth: 380)
        .onAppear {
            if case .rename(let playlist) = prompt { name = playlist.name }
            focused = true
        }
    }

    private func importFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        let prefix = url.path.hasSuffix("/") ? url.path : url.path + "/"
        dismiss()
        Task {
            guard let api = daemon.api else { return }
            do {
                let songs = try await readAll { page in
                    let result = try await api.getFolderTracks(.with { $0.prefix = prefix; $0.page = page })
                    return (result.items, result.total)
                }
                daemon.createPlaylist(url.lastPathComponent, with: songs)
            } catch {
                daemon.raise(.init(level: .error, text: Daemon.describe(error)))
            }
        }
    }

    private var isNew: Bool {
        if case .newPlaylist = prompt { return true }
        return false
    }

    private var title: LocalizedStringKey {
        switch prompt {
        case .newPlaylist(let tracks) where !tracks.isEmpty: "New Playlist with \(counted(tracks.count, "song"))"
        case .newPlaylist: "New Playlist"
        case .rename: "Rename Playlist"
        }
    }

    private var trimmed: String { name.trimmingCharacters(in: .whitespaces) }

    private func submit() {
        guard !trimmed.isEmpty else { return }
        switch prompt {
        case .newPlaylist(let tracks): daemon.createPlaylist(trimmed, with: tracks)
        case .rename(let playlist): daemon.rename(playlist, to: trimmed)
        }
        dismiss()
    }
}

/// A song's tags, written back to the file through the daemon.
struct MetadataEditor: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    let track: Track
    @State private var title = ""
    @State private var artist = ""
    @State private var album = ""
    @State private var number = ""
    @State private var disc = ""
    @State private var saving = false
    @State private var error: String?
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 12) {
                Artwork(ref: track.hasArtwork ? track.artwork : nil)
                    .cover(56, radius: 6)
                VStack(alignment: .leading, spacing: 2) {
                    Text(track.title)
                        .font(.headline)
                        .lineLimit(1)
                    Text(track.album.isEmpty ? track.artist : "\(track.artist) · \(track.album)")
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            Form {
                TextField("Title:", text: $title)
                    .focused($focused)
                TextField("Artist:", text: $artist)
                TextField("Album:", text: $album)
                TextField("Track:", text: $number, prompt: Text("None"))
                    .frame(width: 140)
                TextField("Disc:", text: $disc, prompt: Text("None"))
                    .frame(width: 140)
            }
            .formStyle(.columns)
            .onSubmit(save)
            if let error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                if saving {
                    ProgressView()
                        .controlSize(.small)
                }
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Save", action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!canSave)
            }
        }
        .padding(20)
        .frame(minWidth: 440, idealWidth: 460)
        .onAppear {
            title = track.title
            artist = track.artist
            album = track.album
            number = track.hasTrackNumber ? "\(track.trackNumber)" : ""
            disc = track.hasDiscNumber ? "\(track.discNumber)" : ""
            focused = true
        }
    }

    private var canSave: Bool {
        !saving && !title.trimmingCharacters(in: .whitespaces).isEmpty
    }

    private func save() {
        guard canSave else { return }
        saving = true
        let patch = Kopuz_V1_TrackMetadataPatch.with {
            $0.key = track.key
            if title != track.title { $0.title = title }
            if artist != track.artist { $0.artist = artist }
            if album != track.album { $0.album = album }
            if let value = UInt32(number) { $0.trackNumber = value } else if number.isEmpty, track.hasTrackNumber { $0.clearTrackNumber_p = true }
            if let value = UInt32(disc) { $0.discNumber = value } else if disc.isEmpty, track.hasDiscNumber { $0.clearDiscNumber_p = true }
        }
        Task {
            do {
                guard let api = daemon.api else { return }
                _ = try await api.updateTrackMetadata(patch)
                dismiss()
            } catch {
                self.error = Daemon.describe(error)
            }
            saving = false
        }
    }
}

/// The daemon's latest notice as a capsule over the player bar.
struct NoticeToast: View {
    @Environment(\.themeColors) private var colors
    let notice: Notice

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: notice.symbol)
                .foregroundStyle(tint)
                .font(.system(size: 14, weight: .semibold))
                .accessibilityHidden(true)
            Text(notice.text)
                .lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)
            if let undo = notice.undo {
                Button(notice.actionLabel ?? fluent("undo")) {
                    undo()
                    Daemon.shared.dismissNotice(notice.id)
                }
                .buttonStyle(.link)
                .padding(.leading, 6)
            }
            Button("Dismiss", systemImage: "xmark.circle.fill") { Daemon.shared.dismissNotice(notice.id) }
                .buttonStyle(.plain).labelStyle(.iconOnly).foregroundStyle(.secondary)
        }
        .font(.callout.weight(.medium))
        .padding(.leading, 14)
        .padding(.trailing, 18)
        .padding(.vertical, 10)
        .glassCapsule()
        .frame(maxWidth: 520)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.updatesFrequently)
    }

    private var tint: AnyShapeStyle {
        switch notice.level {
        case .error: AnyShapeStyle(colors["danger"] ?? .red)
        case .warning: AnyShapeStyle(.orange)
        default: AnyShapeStyle(.tint)
        }
    }
}
