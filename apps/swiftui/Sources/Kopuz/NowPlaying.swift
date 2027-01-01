import AppKit
import KopuzProto
import SwiftUI

/// The playing song filling the window: large artwork over its own colors, transport under it,
/// and the lyrics, queue, jam, or plugin panels beside it.
struct NowPlayingView: View {
    var separateWindow = false
    private var daemon: Daemon { .shared }
    private var hub: Hub { .shared }
    @Environment(\.windowIsFullScreen) private var fullScreen
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    /// How Now Playing opens and closes, and how what sits beside the artwork comes and goes, so
    /// the lyrics travel with the cover: a plain fade when motion is reduced.
    static func motion(reduced: Bool) -> Animation {
        reduced ? .easeInOut(duration: 0.2) : .smooth(duration: 0.35)
    }

    /// Always dark and without the theme's tint, as it sits on the cover's colors.
    var body: some View {
        @Bindable var shell = Shell.shared
        let hasPanels = !Plugins.shared.panels(for: .nowPlaying).isEmpty
        let hasJam = hub.canUseJam
        let side: Pane? = switch shell.nowPlayingSide {
        case .panels where !hasPanels: nil
        case .jam where !hasJam: nil
        case let value: value
        }
        let track = daemon.track
        let artwork = track?.hasArtwork == true ? track?.artwork : nil
        GeometryReader { proxy in
            let metrics = Metrics(size: proxy.size, split: side != nil)
            HStack(spacing: metrics.gap) {
                PlayerColumn(
                    track: track,
                    artwork: artwork,
                    metrics: metrics,
                    separateWindow: separateWindow,
                    reduceMotion: reduceMotion
                )
                .frame(width: metrics.column, height: metrics.height)
                .transaction { if reduceMotion { $0.animation = nil } }
                if let side {
                    ZStack {
                        switch side {
                        case .lyrics: LyricsPane(large: true).transition(.opacity)
                        case .queue: QueuePane(floating: true).transition(.opacity)
                        case .jam: JamPane().transition(.opacity)
                        case .panels: panels(track).transition(.opacity)
                        }
                    }
                    // Switching panes crossfades in place; showing or hiding the column slides
                    // it with the artwork's resize.
                    .animation(.easeInOut(duration: 0.2), value: side)
                    .frame(width: metrics.column, height: metrics.height)
                    .transition(reduceMotion ? .opacity : .move(edge: .trailing).combined(with: .opacity))
                }
            }
            .padding(.horizontal, metrics.margin)
            .padding(.top, Metrics.top)
            .padding(.bottom, Metrics.bottom)
            .frame(width: proxy.size.width, height: proxy.size.height)
        }
        .overlay {
            NowPlayingControls(
                side: $shell.nowPlayingSide,
                separateWindow: separateWindow,
                hasJam: hasJam,
                hasPanels: hasPanels
            )
            .padding(.horizontal, 16)
            .padding(.vertical, Metrics.controlInset)
        }
        .environment(\.colorScheme, .dark)
        .environment(\.glassTint, nil)
        .environment(\.artworkAccent, nil)
        .environment(\.themeColors, [:])
        .tint(.white)
        .background {
            FullScreenToolbarPassThrough(active: fullScreen && (separateWindow || shell.fullPlayer))
                .allowsHitTesting(false)
                .accessibilityHidden(true)
            CoverWash(ref: artwork, animate: daemon.playing && !reduceMotion)
                .ignoresSafeArea()
                .allowsHitTesting(false)
                .accessibilityHidden(true)
            AudioVisualizer(active: daemon.playing && !reduceMotion)
                .ignoresSafeArea()
                .allowsHitTesting(false)
                .accessibilityHidden(true)
            PointerShield()
                .ignoresSafeArea()
                .accessibilityHidden(true)
        }
        .ignoresSafeArea(.all)
        .animation(Self.motion(reduced: reduceMotion), value: side)
    }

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

/// Takes the clicks and scrolls nothing in front of it wants, so they do not reach the page behind.
/// The window can still be dragged by it.
private struct PointerShield: NSViewRepresentable {
    func makeNSView(context: Context) -> Shield { Shield() }
    func updateNSView(_ view: Shield, context: Context) {}

