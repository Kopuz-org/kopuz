import ImageIO
import SwiftUI
import UniformTypeIdentifiers

enum MotionSetting: String {
    case full, reduced, off

    var durationScale: Double {
        switch self {
        case .full: 1
        case .reduced: 0.4
        case .off: 0
        }
    }

    func adjusted(_ animation: Animation?) -> Animation? {
        switch self {
        case .full: animation
        case .reduced: animation?.speed(1 / durationScale)
        case .off: nil
        }
    }
}

enum ArtworkAccent: String {
    case on, sheet, off
}

enum AmbientLight: String {
    case glow, full, off
}

struct InterfaceEffects: View {
    @WindowSetting("appearance.motion") private var motion = MotionSetting.full
    @Environment(\.accessibilityReduceMotion) private var systemReduced

    var body: some View {
        @Bindable var window = Preferences.shared.window
        Section(fluent("mac_effects")) {
            Picker(fluent("interface_motion"), selection: $motion) {
                Text(fluent("interface_motion_full")).tag(MotionSetting.full)
                Text(fluent("interface_motion_reduced")).tag(MotionSetting.reduced)
                Text(fluent("interface_motion_off")).tag(MotionSetting.off)
            }
            .settingTarget("motion")
            if systemReduced {
                Text(fluent("mac_reduce_motion_is_on_in_system_settings")).foregroundStyle(.secondary)
            }
            if Preferences.shared.config.reduceAnimations {
                Text(fluent("mac_reduce_animations_in_general_overrides_this")).foregroundStyle(.secondary)
            }
            Picker(Strings.label("interface_accent", "Accent from Artwork"), selection: $window.artworkAccent) {
                Text(fluent("interface_accent_on")).tag(ArtworkAccent.on)
                Text(Strings.label("interface_accent_sheet", "Now Playing Only")).tag(ArtworkAccent.sheet)
                Text(fluent("interface_accent_off")).tag(ArtworkAccent.off)
            }
            .settingTarget("artworkAccent")
            if window.artworkAccent == .on {
                Picker(Strings.label("interface_ambient", "Ambient Light"), selection: $window.ambient) {
                    Text(fluent("interface_ambient_glow")).tag(AmbientLight.glow)
                    Text(fluent("interface_ambient_full")).tag(AmbientLight.full)
                    Text(fluent("interface_ambient_off")).tag(AmbientLight.off)
                }
            }
        }
    }
}

extension View {
    /// Only app-authored animation curves use the motion preference. Native controls
    /// retain AppKit's own response to clicks and the system Reduce Motion setting.
    @MainActor func appAnimation<V: Equatable>(_ animation: Animation?, value: V) -> some View {
        self.animation(Preferences.shared.window.motion.adjusted(animation), value: value)
    }
}

@MainActor
func withAppAnimation<Result>(_ animation: Animation?, _ body: () -> Result) -> Result {
    withAnimation(Preferences.shared.window.motion.adjusted(animation), body)
}

/// Keep the animation scoped to the tint. A transaction on the window would
/// also animate list updates and changes to the toolbar.
struct ArtworkTint: ViewModifier {
    let accent: Color?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        let motion = Preferences.shared.window.motion
        content.animation(reduceMotion ? nil : motion.adjusted(.easeInOut(duration: 0.6))) {
            $0.tint(accent)
        }
    }
}

/// Now Playing uses a dark surface even when the library theme is light.
struct NowPlayingAccent: ViewModifier {
    @Environment(\.windowTheme) private var theme
    @Environment(\.colorSchemeContrast) private var contrast
    @State private var accent: Color?

    func body(content: Content) -> some View {
        let enabled = Preferences.shared.window.artworkAccent != .off && contrast != .increased
        let artwork = enabled ? Daemon.shared.playingArtwork : nil
        let resolved = theme.wearing(artwork == nil ? nil : accent, on: .black)
        content
            .environment(\.windowTheme, resolved)
            .modifier(ArtworkTint(accent: resolved.colors["accent"]))
            .task(id: artwork) {
                guard let artwork else { accent = nil; return }
                let image = await ArtworkStore.shared.image(for: artwork, hq: false, pixels: 64, scale: 1, api: Daemon.shared.api)
                guard !Task.isCancelled else { return }
                let samples = image.flatMap { CoverWash.sample($0, raw: true) } ?? []
                accent = ThemeColors.artworkAccent(samples, scheme: .dark)
            }
    }
}

