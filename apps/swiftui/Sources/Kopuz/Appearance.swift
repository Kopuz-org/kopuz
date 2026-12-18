import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

enum ThemeColors {
    typealias Variables = [String: String]
    static let keys = [
        "bg", "raised", "surface", "text", "text-muted", "accent", "accent-soft",
        "accent-alt", "accent-deep", "highlight", "highlight-dark", "progress", "danger",
    ]

    // In the order of apps/kopuz/crates/theme/src/palettes.rs, one color per key above.
    static let builtIns: [(id: String, vars: Variables)] = [
        ("default", "000000 171717 64748b ffffff 94a3b8 d9842f e8a866 b86a22 3a2410 cf7a3a a85f28 22c55e f87171"),
        ("amoled", "000000 000000 6b6b6b ffffff a3a3a3 d9842f e8a866 b86a22 1c1206 cf7a3a a85f28 22c55e f87171"),
        ("gruvbox", "1d2021 282828 7c6f64 d4be98 a89984 7daea3 89b482 d3869b 1b1b1b d3869b b16286 a9b665 ea6962"),
        ("gruvbox-classic", "282828 3c3836 665c54 ebdbb2 aea08d 458588 83a598 fabd2f 1d2021 d3869b b16286 b8bb26 fb4934"),
        ("gruvbox-dark-soft", "32302f 3c3836 7c6f64 fbf1c7 aea08d 83a598 8ec07c 458588 3c3836 d3869b b16286 b8bb26 fb4934"),
        ("dracula", "282a36 21222c 44475a f8f8f2 8390b7 bd93f9 caa7fc bd93f9 191a21 ff79c6 ff79c6 50fa7b ff5555"),
        ("nord", "2e3440 3b4252 4c566a d8dee9 97b1cb 88c0d0 8fbcbb 5e81ac 242933 b48ead a3799d a3be8c bf616a"),
        ("catppuccin", "1e1e2e 181825 585b70 cdd6f4 bac2de 89b4fa 89dceb 7287fd 11111b cba6f7 b4befe a6e3a1 f38ba8"),
        ("ef-night", "000e17 1a202b 3a4a66 afbcbf 7787a4 379cf6 6fafff 6a88ff 000810 af8aff d570af 1fa526 ef656a"),
        ("ayu-dark", "0a0e14 0d1017 3d424d b3b1ad 747d88 39bae6 59c2ff 59c2ff 050810 d2a6ff c7a1eb c2d94c f07178"),
        ("ayu-mirage", "1f2430 242936 3e4b59 cbccc6 87909f 5ccfe6 73d0ff 73d0ff 171b24 d4bfff c7a1eb bae67e f28779"),
        ("vague", "141415 1c1c24 333738 cdcdcd 82829b 6e94b2 7e98e8 90a0b5 0e0e0f bb9dbd aeaed1 7fa563 d8647e"),
        ("onedarkpro", "282c34 21252b 3e4452 abb2bf 8f939b 61afef 61afef 528bcc 1e2127 c678dd b15fcf 98c379 e06c75"),
        ("osmium", "14131e 1f1d2d 353553 c8d5f1 949bb9 b0a8eb 9abfe8 9abfe8 0e0d16 d9a1e8 b0a8eb c9de96 e55376"),
        ("kanagawa-dragon", "181616 1d1c19 393836 c5c9c5 a6a69c 949fb5 8ba4b0 8992a7 0d0c0c a292a3 8992a7 87a987 c4746e"),
        ("everforest", "272e33 2d353b 414b50 d3c6aa 949f97 7fbbb3 7fbbb3 83c092 1e2326 d699b6 c48da6 a7c080 e67e80"),
        ("rosepine", "191724 1f1d2e 403d52 e0def4 908caa 31748f c4a7e7 c4a7e7 110f1c c4a7e7 31748f 9ccfd8 eb6f92"),
        ("kettek16", "090909 1d1f21 bbbbbb fef638 dddddd 33bbee 66ccee 0077bb 1d1f21 ee3377 aa3377 009988 ee6677"),
        ("flexoki", "100f0f 1c1b1a 575653 cecdc3 878580 3aa99f 5abdac 4385be 100f0f 8b7ec8 5e409d 879a39 d14d41"),
        ("default-light", "f8fafc f1f5f9 cbd5e1 1e293b 475569 4f46e5 6366f1 4338ca e8eaf0 7c3aed 6d28d9 16a34a ef4444"),
        ("catppuccin-latte", "eff1f5 e6e9ef bcc0cc 4c4f69 65687d 1e66f5 209fb5 1e66f5 dce0e8 8839ef 7c2ee0 40a02b d20f39"),
        ("rosepine-dawn", "faf4ed fffaf3 cecacd 575279 6e6a86 286983 286983 9076c4 f2e9e1 9076c4 7c5ead 569486 b4637a"),
        ("everforest-light", "fdf6e3 f8f0dc d4cfc4 5c6a72 637162 3a94c5 35a77c 3a94c5 f4f0d9 df69ba c55ba4 8da101 f85552"),
        ("ayu-light", "fafafa f3f3f3 d8d8d8 5c6166 697079 399ee6 55b4d4 399ee6 f0f0f0 a37acc 9063b8 86b300 f07171"),
        ("one-light", "fafafa f0f0f0 d3d5db 383a42 696c77 4078f2 0184bc 4078f2 ecedf0 a626a4 9118a1 50a14f e45649"),
        ("gruvbox-light", "f2e5bc f9f5d7 d5c4a1 3c3836 665c54 458588 076678 458588 ebdbb2 8f3f71 b16286 79740e cc241d"),
        ("flexoki-light", "fffcf0 f2f0e5 cecdc3 100f0f 575653 24837b 3aa99f 205ea6 e6e4d9 5e409d 4f3685 66800b af3029"),
    ].map { id, colors in
        (id, Dictionary(uniqueKeysWithValues: zip(keys, colors.split(separator: " ").map { "#" + $0 })))
    }