    final class Shield: NSView {
        override var mouseDownCanMoveWindow: Bool { true }
        override func mouseDown(with event: NSEvent) {}
        override func rightMouseDown(with event: NSEvent) {}
        override func otherMouseDown(with event: NSEvent) {}
        override func scrollWheel(with event: NSEvent) {}
    }
}

/// Sizes the cover from the window, so it fills its half on a large window and the controls
/// under it still fit on the smallest one.
private struct Metrics {
    /// Keeps the artwork clear of the window controls and volume slider.
    static let controlInset: CGFloat = 10
    static let controlHeight: CGFloat = 36
    static let top: CGFloat = 58
    static let bottom: CGFloat = 54
    /// Everything stacked under the cover: info (up to 4 lines), seek bar, transport and the gaps between them.
    static let chrome: CGFloat = 24 + 86 + 16 + 38 + 12 + 64

    let margin: CGFloat
    let gap: CGFloat
    let column: CGFloat
    let height: CGFloat
    let cover: CGFloat

    init(size: CGSize, split: Bool) {
        margin = min(max(size.width * 0.045, 36), 72)
        let width = max(size.width - margin * 2, 1)
        height = max(size.height - Self.top - Self.bottom, 1)
        gap = split ? min(max(width * 0.05, 32), 80) : 0
        column = split ? (width - gap) / 2 : width
        let room = height - Self.chrome
        let across = split ? column * 0.86 : min(column * 0.6, 760)
        cover = max(min(across, room), 200).rounded()
    }
}

/// The cover with the song, seek bar, and transport under it, all aligned to the cover's edges.
private struct PlayerColumn: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @Environment(\.openWindow) private var openWindow
    let track: Track?
    let artwork: Kopuz_V1_ArtworkRef?
    let metrics: Metrics
    let separateWindow: Bool
    let reduceMotion: Bool