struct BackdropSettings: View {
    private var prefs: Preferences { .shared }
    @State private var choosing = false
    @State private var error: String?

    var body: some View {
        let config = prefs.config
        Section(fluent("mac_window_background")) {
            Toggle(fluent("mac_use_playing_cover"), isOn: prefs.binding(\.coverArtBackground) { .coverArtBackground($0) })
                .setting(.coverArtBackground)
            LabeledContent(fluent("mac_custom_image")) {
                HStack {
                    if !config.customBackgroundPath.isEmpty {
                        Text(config.customBackgroundPath).lineLimit(1).truncationMode(.middle)
                            .help(config.customBackgroundPath)
                        Button(fluent("remove")) { prefs.edit(.customBackgroundPath("")) }
                    }
                    Button(fluent("choose_image") + "…") { choosing = true }
                }
            }
            .setting(.customBackgroundPath)
            if let error { Text(error).foregroundStyle(.red) }
            if config.coverArtBackground || !config.customBackgroundPath.isEmpty {
                BackgroundLevel(title: fluent("mac_darkening"), unit: "%", maximum: 95,
                                value: config.coverArtDarkening) { prefs.edit(.coverArtDarkening($0)) }
                    .setting(.coverArtDarkening)
                BackgroundLevel(title: fluent("mac_blur"), unit: " px", maximum: 100,
                                value: config.coverArtBlur) { prefs.edit(.coverArtBlur($0)) }
                    .setting(.coverArtBlur)
            }
        }
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.image]) { result in
            do {
                let url = try result.get()
                guard CGImageSourceCreateWithURL(url as CFURL, nil) != nil else { throw CocoaError(.fileReadCorruptFile) }
                error = nil
                prefs.edit(.customBackgroundPath(url.path))
            } catch { self.error = error.localizedDescription }
        }
    }
}

private struct BackgroundLevel: View {
    let title: String
    let unit: String
    let maximum: Double
    let value: UInt32
    let save: (UInt32) -> Void
    @State private var dragging: Double?
    @State private var tracking = false

    var body: some View {
        let shown = dragging ?? Double(value)
        LabeledContent(title) {
            Slider(value: Binding(get: { shown }, set: { next in
                if tracking { dragging = next } else { save(UInt32(next)) }
            }), in: 0...maximum, step: 5) { editing in
                tracking = editing
                if !editing, let dragging {
                    save(UInt32(dragging))
                    self.dragging = nil
                }
            }
            .accessibilityLabel(title)
            .accessibilityValue(Text("\(Int(shown))\(unit)"))
            Text("\(Int(shown))\(unit)").monospacedDigit().frame(minWidth: 56, alignment: .trailing)
        }
    }
}

struct WindowBackdrop: Equatable {
    var cover = false
    var path = ""
    var darkening: UInt32 = 60
    var blur: UInt32 = 0

    var opacity: Double { 1 - Double(min(95, darkening)) / 100 }
    var radius: Double { Double(min(100, blur)) }
}

struct BackgroundImage: View {
    let options: WindowBackdrop
    @State private var file: CGImage?

    var body: some View {
        Color.clear.overlay {
            if let file, !options.path.isEmpty {
                Image(decorative: file, scale: 1).resizable().scaledToFill()
            } else if options.cover {
                Artwork(ref: Daemon.shared.playingArtwork, hq: true, showsPlaceholder: false)
            }
        }
        .blur(radius: options.radius)
        .clipped()
        .opacity(options.opacity)
        .task(id: options.path) {
            file = nil
            guard !options.path.isEmpty else { return }
            let image = await Self.thumbnail(options.path)
            if !Task.isCancelled { file = image }
        }
    }

    @concurrent nonisolated static func thumbnail(_ path: String) async -> CGImage? {
        guard let source = CGImageSourceCreateWithURL(URL(filePath: path) as CFURL, nil) else { return nil }
        return CGImageSourceCreateThumbnailAtIndex(source, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceThumbnailMaxPixelSize: 2048,
            kCGImageSourceCreateThumbnailWithTransform: true,
        ] as CFDictionary)
    }
}