    static func background(for config: Kopuz_V1_Config, live: Variables) -> String? {
        switch config.theme {
        // "default" is what the daemon reports before anyone picks a theme, and its GPUI palette
        // is pure black: here it means the Mac's own appearance.
        case "", "system", "default", "album-art": return nil
        case "live": return live["bg"]
        case "default-dark": return builtIns[0].vars["bg"]
        default:
            return config.customThemes[config.theme]?.vars["bg"]
                ?? builtIns.first { $0.id == config.theme }?.vars["bg"]
        }
    }

    static func vars(for config: Kopuz_V1_Config) -> Variables {
        let base = builtIns[0].vars
        if let custom = config.customThemes[config.theme] {
            return base.merging(custom.vars) { _, new in new }
        }
        return builtIns.first { $0.id == config.theme }?.vars ?? base
    }

    static func parse(_ data: Data) throws -> Variables {
        guard let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw CocoaError(.fileReadCorruptFile)
        }
        var raw = object["vars"] as? Variables ?? object.compactMapValues { $0 as? String }
        if let colors = object["colors"] as? Variables, let special = object["special"] as? Variables {
            let indices = [0, 0, 7, 0, 8, 4, 12, 6, 0, 13, 5, 2, 1]
            for (key, index) in zip(keys, indices) { raw[key] = colors["color\(index)"] }
            raw["bg"] = special["background"]
            raw["text"] = special["foreground"]
        }
        let vars = raw.filter { keys.contains($0.key) }.compactMapValues { normalizedHex($0) }
        guard !vars.isEmpty else { throw CocoaError(.fileReadCorruptFile) }
        return vars
    }

    static func readLive(path: String, since last: Date?) async -> (Date, Variables)? {
        let url = liveURL(path)
        guard let modified = try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate,
              modified != last, let vars = try? parse(Data(contentsOf: url)) else { return nil }
        return (modified, vars)
    }

    static func liveURL(_ path: String) -> URL {
        if !path.isEmpty { return URL(filePath: (path as NSString).expandingTildeInPath) }
        let matugen = URL.applicationSupportDirectory.appending(path: "moe.kopuz.kopuz/matugen.json")
        let cache = ProcessInfo.processInfo.environment["XDG_CACHE_HOME"] ?? NSHomeDirectory() + "/.cache"
        let wal = URL(filePath: cache).appending(path: "wal/colors.json")
        return !FileManager.default.fileExists(atPath: matugen.path) && FileManager.default.fileExists(atPath: wal.path)
            ? wal : matugen
    }

    /// HCT chroma is CAM16 chroma. The matrix combines linear sRGB to XYZ,
    /// cone responses and adaptation in the reference D65 viewing conditions.
    static func chroma(_ color: Color) -> Double {
        let rgb = color.resolve(in: EnvironmentValues())
        let red = Double(rgb.linearRed), green = Double(rgb.linearGreen), blue = Double(rgb.linearBlue)
        func response(_ r: Double, _ g: Double, _ b: Double) -> Double {
            let channel = pow(max(0, r * red + g * green + b * blue), 0.42)
            return 400 * channel / (channel + 27.13)
        }
        let r = response(0.120083357, 0.238969449, 0.027957429)
        let g = response(0.058910867, 0.297855026, 0.032706661)
        let b = response(0.010146692, 0.053642144, 0.329794018)
        let x = (11 * r - 12 * g + b) / 11
        let y = (r + g - 2 * b) / 9
        let hue = (cos(atan2(y, x) + 2) + 3.8) / 4
        let lightness = pow((2 * r + g + b / 20) * 0.033918791, 0.658663501)
        let t = (50000.0 / 13) * hue * 1.01691918 * hypot(x, y) / (r + g + 1.05 * b + 0.305)
        return pow(t, 0.9) * 0.883452567 * lightness
    }

    static func artworkAccent(_ samples: [Color], scheme: ColorScheme) -> Color? {
        let colors = samples.map { (color: $0, chroma: chroma($0)) }
        guard let sample = colors.max(by: { $0.chroma < $1.chroma }), sample.chroma >= 15,
              let vivid = NSColor(sample.color).usingColorSpace(.sRGB) else { return nil }
        let saturation = max(0.62, vivid.saturationComponent)
        let accent = Color(hue: vivid.hueComponent, saturation: min(saturation, scheme == .dark ? 0.66 : 0.94),
                           brightness: scheme == .dark ? 0.96 : 0.55)
        // Equal HSB brightness can give blue and yellow very different contrast.
        // Mix in linear light so small labels stay legible over the cover wash.
        let level = luminance(accent)
        let target = scheme == .dark ? max(level, 0.42) : min(level, 0.13)
        return adjusting(accent, from: level, to: target)
    }

    private static func adjusting(_ ink: Color, from level: CGFloat, to target: CGFloat) -> Color {
        guard level != target else { return ink }
        let rgb = ink.resolve(in: EnvironmentValues())
        func component(_ c: Float) -> Double {
            if target < level { return Double(c) * target / level }
            return 1 - (1 - Double(c)) * (1 - target) / (1 - level)
        }
        return Color(.sRGBLinear, red: component(rgb.linearRed), green: component(rgb.linearGreen), blue: component(rgb.linearBlue))
    }

    static func surface(of accent: Color, scheme: ColorScheme) -> Color? {
        guard let rgb = NSColor(accent).usingColorSpace(.sRGB) else { return nil }
        return Color(hue: rgb.hueComponent, saturation: min(rgb.saturationComponent, 0.45),
                     brightness: scheme == .dark ? 0.3 : 0.92)
    }

    static func scheme(_ color: Color) -> ColorScheme {
        luminance(color) > 0.179 ? .light : .dark
    }

    static func luminance(_ color: Color) -> CGFloat {
        guard let rgb = NSColor(color).usingColorSpace(.sRGB) else { return 0 }
        func linear(_ value: CGFloat) -> CGFloat {
            value <= 0.04045 ? value / 12.92 : pow((value + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * linear(rgb.redComponent)
            + 0.7152 * linear(rgb.greenComponent) + 0.0722 * linear(rgb.blueComponent)
    }

    static func hex(_ color: Color) -> String {
        guard let rgb = NSColor(color).usingColorSpace(.sRGB) else { return "#000000" }
        let values = [rgb.redComponent, rgb.greenComponent, rgb.blueComponent]
        return "#" + values.map { String(format: "%02x", UInt8(clamping: Int(($0 * 255).rounded()))) }.joined()
    }
}

struct AppLanguage: ViewModifier {
    func body(content: Content) -> some View {
        let saved = Preferences.shared.window.language
        let locale = saved.isEmpty || saved == "auto" ? Locale.autoupdatingCurrent : Strings.locale
        content
            .environment(\.locale, locale)
            .environment(\.layoutDirection, fluent("is_rtl") == "true" ? .rightToLeft : .leftToRight)
    }
}

/// Each property is observed independently. Saving an unrelated setting must not invalidate
/// the window, the player bar or each visible row through the full config snapshot.
@MainActor
@Observable
final class WindowPreferences {
    private(set) var language = ""
    private var forceReduced = false
    private let motionChoice = WindowSetting(wrappedValue: MotionSetting.full, "appearance.motion")
    private let accentChoice = WindowSetting(wrappedValue: "", "appearance.artworkAccent")
    private let ambientChoice = WindowSetting(wrappedValue: "", "appearance.ambient")

    var ambient: AmbientLight {
        get { AmbientLight(rawValue: ambientChoice.wrappedValue) ?? (usesArtwork ? .full : .glow) }
        set { ambientChoice.wrappedValue = newValue.rawValue }
    }

    var motion: MotionSetting { forceReduced ? .off : motionChoice.wrappedValue }
    var reduceAnimations: Bool { motion == .off }
    var artworkAccent: ArtworkAccent {
        // Preserve the selected desktop theme until the user explicitly enables recoloring.
        get { ArtworkAccent(rawValue: accentChoice.wrappedValue) ?? (usesArtwork ? .on : .sheet) }
        set { accentChoice.wrappedValue = newValue.rawValue }
    }

    private(set) var showRowImages = false
    private(set) var showSourceToggle = true
    private(set) var playerBarAtTop = false
    private(set) var fullscreenUsePlayerBar = false
    private(set) var autoCheckUpdates = false
    private(set) var theme = WindowTheme()
    private(set) var backdrop = WindowBackdrop()
    private(set) var fontPath = ""
    var preview: WindowTheme?
    private(set) var usesArtwork = false
    private(set) var livePath: String?
    @ObservationIgnored private var variables: ThemeColors.Variables = [:]

    func update(_ config: Kopuz_V1_Config) {
        language = config.language
        fontPath = config.customFontPath
        backdrop = WindowBackdrop(cover: config.coverArtBackground, path: config.customBackgroundPath,
                                  darkening: config.coverArtDarkening, blur: config.coverArtBlur)
        forceReduced = config.reduceAnimations
        showRowImages = config.showRowImages
        showSourceToggle = config.showSourceToggle
        playerBarAtTop = config.playerBarPosition == .top
        fullscreenUsePlayerBar = config.fullscreenUsePlayerBar
        autoCheckUpdates = config.autoCheckUpdates
        usesArtwork = config.theme == "album-art"
        livePath = config.theme == "live" ? config.liveThemePath : nil
        let palette = ThemeColors.background(for: config, live: [:]) == nil ? [:] : ThemeColors.vars(for: config)
        if palette != variables {
            variables = palette
            theme = WindowTheme(palette)
        }
    }
}

struct WindowTheme: Equatable {
    private(set) var colors: [String: Color]
    let scheme: ColorScheme?
    let glass: Color?
    let column: Color?
    private(set) var artwork: Color?
    private(set) var light: Color?

    func wearing(_ accent: Color?, on ground: Color? = nil) -> Self {
        guard let accent else { return self }
        var result = self
        let background = ground ?? colors["bg"]
        if let background, ThemeColors.contrast(accent, on: background) < 3 { return self }
        let ink = background.map { ThemeColors.readable(accent, on: $0) } ?? accent
        result.colors["accent"] = ink
        result.colors["accent-soft"] = ink
        result.artwork = ink
        return result
    }

    func applying(_ cover: WindowTheme, albumTheme: Bool, accent: ArtworkAccent) -> Self {
        var result = albumTheme ? cover : self
        if accent == .on {
            result = result.wearing(cover.artwork)
            result.light = result.artwork
        } else if albumTheme {
            result.colors = colors
            result.artwork = nil
            result.light = nil
        }
        return result
    }

    init(_ variables: ThemeColors.Variables = [:]) {
        var palette = variables.compactMapValues(Color.init(hex:))
        let background = palette["bg"]
        if let background {
            let raised = palette["raised"] ?? background
            for key in ["text", "text-muted", "accent-soft"] {
                guard let ink = palette[key] else { continue }
                let page = ThemeColors.readable(ink, on: background)
                let card = ThemeColors.readable(page, on: raised)
                palette[key] = ThemeColors.contrast(card, on: background) >= 4.5 ? card : page
            }
        }
        colors = palette
        scheme = background.map(ThemeColors.scheme)
        glass = background?.opacity(0.85)
        column = background?.opacity(0.82)
        artwork = nil
    }

    init(samples: [Color], scheme: ColorScheme) {
        let accent = ThemeColors.artworkAccent(samples, scheme: scheme)
        let surface = accent.flatMap { ThemeColors.surface(of: $0, scheme: scheme) }
        self.scheme = nil
        colors = accent.map { ["accent": $0, "accent-soft": $0] } ?? [:]
        glass = surface?.opacity(0.55)
        column = surface?.opacity(0.35)
        artwork = accent
        light = accent
    }
}

extension EnvironmentValues {
    @Entry var windowTheme = WindowTheme()
    /// The theme the window's background is painted with. Under Increase Contrast
    /// `windowTheme` falls back to the system's colors while this keeps the theme.
    @Entry var backgroundTheme = WindowTheme()
    var themeColors: [String: Color] { windowTheme.colors }
    var artworkAccent: Color? { windowTheme.artwork }
    var glassTint: Color? { windowTheme.glass }
    // AppKit suspends the glass tint when a window resigns focus. Keep the same
    // theme shade between the system material and its content until focus returns.
    var inactiveGlassTint: Color? { appearsActive ? nil : glassTint }
    var columnTint: Color? { windowTheme.column }
}

struct AppAppearance: ViewModifier {
    @State private var live: (path: String, theme: WindowTheme)?
    @State private var cover = WindowTheme()
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    private struct Cover: Equatable {
        let ref: Kopuz_V1_ArtworkRef
        let scheme: ColorScheme
    }

    func body(content: Content) -> some View {
        let window = Preferences.shared.window
        let useCover = window.usesArtwork || window.artworkAccent == .on
        let path = window.livePath
        let base: WindowTheme = if let preview = window.preview {
            preview
        } else if let path, let live, live.path == path {
            live.theme
        } else {
            window.theme
        }
        let art = useCover && window.preview == nil
            ? Daemon.shared.playingArtwork.map { Cover(ref: $0, scheme: base.scheme ?? scheme) } : nil
        let theme = art == nil ? base : base.applying(cover, albumTheme: window.usesArtwork, accent: window.artworkAccent)
        let foreground = contrast == .increased ? WindowTheme() : theme
        content
            .modifier(AppLanguage())
            .modifier(InterfaceScale())
            .preferredColorScheme(theme.scheme)
            .background(theme.colors["bg"] ?? Color(nsColor: .windowBackgroundColor))
            .environment(\.windowTheme, foreground)
            .environment(\.backgroundTheme, theme)
            .modifier(ArtworkTint(accent: foreground.colors["accent"]))
            .task(id: art) {
                guard let art else {
                    if cover.artwork != nil { cover = WindowTheme() }
                    return
                }
                let image = await ArtworkStore.shared.image(for: art.ref, hq: false, pixels: 64, scale: 1, api: Daemon.shared.api)
                guard !Task.isCancelled else { return }
                let samples = image.flatMap { CoverWash.sample($0, raw: true) } ?? []
                let next = WindowTheme(samples: samples, scheme: art.scheme)
                if cover != next { cover = next }
            }
            .task(id: path) {
                guard let path else { return }
                var last: Date?
                while !Task.isCancelled {
                    if let (date, vars) = await ThemeColors.readLive(path: path, since: last) {
                        guard !Task.isCancelled else { return }
                        let next = WindowTheme(vars)
                        if live?.path != path || live?.theme != next { live = (path, next) }
                        last = date
                    }
                    do { try await Task.sleep(for: .seconds(2)) } catch { return }
                }
            }
    }
}

extension View {
    /// The theme's surface over a split view column's own material. Without a theme the column
    /// keeps the bare system material.
    func themedColumn() -> some View {
        modifier(ThemedColumn())
    }
}

private struct ThemedColumn: ViewModifier {
    @Environment(\.columnTint) private var tint

    func body(content: Content) -> some View {
        content.background {
            if let tint {
                tint.ignoresSafeArea()
            }
        }
    }
}

@available(macOS 26.0, *)
extension Glass {
    /// The glass tinted with the theme's background or the playing cover's color, so floating
    /// glass reads as part of the theme. Without a theme the glass is returned untouched.
    func themed(_ color: Color?) -> Glass {
        color.map { tint($0) } ?? self
    }
}

@available(macOS 26.0, *)
struct ThemedGlass<S: Shape>: ViewModifier {
    var glass: Glass = .regular
    let shape: S
    @Environment(\.glassTint) private var tint
    @Environment(\.inactiveGlassTint) private var inactiveTint

    func body(content: Content) -> some View {
        content
            .background { if let inactiveTint { shape.fill(inactiveTint) } }
            .glassEffect(glass.themed(tint), in: shape)
    }
}

/// The glass button styles with the theme. Both take their color from the tint: the plain one the
/// theme's background like `ThemedGlass`, the prominent one the window's tint, the theme's accent,
/// with a label dark or light enough to read on it. An inactive window draws the prominent one as
/// plain glass, where the system's own label is the one that reads.
@available(macOS 26.0, *)
struct ThemedGlassButton: ViewModifier {
    let prominent: Bool
    @Environment(\.themeColors) private var colors
    @Environment(\.glassTint) private var tint
    @Environment(\.appearsActive) private var active

    func body(content: Content) -> some View {
        if !prominent {
            content.buttonStyle(.glass).tint(tint)
        } else if active, let accent = colors["accent"] {
            content.buttonStyle(.glassProminent)
                .foregroundStyle(ThemeColors.scheme(accent) == .light ? Color.black : Color.white)
        } else {
            content.buttonStyle(.glassProminent)
        }
    }
}

struct ArtworkBackground: View {
    @Environment(\.windowTheme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let options = Preferences.shared.window.backdrop
        if options.cover || !options.path.isEmpty {
            BackgroundImage(options: options)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
        let lighting = Preferences.shared.window.ambient
        if let accent = theme.light, lighting != .off {
            let full = lighting == .full
            ZStack {
                LinearGradient(colors: [accent.opacity(full ? 0.15 : 0.1), accent.opacity(full ? 0.03 : 0)],
                               startPoint: .topLeading, endPoint: full ? .bottomTrailing : .center)
                if !full {
                    RadialGradient(colors: [accent.opacity(0.18), .clear],
                                   center: UnitPoint(x: 0.08, y: PlayerBar.top ? 0.08 : 0.92),
                                   startRadius: 0, endRadius: 260)
                }
            }
            .appAnimation(reduceMotion ? nil : .easeInOut(duration: 0.6), value: accent)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
}

extension ThemeColors {
    static func title(_ id: String) -> String {
        if id == "kettek16" { return "Kettek16" }
        return fluent(titleKey(id))
    }

    static func titleKey(_ id: String) -> String {
        switch id {
        case "system": "theme_mode_system"
        case "live": "mac_live_theme"
        case "album-art": "mac_album_artwork"
        case "default", "default-dark": "default_theme"
        case "amoled": "amoled_black"
        case "gruvbox": "gruvbox_material"
        case "catppuccin": "catppuccin_mocha"
        case "onedarkpro": "one_dark_pro"
        case "gruvbox-light": "gruvbox_light_soft"
        default: id.replacingOccurrences(of: "-", with: "_")
        }
    }

    static func normalizedHex(_ raw: String) -> String? {
        var value = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if value.first == "#" { value.removeFirst() }
        guard value.count == 6 || value.count == 3, value.allSatisfy({ $0.isASCII && $0.isHexDigit }) else { return nil }
        if value.count == 3 { value = value.map { "\($0)\($0)" }.joined() }
        return "#" + value.lowercased()
    }

    static func contrast(_ ink: Color, on ground: Color) -> CGFloat {
        let a = luminance(ink), b = luminance(ground)
        return (max(a, b) + 0.05) / (min(a, b) + 0.05)
    }

    static func minimumContrast(_ vars: Variables) -> CGFloat? {
        let palette = vars.compactMapValues(Color.init(hex:))
        guard let bg = palette["bg"], let raised = palette["raised"],
              let text = palette["text"], let muted = palette["text-muted"] else { return nil }
        return min(contrast(text, on: bg), contrast(text, on: raised), contrast(muted, on: bg))
    }

    /// Interpolate in linear light so the target luminance also interpolates linearly.
    static func readable(_ ink: Color, on background: Color) -> Color {
        guard contrast(ink, on: background) < 4.5 else { return ink }
        let bg = luminance(background)
        let level = luminance(ink)
        let target = bg > 0.179 ? max(0, (bg + 0.05) / 4.51 - 0.05) : min(1, 4.51 * (bg + 0.05) - 0.05)
        return adjusting(ink, from: level, to: target)
    }

    static func generated(from seed: Color, dark: Bool) -> Variables {
        guard let rgb = NSColor(seed).usingColorSpace(.sRGB) else { return builtIns[0].vars }
        let strength = rgb.saturationComponent < 0.08 ? 0 : min(1, rgb.saturationComponent * 1.25)
        func tone(_ saturation: CGFloat, _ value: CGFloat) -> Color {
            Color(hue: rgb.hueComponent, saturation: saturation * strength, brightness: value)
        }
        let bg = tone(dark ? 0.23 : 0.04, dark ? 0.115 : 0.99)
        let raised = tone(dark ? 0.18 : 0.08, dark ? 0.185 : 0.94)
        let accent = tone(dark ? 0.55 : 0.88, dark ? 1 : 0.56)
        let soft = readable(tone(dark ? 0.44 : 0.9, dark ? 1 : 0.46), on: raised)
        let colors = [
            bg, raised, tone(0.2, dark ? 0.6 : 0.42), tone(0.05, dark ? 0.96 : 0.13),
            tone(0.15, dark ? 0.75 : 0.32), accent, soft, tone(0.48, dark ? 1 : 0.4),
            tone(0.56, dark ? 0.35 : 0.94), accent, soft, dark ? Color.mint : Color.green, Color.red,
        ]
        return Dictionary(uniqueKeysWithValues: zip(keys, colors.map { hex($0) }))
    }
}

struct ThemeDocument: Codable, Equatable {
    var name: String
    var vars: ThemeColors.Variables

    init(name: String, vars: ThemeColors.Variables) {
        self.name = name
        self.vars = ThemeColors.builtIns[0].vars.merging(vars) { _, value in value }
    }

    init(importing url: URL) throws {
        let data = try Data(contentsOf: url)
        let name = (try? JSONDecoder().decode(Self.self, from: data))?.name
        let file = url.deletingPathExtension()
        let stem = file.pathExtension == "kopuz-theme" ? file.deletingPathExtension() : file
        self.init(name: name ?? stem.lastPathComponent, vars: try ThemeColors.parse(data))
    }

    @MainActor func export() throws {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.json]
        let safe = name.components(separatedBy: CharacterSet(charactersIn: "/\\:")).joined(separator: "_")
        panel.nameFieldStringValue = (safe.isEmpty ? fluent("settings_group_theme") : safe) + ".kopuz-theme.json"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(self).write(to: url, options: .atomic)
    }
}

struct AppearanceSettings: View {
    @WindowSetting("scrollBars.followSystem") private var followSystem = false
    private var prefs: Preferences { .shared }
    @State private var editing = false
    @State private var community = false
    @State private var removing = false
    @State private var error: String?

    var body: some View {
        let config = prefs.config
        let custom = config.customThemes[config.theme]
        SettingsForm {
            Section {
                Picker(fluent("language"), selection: prefs.binding(\.language) { .language($0) }) {
                    Text(fluent("language_auto")).tag("auto")
                    ForEach(Strings.languages.keys.sorted(), id: \.self) { code in
                        Text(Strings.languages[code] ?? code).tag(code)
                    }
                }.setting(.language)
                Picker(fluent("mac_scroll_bars"), selection: $followSystem) {
                    Text(fluent("mac_when_scrolling")).tag(false)
                    Text(fluent("mac_scroll_bars_follow_system")).tag(true)
                }
                .help(fluent("mac_takes_effect_the_next_time_kopuz_opens"))
            }
            Section(fluent("settings_group_theme")) {
                Picker(fluent("colors"), selection: prefs.binding(\.theme) { .theme($0) }) {
                    Text(fluent("theme_mode_system")).tag(config.theme == "default" ? "default" : "system")
                    Text(fluent("mac_album_artwork")).tag("album-art")
                    Text(fluent("mac_live_theme")).tag("live")
                    Divider()
                    ForEach(ThemeColors.builtIns, id: \.id) { item in
                        Text(ThemeColors.title(item.id)).tag(item.id == "default" ? "default-dark" : item.id)
                    }
                    if !config.customThemes.isEmpty {
                        Divider()
                        ForEach(config.customThemes.keys.sorted {
                            (config.customThemes[$0]?.name ?? $0).localizedStandardCompare(config.customThemes[$1]?.name ?? $1) == .orderedAscending
                        }, id: \.self) { id in
                            Text(config.customThemes[id]?.name ?? id).tag(id)
                        }
                    }
                }.setting(.theme)
                if config.theme == "live" {
                    LabeledContent(fluent("mac_json_file")) {
                        Text(ThemeColors.liveURL(config.liveThemePath).path).lineLimit(1).truncationMode(.middle)
                        Button(fluent("choose") + "…") { chooseFile(live: true) }
                        Button(fluent("theme_reset")) { prefs.edit(.liveThemePath("")) }
                    }.setting(.liveThemePath)
                }
                HStack {
                    Button(custom == nil ? fluent("mac_create_theme") + "…" : fluent("mac_edit_theme") + "…") { editing = true }
                    Button(fluent("import") + "…") { chooseFile(live: false) }
                    Button(fluent("export") + "…") { export() }
                    if custom != nil {
                        Button(fluent("delete") + "…", role: .destructive) { removing = true }
                            .disabled(prefs.lock(.theme) != nil)
                    }
                }.setting(.customThemes)
                Button(fluent("mac_browse_community_themes") + "…") { community = true }
                if let error { Text(error).foregroundStyle(.red) }
            }
            BackdropSettings()
            FontFileSettings()
        }
        .sheet(isPresented: $editing) {
            ThemeEditor(id: custom == nil ? nil : config.theme, name: custom?.name ?? "", vars: ThemeColors.vars(for: config))
        }
        .sheet(isPresented: $community) { CommunityThemes() }
        .confirmationDialog(fluent("mac_delete_this_theme_question"), isPresented: $removing) {
            Button(fluent("delete"), role: .destructive) {
                prefs.deleteTheme(id: config.theme)
            }.disabled(prefs.lock(.theme) != nil)
        }
    }

    private func chooseFile(live: Bool) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let imported = try ThemeDocument(importing: url)
            error = nil
            if live { prefs.edit(.liveThemePath(url.path)) }
            else { prefs.saveTheme(name: imported.name, vars: imported.vars) }
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func export() {
        let config = prefs.config
        let name = config.customThemes[config.theme]?.name ?? ThemeColors.title(config.theme == "default-dark" ? "default" : config.theme)
        do {
            try ThemeDocument(name: name, vars: ThemeColors.vars(for: config)).export()
            error = nil
        } catch { self.error = error.localizedDescription }
    }
}

extension Preferences {
    func deleteTheme(id: String) {
        var edits: [Kopuz_V1_ConfigEdit.OneOf_Edit] = []
        if config.theme == id {
            guard lock(.theme) == nil else { return }
            edits.append(.theme("default"))
        }
        edits.append(.customThemes(.with { $0.delete = .with { $0.name = id } }))
        editAll(edits)
    }

    func saveTheme(id: String? = nil, name: String, vars: ThemeColors.Variables) {
        let slug = name.lowercased().split { !$0.isLetter && !$0.isNumber }.joined(separator: "-")
        let base = "custom-" + (slug.isEmpty ? "theme" : slug)
        var key = id ?? base
        var number = 2
        while id == nil && config.customThemes[key] != nil {
            key = "\(base)-\(number)"
            number += 1
        }
        var edits: [Kopuz_V1_ConfigEdit.OneOf_Edit] = [.customThemes(.with {
            $0.put.name = key
            $0.put.theme.name = name
            $0.put.theme.vars = vars
        })]
        if lock(.theme) == nil { edits.append(.theme(key)) }
        editAll(edits)
    }
}

private struct CommunityThemes: View {
    @Environment(\.dismiss) private var dismiss
    @State private var catalog: Kopuz_V1_ThemeCatalog?
    @State private var refresh = 0
    @State private var editor = false
    @State private var removing: String?
    @State private var error: String?

    var body: some View {
        VStack {
            Text(fluent("mac_community_themes")).font(.headline)
            Text(fluent("mac_install_a_shared_palette_or_create"))
                .foregroundStyle(.secondary)
            HStack {
                Button(fluent("marketplace_theme_open_editor") + "…") { editor = true }
                let failed = error != nil || catalog?.hasMarketplaceError == true
                Button(failed ? fluent("retry") : fluent("refresh"), systemImage: "arrow.clockwise") { refresh += 1 }
                    .disabled(catalog == nil && error == nil)
            }
            if let error { Text(error) }
            if let catalog {
                if catalog.hasMarketplaceError { Text(catalog.marketplaceError) }
                List(catalog.themes, id: \.id) { theme in
                    HStack {
                        HStack(spacing: 3) {
                            ForEach(["bg", "accent", "text"], id: \.self) { key in
                                Circle().fill(Color(hex: theme.vars[key] ?? "") ?? .secondary)
                                    .frame(width: 14, height: 14)
                            }
                        }.accessibilityHidden(true)
                        VStack(alignment: .leading) {
                            Text(theme.name).bold()
                            Text(theme.author).foregroundStyle(.secondary)
                            Text(theme.description_p).font(.caption)
                        }
                        Spacer()
                        let prefs = Preferences.shared
                        let id = "community-" + theme.id
                        if prefs.config.customThemes[id] != nil {
                            if prefs.config.theme == id {
                                Label(fluent("active_server"), systemImage: "checkmark").foregroundStyle(.secondary)
                            } else {
                                Button(fluent("marketplace_theme_apply")) { prefs.edit(.theme(id)) }.setting(.theme)
                            }
                            Button(fluent("remove"), systemImage: "trash", role: .destructive) { removing = id }
                                .labelStyle(.iconOnly)
                                .disabled(prefs.config.theme == id && prefs.lock(.theme) != nil)
                                .setting(.customThemes)
                        } else {
                            Button(fluent("plugin_install")) { prefs.saveTheme(id: id, name: theme.name, vars: theme.vars) }
                                .setting(.customThemes)
                        }
                    }
                }
                .playingPaneEdges(fade: 20)
                .overlay { if catalog.themes.isEmpty && !catalog.hasMarketplaceError { Text(fluent("mac_no_themes_available")) } }
                .confirmationDialog(fluent("mac_remove_this_theme_question"), isPresented: Binding(
                    get: { removing != nil }, set: { if !$0 { removing = nil } }
                ), presenting: removing) { id in
                    Button(fluent("remove"), role: .destructive) { Preferences.shared.deleteTheme(id: id) }
                }
            } else if error == nil { ProgressView() }
            Button(fluent("done_editing")) { dismiss() }.keyboardShortcut(.cancelAction)
        }
        .padding()
        .frame(width: 560, height: 460)
        .sheet(isPresented: $editor) {
            let config = Preferences.shared.config
            let active = config.customThemes[config.theme]
            ThemeEditor(id: active == nil ? nil : config.theme, name: active?.name ?? "", vars: ThemeColors.vars(for: config))
        }
        .task(id: refresh) {
            catalog = nil
            error = nil
            guard let api = Daemon.shared.api else {
                error = fluent("mac_connect_to_kopuz_to_browse_themes")
                return
            }
            do { catalog = try await api.getCommunityThemes(.init()) }
            catch { if !Task.isCancelled { self.error = Daemon.describe(error) } }
        }
    }
}