    /// A video gets the cover's height, so the controls under it stay where they are.
    var body: some View {
        let cover = metrics.cover
        // The transport needs about 260pt; below that the text runs a little past the cover.
        let width = max(cover, 260)
        let isVideo = daemon.capabilities.musicVideos && track?.cut == .video
        VStack(spacing: 0) {
            ZStack {
                if isVideo, let track {
                    MusicVideo(key: track.key, bounds: CGSize(width: width, height: cover), artwork: artwork)
                        .id(track.key)
                } else {
                    Artwork(ref: artwork, hq: true, size: cover)
                        .cover(cover, radius: min(max(cover * 0.025, 10), 16))
                        .scaleEffect(daemon.playing ? 1 : 0.95)
                        .animation(reduceMotion ? nil : .spring(duration: 0.45, bounce: 0.2), value: daemon.playing)
                }
            }
            .frame(width: width, height: cover)
            .pictureMenu(artwork, name: track.map { "\($0.artist) - \($0.title)" } ?? "") {
                if let track = daemon.track { TrackMenu(track: track, play: nil) }
            }
            .shadow(color: .black.opacity(0.35), radius: 18, y: 8)
            .padding(.bottom, 24)
            info
                .frame(minHeight: 48)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.bottom, 16)
            LargeSeekBar()
                .frame(height: 38)
                .padding(.bottom, 12)
            Transport(modes: true, size: .large)
                .frame(height: 64)
        }
        .frame(width: width)
    }

    private func navigate(_ action: () -> Void) {
        if separateWindow { openWindow(id: "main") }
        action()
    }

    private var info: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(track?.title ?? String(localized: "Not Playing"))
                    .font(.system(size: cover >= 380 ? 20 : 17, weight: .semibold))
                    .lineLimit(1)
                    .truncationMode(.tail)
                if let track {
                    ArtistLinks(track: track) { route in navigate { shell.open(route) } }
                        .font(.system(size: cover >= 380 ? 17 : 15))
                        .foregroundStyle(.white.opacity(0.78))
                        .tint(.white.opacity(0.78))
                        .lineLimit(1)
                        .truncationMode(.tail)
                        .help(track.artist)
                    if !track.albumID.isEmpty, !track.album.isEmpty {
                        Button(track.album) { navigate { shell.openAlbum(of: track) } }
                            .buttonStyle(.plain)
                            .font(.system(size: cover >= 380 ? 15 : 13))
                            .foregroundStyle(.white.opacity(0.64))
                            .lineLimit(1)
                            .truncationMode(.tail)
                            .help("Go to Album")
                    }
                    if let from = shell.playingFrom, from.route != .album(id: track.albumID, title: track.album) {
                        Button("\(fluent("playing_from")) \(from.name)") { navigate { shell.open(from.route) } }
                            .buttonStyle(.plain)
                            .font(.system(size: cover >= 380 ? 13 : 12))
                            .foregroundStyle(.white.opacity(0.56))
                            .lineLimit(1)
                            .truncationMode(.tail)
                    }
                }
            }
            .foregroundStyle(.white)
            .frame(maxWidth: .infinity, alignment: .leading)
            if let track {
                ActivePlaybackBadge(inPlayer: true)
                    .fixedSize()
                FavoriteButton(key: track.key, favorite: daemon.isFavorite(track.key), size: 30, circle: true)
                    .font(.system(size: 13, weight: .semibold))
                    .fixedSize()
                Menu {
                    TrackMenu(track: track, play: nil)
                    Divider()
                    PlaybackOptions(inPlayer: true, showIntegrations: false)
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
    @Binding var side: Pane?
    let separateWindow: Bool
    let hasJam: Bool
    let hasPanels: Bool
    @Environment(\.dismissWindow) private var dismissWindow
    @Environment(\.openWindow) private var openWindow
    @State private var windowButtonInset: CGFloat = 0
    @Environment(\.windowIsFullScreen) private var fullScreen
    @Environment(\.layoutDirection) private var direction

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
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
                .buttonStyle(CircleGlyphButtonStyle(size: 32, tone: .onGlass))
                .padding(2)
                .glassCapsule()
                Spacer(minLength: 8)
                HStack(spacing: 6) {
                    AudioOutputMenu(height: 32, idle: .primary)
                    Divider().frame(height: 16)
                    VolumeRow().frame(width: 152)
                }
                .padding(.leading, 4)
                .padding(.trailing, 10)
                .frame(height: Metrics.controlHeight)
                .glassCapsule()
            }
            .padding(direction == .leftToRight ? .leading : .trailing, windowButtonInset)
            .overlay(alignment: .center) {
                CutPicker()
            }
            .background {
                WindowButtonInset(inset: $windowButtonInset, fullScreen: fullScreen, leadingMargin: 16)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
            Spacer()
            HStack(spacing: 2) {
                ForEach(panes) { pane in
                    toggle(pane)
                        .buttonStyle(CircleGlyphButtonStyle(
                            size: 32,
                            tone: .onGlass,
                            lit: side == pane ? .soft : nil
                        ))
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

    private func close() {
        if separateWindow { dismissWindow(id: "presentation") }
        else { shell.fullPlayer = false }
    }

    private var panes: [Pane] {
        var list: [Pane] = [.lyrics, .queue]
        if hasJam { list.append(.jam) }
        if hasPanels { list.append(.panels) }
        return list
    }

    private func toggle(_ pane: Pane) -> some View {
        Button(pane.title, systemImage: pane == .lyrics ? "quote.bubble.fill" : pane.symbol) {
            side = side == pane ? nil : pane
        }
        .help(side == pane ? "Hide \(pane.title)" : "Show \(pane.title)")
        .accessibilityAddTraits(side == pane ? .isSelected : [])
    }
}

private struct LargeSeekBar: View {
    private var daemon: Daemon { .shared }
    @State private var scrub: Double?

    var body: some View {
        let duration = daemon.duration
        let position = scrub ?? daemon.position()
        let hasTrack = daemon.track != nil
        VStack(spacing: 2) {
            Scrubber(
                label: "Position",
                value: duration > 0 ? position / duration : 0,
                rate: scrub == nil && daemon.advancing && duration > 0 ? daemon.speed / duration : 0,
                thickness: 5,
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
            .frame(height: 20)
            .disabled(duration <= 0 || daemon.track?.seekable == false)
            IsolatedPlayheadClock(
                mode: .elapsedAndRemaining,
                scrub: scrub,
                inView: Shell.shared.onScreen,
                fontSize: 11,
                weight: .medium,
                color: Color.white.opacity(0.6),
                visible: hasTrack
            )
            .frame(height: 14)
        }
        .onChange(of: daemon.track?.key) { scrub = nil }
    }
}

private struct VolumeRow: View {
    private var daemon: Daemon { .shared }

    var body: some View {
        HStack(spacing: 8) {
            Button(
                daemon.muted ? "Unmute" : "Mute",
                systemImage: daemon.muted || daemon.volume == 0 ? "speaker.slash.fill" : "speaker.fill"
            ) {
                daemon.toggleMute()
            }
            .buttonStyle(.plain)
            .labelStyle(.iconOnly)
            .frame(width: 18, height: 24)
            .contentShape(.rect)
            .contentTransition(.symbolEffect(.replace))
            .help(daemon.muted ? "Unmute" : "Mute")
            Scrubber(
                label: "Volume",
                value: Double(daemon.muted ? 0 : daemon.volume),
                accessibilityValueText: daemon.muted ? "Muted" : "\(Int((Double(daemon.volume) * 100).rounded()))%",
                change: { daemon.setVolume(Float($0)) },
                commit: { daemon.setVolume(Float($0)) },
                step: { delta in
                    daemon.setVolume(Float(min(max(Double(daemon.muted ? 0 : daemon.volume) + delta * 0.05, 0), 1)))
                }
            )
            .frame(height: 20)
            Image(systemName: "speaker.wave.3.fill")
                .frame(width: 20)
                .accessibilityHidden(true)
        }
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

    private final class PaletteEntry: NSObject {
        let colors: [Color]
        init(_ colors: [Color]) { self.colors = colors }
    }

    @MainActor private static let cache: NSCache<NSString, PaletteEntry> = {
        let cache = NSCache<NSString, PaletteEntry>()
        cache.countLimit = 128
        return cache
    }()
    private static let fallback = Array(repeating: Color(white: 0.16), count: 16)

    init(ref: Kopuz_V1_ArtworkRef?, animate: Bool) {
        self.ref = ref
        self.animate = animate
        let initial = ref.flatMap { Self.cache.object(forKey: Self.cacheKey(for: $0))?.colors }
        _colors = State(initialValue: initial ?? Self.fallback)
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
            LinearGradient(colors: [.black.opacity(0.22), .black.opacity(0.44)], startPoint: .top, endPoint: .bottom)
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
            let key = Self.cacheKey(for: ref)
            if let cached = Self.cache.object(forKey: key) {
                colors = cached.colors
                return
            }
            guard let image = await ArtworkStore.shared.image(for: ref, hq: false, pixels: 64, scale: 1, api: Daemon.shared.api),
                  let sampled = Self.sample(image) else {
                if !Task.isCancelled { colors = Self.fallback }
                return
            }
            Self.cache.setObject(PaletteEntry(sampled), forKey: key)
            colors = sampled
        }
    }

    private static func cacheKey(for ref: Kopuz_V1_ArtworkRef) -> NSString {
        let target: String = switch ref.target.entity {
        case .track(let key): "t:" + key
        case .album(let id): "a:" + id
        case .playlist(let id): "p:" + id
        case .catalog(let id): "c:" + id
        case .station(let id): "s:" + id
        case .artistKey(let key): "r:" + key
        case .account(let id): "u:" + id
        case nil: "-"
        }
        return "\(target)|\(ref.version)" as NSString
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
    nonisolated static func sample(_ image: NSImage) -> [Color]? {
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
                brightness: min(max(brightness, 0.14), 0.55)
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
    @State private var saving = false
    @State private var error: String?
    @State private var task: Task<Void, Never>?
    @FocusState private var focused: Bool

    var body: some View {
        SheetScaffold(
            title: title,
            subtitle: subtitle,
            error: error,
            busy: saving,
            width: 380,
            height: subtitle == nil ? 184 : 204
        ) {
            VStack(alignment: .leading, spacing: 10) {
                TextField("Name", text: $name, prompt: Text("Playlist Name"))
                    .textFieldStyle(.roundedBorder)
                    .labelsHidden()
                    .focused($focused)
                    .onSubmit(submit)
            }
            .padding(18)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
        } actions: {
            if saving {
                ProgressView().controlSize(.small)
            }
            Button("Cancel", role: .cancel) {
                task?.cancel()
                dismiss()
            }
            .keyboardShortcut(.cancelAction)
            Button(isNew ? "Create" : "Rename", action: submit)
                .keyboardShortcut(.defaultAction)
                .disabled(!canSubmit)
        }
        .onExitCommand {
            guard !saving else { return }
            task?.cancel()
            dismiss()
        }
        .onAppear {
            if case .rename(let playlist) = prompt { name = playlist.name }
            focused = true
        }
        .onDisappear { task?.cancel() }
    }

    private var isNew: Bool {
        if case .newPlaylist = prompt { return true }
        return false
    }

    private var title: LocalizedStringKey {
        switch prompt {
        case .newPlaylist: "New Playlist"
        case .rename: "Rename Playlist"
        }
    }

    private var subtitle: String? {
        switch prompt {
        case .newPlaylist(let tracks) where !tracks.isEmpty:
            String(localized: "Includes \(counted(tracks.count, "song"))")
        case .newPlaylist, .rename:
            nil
        }
    }

    private var trimmed: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var canSubmit: Bool {
        guard !saving, !trimmed.isEmpty else { return false }
        if case .rename(let playlist) = prompt {
            return trimmed != playlist.name
        }
        return true
    }

    private func submit() {
        guard canSubmit else { return }
        guard let api = daemon.api else {
            error = fluent("daemon_unreachable")
            return
        }
        let value = trimmed
        saving = true
        error = nil
        task = Task {
            defer { saving = false }
            do {
                switch prompt {
                case .newPlaylist(let tracks):
                    _ = try await api.createPlaylist(.with {
                        $0.name = value
                        $0.keys = tracks.map(\.key)
                    })
                case .rename(let playlist):
                    _ = try await api.renamePlaylist(.with {
                        $0.id = playlist.id
                        $0.name = value
                    })
                }
                guard !Task.isCancelled else { return }
                await daemon.loadPlaylists()
                dismiss()
            } catch {
                if !Task.isCancelled { self.error = Daemon.describe(error) }
            }
        }
    }
}

/// The daemon's latest notice as a capsule over the player bar.
struct NoticeToast: View {
    @Environment(\.themeColors) private var colors
    let notice: Notice

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: symbol)
                .foregroundStyle(tint)
                .font(.system(size: 14, weight: .semibold))
                .accessibilityHidden(true)
            Text(notice.text)
                .lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)
            if let undo = notice.undo {
                Button(fluent("undo")) {
                    undo()
                    Daemon.shared.notice = nil
                }
                .buttonStyle(.link)
                .fixedSize()
                .padding(.leading, 6)
            }
        }
        .font(.callout.weight(.medium))
        .padding(.leading, 14)
        .padding(.trailing, 18)
        .padding(.vertical, 10)
        .glassCapsule()
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.updatesFrequently)
    }

    private var symbol: String {
        switch notice.level {
        case .error: "exclamationmark.octagon.fill"
        case .warning: "exclamationmark.triangle.fill"
        default: "info.circle.fill"
        }
    }

    private var tint: AnyShapeStyle {
        switch notice.level {
        case .error: AnyShapeStyle(colors["danger"] ?? .red)
        case .warning: AnyShapeStyle(.orange)
        default: AnyShapeStyle(.tint)
        }
    }
}
