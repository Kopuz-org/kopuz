import AppKit
import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

enum ThemeColors {
    typealias Variables = [String: String]
    static let keys = [
        "bg", "raised", "surface", "text", "text-muted", "accent", "accent-soft",
        "accent-alt", "accent-deep", "highlight", "highlight-dark", "progress", "danger",
    ]

    /// The color slots actually rendered in the macOS app, with human-readable labels for the editor.
    static let editableSlots: [(key: String, label: String)] = [
        ("bg", "Background"),
        ("raised", "Hover Surface"),
        ("surface", "Divider"),
        ("text", "Primary Text"),
        ("text-muted", "Secondary Text"),
        ("accent", "Accent"),
        ("accent-soft", "Playing Accent"),
        ("accent-alt", "Secondary Accent"),
        ("highlight", "Favorite Heart"),
        ("highlight-dark", "Control Highlight"),
        ("progress", "Progress Bar"),
        ("danger", "Error"),
    ]

    static let displayNames: [String: String] = [
        "amoled": "AMOLED",
        "gruvbox": "Gruvbox",
        "gruvbox-classic": "Gruvbox Classic",
        "gruvbox-dark-soft": "Gruvbox Dark Soft",
        "dracula": "Dracula",
        "nord": "Nord",
        "catppuccin": "Catppuccin Mocha",
        "ef-night": "Ef Night",
        "ayu-dark": "Ayu Dark",
        "ayu-mirage": "Ayu Mirage",
        "vague": "Vague",
        "onedarkpro": "One Dark Pro",
        "osmium": "Osmium",
        "kanagawa-dragon": "Kanagawa Dragon",
        "everforest": "Everforest",
        "rosepine": "Rosé Pine",
        "kettek16": "Kettek 16",
        "flexoki": "Flexoki",
        "default-light": "Default Light",
        "catppuccin-latte": "Catppuccin Latte",
        "rosepine-dawn": "Rosé Pine Dawn",
        "everforest-light": "Everforest Light",
        "ayu-light": "Ayu Light",
        "one-light": "One Light",
        "gruvbox-light": "Gruvbox Light",
        "flexoki-light": "Flexoki Light",
    ]

    static func displayName(for id: String) -> String {
        displayNames[id] ?? id.replacingOccurrences(of: "-", with: " ").capitalized
    }

    // In the order of apps/kopuz/crates/theme/src/palettes.rs, one color per key above.
    // AMOLED uses #141414 for `raised` so row hover remains visible over pure #000000 black.
    static let builtIns: [(id: String, vars: Variables)] = [
        ("default", "000000 171717 64748b ffffff 94a3b8 d9842f e8a866 b86a22 3a2410 cf7a3a a85f28 22c55e f87171"),
        ("amoled", "000000 141414 525252 ffffff a3a3a3 d9842f e8a866 b86a22 1c1206 cf7a3a a85f28 22c55e f87171"),
        ("gruvbox", "1d2021 282828 7c6f64 d4be98 a89984 7daea3 89b482 d3869b 1b1b1b d3869b b16286 a9b665 ea6962"),
        ("gruvbox-classic", "282828 3c3836 665c54 ebdbb2 aea08d 458588 83a598 fabd2f 1d2021 d3869b b16286 b8bb26 fb4934"),
        ("gruvbox-dark-soft", "32302f 3c3836 7c6f64 fbf1c7 aea08d 83a598 8ec07c 458588 3c3836 d3869b b16286 b8bb26 fb4934"),
        ("dracula", "282a36 343746 44475a f8f8f2 8390b7 bd93f9 caa7fc bd93f9 191a21 ff79c6 ff79c6 50fa7b ff5555"),
        ("nord", "2e3440 3b4252 4c566a d8dee9 97b1cb 88c0d0 8fbcbb 5e81ac 242933 b48ead a3799d a3be8c bf616a"),
        ("catppuccin", "1e1e2e 2a2b3d 585b70 cdd6f4 bac2de 89b4fa 89dceb 7287fd 11111b cba6f7 b4befe a6e3a1 f38ba8"),
        ("ef-night", "000e17 1a202b 3a4a66 afbcbf 7787a4 379cf6 6fafff 6a88ff 000810 af8aff d570af 1fa526 ef656a"),
        ("ayu-dark", "0a0e14 141923 3d424d b3b1ad 747d88 39bae6 59c2ff 59c2ff 050810 d2a6ff c7a1eb c2d94c f07178"),
        ("ayu-mirage", "1f2430 282f3e 3e4b59 cbccc6 87909f 5ccfe6 73d0ff 73d0ff 171b24 d4bfff c7a1eb bae67e f28779"),
        ("vague", "141415 1e1e26 333738 cdcdcd 82829b 6e94b2 7e98e8 90a0b5 0e0e0f bb9dbd aeaed1 7fa563 d8647e"),
        ("onedarkpro", "282c34 323844 3e4452 abb2bf 8f939b 61afef 61afef 528bcc 1e2127 c678dd b15fcf 98c379 e06c75"),
        ("osmium", "14131e 1f1d2d 353553 c8d5f1 949bb9 b0a8eb 9abfe8 9abfe8 0e0d16 d9a1e8 b0a8eb c9de96 e55376"),
        ("kanagawa-dragon", "181616 242220 393836 c5c9c5 a6a69c 949fb5 8ba4b0 8992a7 0d0c0c a292a3 8992a7 87a987 c4746e"),
        ("everforest", "272e33 323b41 414b50 d3c6aa 949f97 7fbbb3 7fbbb3 83c092 1e2326 d699b6 c48da6 a7c080 e67e80"),
        ("rosepine", "191724 232033 403d52 e0def4 908caa 31748f c4a7e7 c4a7e7 110f1c c4a7e7 31748f 9ccfd8 eb6f92"),
        ("kettek16", "090909 1d1f21 555555 fef638 dddddd 33bbee 66ccee 0077bb 1d1f21 ee3377 aa3377 009988 ee6677"),
        ("flexoki", "100f0f 1c1b1a 575653 cecdc3 878580 3aa99f 5abdac 4385be 100f0f 8b7ec8 5e409d 879a39 d14d41"),
        ("default-light", "f8fafc eef2f7 cbd5e1 1e293b 475569 4f46e5 4338ca 4338ca e8eaf0 7c3aed 6d28d9 16a34a ef4444"),
        ("catppuccin-latte", "eff1f5 e3e6ee bcc0cc 4c4f69 65687d 1e66f5 17758a 1e66f5 dce0e8 8839ef 7c2ee0 40a02b d20f39"),
        ("rosepine-dawn", "faf4ed f0e8df cecacd 575279 6e6a86 286983 286983 9076c4 f2e9e1 7956a8 7c5ead 569486 b4637a"),
        ("everforest-light", "fdf6e3 f2ead4 d4cfc4 5c6a72 637162 2a6d93 26785a 2a6d93 f4f0d9 b03f8c c55ba4 8da101 f85552"),
        ("ayu-light", "fafafa eeeeee d8d8d8 5c6166 697079 1d73b8 237694 1d73b8 f0f0f0 7e52b0 9063b8 86b300 f07171"),
        ("one-light", "fafafa eceef2 d3d5db 383a42 696c77 2c62d9 016c9b 2c62d9 ecedf0 a626a4 9118a1 50a14f e45649"),
        ("gruvbox-light", "f2e5bc e8d9ae d5c4a1 3c3836 665c54 2f6a6d 076678 2f6a6d ebdbb2 8f3f71 b16286 79740e cc241d"),
        ("flexoki-light", "fffcf0 f2efe2 cecdc3 100f0f 575653 20746d 1f736b 205ea6 e6e4d9 5e409d 4f3685 66800b af3029"),
    ].map { id, colors in
        (id, Dictionary(uniqueKeysWithValues: zip(keys, colors.split(separator: " ").map { "#" + $0 })))
    }

    static func background(for config: Kopuz_V1_Config, live: Variables) -> String? {
        switch config.theme {
        // "default" is what the daemon reports before anyone picks a theme, and its GPUI palette
        // is pure black: here it means the Mac's own appearance.
        case "", "system", "default", "album-art": return nil
        case "live": return live["bg"]
        default:
            return config.customThemes[config.theme]?.vars["bg"]
                ?? builtIns.first { $0.id == config.theme }?.vars["bg"]
        }
    }

    static func vars(for config: Kopuz_V1_Config, live: Variables = [:]) -> Variables {
        if config.theme == "live", !live.isEmpty {
            return builtIns[0].vars.merging(live) { _, new in new }
        }
        let base = builtIns[0].vars
        if let custom = config.customThemes[config.theme] {
            return base.merging(custom.vars) { _, new in new }
        }
        return builtIns.first { $0.id == config.theme }?.vars ?? base
    }

    /// Resolves raw hex variables into SwiftUI `Color`s, ensuring distinct hover elevation (`raised`)
    /// and WCAG AA (>= 4.5:1) contrast for text, accents, highlights, and error labels against `bg`.
    static func resolvedPalette(_ vars: Variables) -> [String: Color] {
        var palette = vars.compactMapValues(Color.init(hex:))
        guard let bg = palette["bg"] else { return palette }
        let isLight = scheme(bg) == .light
        if palette["raised"].map({ contrastRatio($0, bg) < 1.08 }) ?? true {
            palette["raised"] = elevated(bg, light: isLight)
        }
        for key in ["text", "text-muted", "accent", "accent-soft", "highlight", "danger"] {
            if let fg = palette[key] {
                palette[key] = ensureContrast(fg, against: bg, minimum: 4.5)
            }
        }
        return palette
    }

    static func contrastRatio(_ a: Color, _ b: Color) -> CGFloat {
        let la = luminance(a)
        let lb = luminance(b)
        return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)
    }

    /// Mixes `foreground` toward white (on dark backgrounds) or black (on light backgrounds) in
    /// linear sRGB until WCAG contrast against `background` reaches at least `minimum`.
    static func ensureContrast(_ foreground: Color, against background: Color, minimum: CGFloat = 4.5) -> Color {
        if contrastRatio(foreground, background) >= minimum { return foreground }
        let bgLum = luminance(background)
        let brighten = bgLum <= 0.179
        let rgb = foreground.resolve(in: EnvironmentValues())
        let target: Double = brighten ? 1 : 0

        func mixed(_ t: Double) -> Color {
            let r = Double(rgb.linearRed) * (1 - t) + target * t
            let g = Double(rgb.linearGreen) * (1 - t) + target * t
            let b = Double(rgb.linearBlue) * (1 - t) + target * t
            return Color(.sRGBLinear, red: r, green: g, blue: b)
        }

        var lo = 0.0
        var hi = 1.0
        for _ in 0..<12 {
            let mid = (lo + hi) * 0.5
            if contrastRatio(mixed(mid), background) >= minimum {
                hi = mid
            } else {
                lo = mid
            }
        }
        return mixed(hi)
    }

    private static func elevated(_ bg: Color, light: Bool) -> Color {
        let rgb = bg.resolve(in: EnvironmentValues())
        let target: Double = light ? 0 : 1
        let t = light ? 0.06 : 0.08
        return Color(
            .sRGB,
            red: Double(rgb.red) * (1 - t) + target * t,
            green: Double(rgb.green) * (1 - t) + target * t,
            blue: Double(rgb.blue) * (1 - t) + target * t
        )
    }

    static func parse(_ data: Data) throws -> Variables {
        guard let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw CocoaError(.fileReadCorruptFile)
        }
        var raw = object["vars"] as? Variables ?? object.compactMapValues { $0 as? String }
        if let colors = object["colors"] as? Variables, let special = object["special"] as? Variables {
            let indices = [0, 0, 8, 0, 8, 4, 12, 6, 0, 13, 5, 2, 1]
            for (key, index) in zip(keys, indices) { raw[key] = colors["color\(index)"] }
            raw["bg"] = special["background"]
            raw["text"] = special["foreground"]
            if let bgHex = raw["bg"], let raised = elevatedHex(bgHex) {
                raw["raised"] = raised
            }
        }
        let vars = raw.filter { keys.contains($0.key) && Color(hex: $0.value) != nil }
        guard !vars.isEmpty else { throw CocoaError(.fileReadCorruptFile) }
        return vars
    }

    /// Thread-safe pure RGB hex elevation for pywal parsing off MainActor.
    private static func elevatedHex(_ hex: String) -> String? {
        var text = hex.trimmingCharacters(in: .whitespaces)
        if text.hasPrefix("#") { text.removeFirst() }
        guard text.count == 6, let value = UInt32(text, radix: 16) else { return nil }
        let r = Double((value >> 16) & 0xFF) / 255
        let g = Double((value >> 8) & 0xFF) / 255
        let b = Double(value & 0xFF) / 255
        func linear(_ v: Double) -> Double {
            v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4)
        }
        let lum = 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        let isLight = lum > 0.179
        let target: Double = isLight ? 0 : 1
        let t = isLight ? 0.06 : 0.08
        let nr = UInt8(clamping: Int(((r * (1 - t) + target * t) * 255).rounded()))
        let ng = UInt8(clamping: Int(((g * (1 - t) + target * t) * 255).rounded()))
        let nb = UInt8(clamping: Int(((b * (1 - t) + target * t) * 255).rounded()))
        return String(format: "#%02x%02x%02x", nr, ng, nb)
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

    static func artworkAccent(_ samples: [Color], scheme: ColorScheme) -> Color? {
        let colors = samples.compactMap { NSColor($0).usingColorSpace(.sRGB) }
        guard let vivid = colors.max(by: { $0.saturationComponent * $0.brightnessComponent < $1.saturationComponent * $1.brightnessComponent }),
              vivid.saturationComponent > 0.08 else { return nil }
        let accent = Color(hue: vivid.hueComponent, saturation: min(vivid.saturationComponent, scheme == .dark ? 0.66 : 0.94),
                           brightness: scheme == .dark ? 0.96 : 0.55)
        // Equal HSB brightness can give blue and yellow very different contrast.
        // Mix in linear light so small labels stay legible over the cover wash.
        let level = luminance(accent)
        let target = scheme == .dark ? max(level, 0.42) : min(level, 0.13)
        guard level != target else { return accent }
        let rgb = accent.resolve(in: EnvironmentValues())
        func channel(_ component: Float) -> Double {
            if target < level { return Double(component) * target / level }
            return 1 - (1 - Double(component)) * (1 - target) / (1 - level)
        }
        return Color(.sRGBLinear, red: channel(rgb.linearRed), green: channel(rgb.linearGreen), blue: channel(rgb.linearBlue))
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

/// Shared coordinator for live-theme file watching and album-art accent sampling so multiple open
/// windows (Library, Mini Player, Presentation) share one background task and cached result.
@MainActor
@Observable
final class AppearanceStore {
    static let shared = AppearanceStore()

    private(set) var live: ThemeColors.Variables = [:]
    private(set) var samples: [Color] = []

    @ObservationIgnored private var livePath: String?
    @ObservationIgnored private var liveTask: Task<Void, Never>?
    @ObservationIgnored private var sampledArt: Kopuz_V1_ArtworkRef?
    @ObservationIgnored private var sampleTask: Task<Void, Never>?

    func watchLive(path: String?) {
        guard path != livePath else { return }
        livePath = path
        liveTask?.cancel()
        liveTask = nil
        guard let path else {
            if !live.isEmpty { live = [:] }
            return
        }
        liveTask = Task {
            var last: Date?
            while !Task.isCancelled {
                if let (date, vars) = await ThemeColors.readLive(path: path, since: last) {
                    guard !Task.isCancelled else { return }
                    if self.live != vars { self.live = vars }
                    last = date
                }
                do { try await Task.sleep(for: .seconds(2)) } catch { return }
            }
        }
    }

    func sampleArtwork(_ ref: Kopuz_V1_ArtworkRef?) {
        guard ref != sampledArt else { return }
        sampledArt = ref
        sampleTask?.cancel()
        sampleTask = nil
        guard let ref else {
            if !samples.isEmpty { samples = [] }
            return
        }
        sampleTask = Task {
            let image = await ArtworkStore.shared.image(for: ref, hq: false, pixels: 64, scale: 1, api: Daemon.shared.api)
            guard !Task.isCancelled else { return }
            let next = image.flatMap { CoverWash.sample($0) } ?? []
            if self.samples != next { self.samples = next }
        }
    }
}

struct AppLanguage: ViewModifier {
    func body(content: Content) -> some View {
        let saved = Preferences.shared.config.language
        let code = Strings.selected == "gr" ? "el" : Strings.selected
        let locale = saved.isEmpty || saved == "auto" ? Locale.autoupdatingCurrent : Locale(identifier: code)
        content
            .environment(\.locale, locale)
            .environment(\.layoutDirection, fluent("is_rtl") == "true" ? .rightToLeft : .leftToRight)
    }
}

extension EnvironmentValues {
    @Entry var themeColors: [String: Color] = [:]
    @Entry var playerAccent: Color? = nil
    @Entry var artworkAccent: Color? = nil
    /// Subtle tint laid over Liquid Glass and split columns when a custom theme is active. Nil
    /// leaves the system's own glass and material untouched.
    @Entry var glassTint: Color? = nil
    @Entry var columnTint: Color? = nil
}

struct AppAppearance: ViewModifier {
    private var store: AppearanceStore { .shared }
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        let config = Preferences.shared.config
        let track = config.theme == "album-art" ? Daemon.shared.track : nil
        let art = track?.hasArtwork == true ? track?.artwork : nil
        let livePath = config.theme == "live" ? config.liveThemePath : nil
        let liveVars = config.theme == "live" ? store.live : [:]
        // Require a valid "bg" before applying any static or live theme so text variables never
        // paint onto a mismatched Light/Dark system window background.
        let bg = contrast == .increased ? nil : ThemeColors.background(for: config, live: liveVars).flatMap(Color.init(hex:))
        let coverAccent = art != nil && contrast != .increased ? ThemeColors.artworkAccent(store.samples, scheme: scheme) : nil
        let palette: [String: Color] = if contrast == .increased || bg == nil {
            [:]
        } else if config.theme == "live" {
            ThemeColors.resolvedPalette(liveVars)
        } else {
            ThemeColors.resolvedPalette(ThemeColors.vars(for: config))
        }
        let colors: [String: Color] = coverAccent.map { ["accent": $0, "accent-soft": $0] } ?? palette
        let coverSurface: Color? = coverAccent.flatMap { ThemeColors.surface(of: $0, scheme: scheme) }
        let surface: Color? = colors["bg"]
        // Keep glass tint restrained so macOS 26 Liquid Glass continues to refract content underneath.
        let glassTint: Color? = surface?.opacity(0.32) ?? coverSurface?.opacity(0.28)
        let columnTint: Color? = surface?.opacity(0.68) ?? coverSurface?.opacity(0.24)

        content
            .modifier(AppLanguage())
            .preferredColorScheme(bg.map(ThemeColors.scheme))
            .background(bg ?? Color(nsColor: .windowBackgroundColor))
            .environment(\.glassTint, glassTint)
            .environment(\.columnTint, columnTint)
            .environment(\.artworkAccent, coverAccent)
            .environment(\.themeColors, colors)
            .environment(\.playerAccent, colors["accent"])
            .tint(colors["accent"])
            .onChange(of: art, initial: true) { _, next in
                store.sampleArtwork(next)
            }
            .onChange(of: livePath, initial: true) { _, next in
                store.watchLive(path: next)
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
    /// Applies a restrained theme tint to Liquid Glass without turning it opaque.
    func themed(_ color: Color?) -> Glass {
        color.map { tint($0) } ?? self
    }
}

/// The system drops a glass tint while the window is inactive, so the theme's color is
/// painted over the glass there instead.
@available(macOS 26.0, *)
struct ThemedGlass<S: Shape>: ViewModifier {
    var glass: Glass = .regular
    let shape: S
    @Environment(\.glassTint) private var tint
    @Environment(\.appearsActive) private var active

    func body(content: Content) -> some View {
        content
            .background { if !active, let tint { shape.fill(tint) } }
            .glassEffect(glass.themed(tint), in: shape)
    }
}

struct ArtworkBackground: View {
    @Environment(\.artworkAccent) private var accent
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let color = accent ?? .clear
        LinearGradient(colors: [color.opacity(0.15), color.opacity(0.03)],
                       startPoint: .topLeading, endPoint: .bottomTrailing)
            .animation(reduceMotion || Preferences.shared.config.reduceAnimations ? nil : .easeInOut(duration: 0.5), value: accent)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

struct AppearanceSettings: View {
    private var prefs: Preferences { .shared }
    @Environment(\.colorScheme) private var scheme
    @State private var editing = false
    @State private var editingNew = false
    @State private var community = false
    @State private var customizingSidebar = false
    @State private var confirmDelete: ConfirmRequest?
    @State private var error: String?
    @State private var languages: [String: String] = [:]

    var body: some View {
        let config = prefs.config
        let custom = config.customThemes[config.theme]
        let customLock = prefs.lock(.customThemes)
        let normalizedTheme = (config.theme.isEmpty || config.theme == "default") ? "system" : config.theme
        let knownTheme = ["system", "album-art", "live"].contains(normalizedTheme)
            || ThemeColors.builtIns.dropFirst().contains(where: { $0.id == normalizedTheme })
            || config.customThemes[normalizedTheme] != nil
        let canExport = normalizedTheme != "system" && normalizedTheme != "album-art"
            && (normalizedTheme != "live" || !AppearanceStore.shared.live.isEmpty)

        SettingsForm {
            Section {
                Picker(fluent("language"), selection: prefs.binding(\.language) { .language($0) }) {
                    Text(fluent("language_auto")).tag("auto")
                    ForEach(languages.keys.sorted(), id: \.self) { code in
                        Text(languages[code] ?? code).tag(code)
                    }
                    if !config.language.isEmpty, config.language != "auto", languages[config.language] == nil {
                        Text(config.language).tag(config.language)
                    }
                }
                .setting(.language)
            }
            Section("Theme") {
                Picker("Colors", selection: Binding(
                    get: { normalizedTheme },
                    set: { value in prefs.edit(.theme(value)) { $0.theme = value } }
                )) {
                    Text("System").tag("system")
                    Text("Album Artwork").tag("album-art")
                    Text("Live Theme").tag("live")
                    Divider()
                    ForEach(ThemeColors.builtIns.dropFirst(), id: \.id) { item in
                        Text(ThemeColors.displayName(for: item.id)).tag(item.id)
                    }
                    if !config.customThemes.isEmpty {
                        Divider()
                        ForEach(config.customThemes.keys.sorted(), id: \.self) { id in
                            Text(config.customThemes[id]?.name ?? id).tag(id)
                        }
                    }
                    if !knownTheme {
                        Divider()
                        Text(normalizedTheme).tag(normalizedTheme)
                    }
                }
                .setting(.theme)

                if config.theme == "live" {
                    let livePath = ThemeColors.liveURL(config.liveThemePath).path
                    LabeledContent("JSON File") {
                        HStack(spacing: 8) {
                            Text((livePath as NSString).abbreviatingWithTildeInPath)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .truncationMode(.middle)
                                .help(livePath)
                            Button("Choose…") { Task { await chooseFile(live: true) } }
                            if !config.liveThemePath.isEmpty {
                                Button("Reset") { prefs.edit(.liveThemePath("")) }
                            }
                        }
                    }
                    .setting(.liveThemePath)
                }

                LabeledContent {
                    HStack(spacing: 8) {
                        Button("New…") {
                            editingNew = true
                            editing = true
                        }
                        .disabled(customLock != nil)
                        if custom != nil {
                            Button("Edit…") {
                                editingNew = false
                                editing = true
                            }
                            .disabled(customLock != nil)
                        }
                        Menu("More") {
                            Button("Import Theme…", systemImage: "square.and.arrow.down") {
                                Task { await chooseFile(live: false) }
                            }
                            .disabled(customLock != nil)
                            Button("Export Current Theme…", systemImage: "square.and.arrow.up") {
                                Task { await export() }
                            }
                            .disabled(!canExport)
                            Button("Browse Community Themes…", systemImage: "globe") {
                                community = true
                            }
                            if custom != nil {
                                Divider()
                                Button("Delete Theme…", systemImage: "trash", role: .destructive) {
                                    let themeID = config.theme
                                    let themeName = custom?.name ?? themeID
                                    confirmDelete = ConfirmRequest(
                                        String(localized: "Delete \u{201C}\(themeName)\u{201D}?"),
                                        confirmTitle: String(localized: "Delete"),
                                        destructive: true
                                    ) {
                                        prefs.editAll([
                                            .theme("system"),
                                            .customThemes(.with { $0.delete = .with { $0.name = themeID } }),
                                        ])
                                    }
                                }
                                .disabled(customLock != nil || prefs.lock(.theme) != nil)
                            }
                        }
                        .fixedSize()
                    }
                } label: {
                    Text("Custom Themes")
                    if let customLock {
                        LockNote(text: customLock)
                    }
                }

                if let error {
                    Label(error, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            Section(fluent("interface_sidebar")) {
                LabeledContent {
                    Button("Customize…") { customizingSidebar = true }
                } label: {
                    Text("Pages and Sections")
                    Text("Choose what the sidebar shows and in which order.")
                }
                SidebarStyleControls()
            }
        }
        .sheet(isPresented: $customizingSidebar) { SidebarCustomizeSheet() }
        .sheet(isPresented: $editing) {
            ThemeEditor(
                id: editingNew ? nil : (custom == nil ? nil : config.theme),
                name: editingNew ? "" : (custom?.name ?? ""),
                vars: editorVars(for: config, normalizedTheme: normalizedTheme)
            )
        }
        .sheet(isPresented: $community) { CommunityThemes() }
        .confirmDialog($confirmDelete)
        .task { languages = await Strings.loadLanguages() }
    }

    private func editorVars(for config: Kopuz_V1_Config, normalizedTheme: String) -> ThemeColors.Variables {
        if editingNew,
           normalizedTheme == "system" || normalizedTheme == "album-art",
           scheme == .light,
           let lightBase = ThemeColors.builtIns.first(where: { $0.id == "default-light" })?.vars {
            return lightBase
        }
        return ThemeColors.vars(for: config, live: AppearanceStore.shared.live)
    }

    @MainActor
    private func chooseFile(live: Bool) async {
        guard let url = await pickFiles(types: [.json], multiple: false).first else { return }
        do {
            let vars = try ThemeColors.parse(Data(contentsOf: url))
            error = nil
            if live {
                prefs.edit(.liveThemePath(url.path))
            } else {
                prefs.saveTheme(name: url.deletingPathExtension().lastPathComponent, vars: vars)
            }
        } catch {
            self.error = error.localizedDescription
        }
    }

    @MainActor
    private func export() async {
        let name = prefs.config.customThemes[prefs.config.theme]?.name
            ?? ThemeColors.displayName(for: prefs.config.theme)
        guard let url = await pickSaveLocation(types: [.json], suggestedName: "\(name).json") else { return }
        do {
            let vars = ThemeColors.vars(for: prefs.config, live: AppearanceStore.shared.live)
            let data = try JSONSerialization.data(withJSONObject: vars, options: [.prettyPrinted, .sortedKeys])
            try data.write(to: url, options: .atomic)
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }
}

private extension Preferences {
    @discardableResult
    func saveTheme(id: String? = nil, name: String, vars: ThemeColors.Variables) -> Task<String?, Never> {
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
        return editAll(edits)
    }
}

private struct ThemeEditor: View {
    let id: String?
    @State var name: String
    @State var vars: ThemeColors.Variables
    @State private var author = ""
    @State private var details = ""
    @State private var confirmPublish: ConfirmRequest?
    @State private var submitting = false
    @State private var submitSuccess: String?
    @State private var submitError: String?
    @State private var saving = false
    @State private var error: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let trimmedName = name.trimmingCharacters(in: .whitespaces)
        let trimmedAuthor = author.trimmingCharacters(in: .whitespaces)
        SheetScaffold(
            title: id == nil ? "New Theme" : "Edit Theme",
            error: error,
            busy: saving || submitting,
            width: 460,
            height: 540
        ) {
            GroupedSettingsForm {
                Section {
                    TextField("Name", text: $name)
                }
                Section("Colors") {
                    ForEach(ThemeColors.editableSlots, id: \.key) { slot in
                        ColorPicker(LocalizedStringKey(slot.label), selection: Binding(
                            get: { Color(hex: vars[slot.key] ?? "") ?? .primary },
                            set: { vars[slot.key] = ThemeColors.hex($0) }
                        ), supportsOpacity: false)
                    }
                }
                Section {
                    DisclosureGroup("Share with the Community") {
                        TextField("Author", text: $author)
                        TextField("Description", text: $details)
                        HStack(spacing: 8) {
                            Spacer()
                            if submitting {
                                ProgressView().controlSize(.small)
                            }
                            Button("Submit…") {
                                confirmPublish = ConfirmRequest(
                                    String(localized: "Publish this theme to the community?"),
                                    message: String(localized: "Your theme colors, author name, and description will be shared publicly."),
                                    confirmTitle: String(localized: "Submit"),
                                    destructive: false
                                ) {
                                    submit()
                                }
                            }
                            .disabled(submitting || trimmedAuthor.isEmpty || trimmedName.isEmpty)
                        }
                        if let submitError {
                            Text(submitError)
                                .font(.caption)
                                .foregroundStyle(.red)
                                .fixedSize(horizontal: false, vertical: true)
                        } else if let submitSuccess {
                            Text(submitSuccess)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
            }
        } actions: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
                .disabled(saving)
            Button("Save") {
                saving = true
                let saved = Preferences.shared.saveTheme(id: id, name: trimmedName, vars: vars)
                Task {
                    error = await saved.value
                    saving = false
                    if error == nil { dismiss() }
                }
            }
            .disabled(saving || trimmedName.isEmpty)
            .keyboardShortcut(.defaultAction)
        }
        .confirmDialog($confirmPublish)
    }

    private func submit() {
        let submission = Kopuz_V1_ThemeSubmission.with {
            $0.name = name.trimmingCharacters(in: .whitespaces)
            $0.author = author.trimmingCharacters(in: .whitespaces)
            $0.description_p = details.trimmingCharacters(in: .whitespaces)
            $0.vars = vars
        }
        submitting = true
        submitError = nil
        submitSuccess = nil
        Task {
            defer { submitting = false }
            guard let api = Daemon.shared.api else {
                submitError = fluent("daemon_unreachable")
                return
            }
            do {
                _ = try await api.submitCommunityTheme(submission)
                submitSuccess = String(localized: "Theme submitted.")
            } catch {
                submitError = Daemon.describe(error)
            }
        }
    }
}

private struct CommunityThemes: View {
    @Environment(\.dismiss) private var dismiss
    @State private var catalog: Kopuz_V1_ThemeCatalog?
    @State private var error: String?
    @State private var installError: String?
    @State private var installingID: String?

    var body: some View {
        let locked = Preferences.shared.lock(.customThemes)
        SheetScaffold(
            title: "Community Themes",
            error: installError,
            busy: installingID != nil,
            width: 500,
            height: 440
        ) {
            VStack(spacing: 10) {
                if let locked {
                    LockNote(text: locked)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 16)
                        .padding(.top, 12)
                }
                if let error {
                    ContentUnavailableView {
                        Label("Couldn't Load Themes", systemImage: "exclamationmark.triangle")
                    } description: {
                        Text(error)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let catalog {
                    if catalog.hasMarketplaceError {
                        Label(catalog.marketplaceError, systemImage: "exclamationmark.triangle.fill")
                            .foregroundStyle(.orange)
                            .font(.callout)
                            .fixedSize(horizontal: false, vertical: true)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.horizontal, 16)
                            .padding(.top, locked == nil ? 12 : 0)
                    }
                    List(catalog.themes, id: \.id) { theme in
                        HStack(spacing: 12) {
                            ThemeSwatch(vars: theme.vars)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(theme.name).font(.callout.weight(.semibold))
                                if !theme.author.isEmpty {
                                    Text(theme.author).font(.caption).foregroundStyle(.secondary)
                                }
                                if !theme.description_p.isEmpty {
                                    Text(theme.description_p)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                        .fixedSize(horizontal: false, vertical: true)
                                }
                            }
                            Spacer()
                            Button(installingID == theme.id ? "Installing…" : "Install") {
                                install(theme)
                            }
                            .disabled(locked != nil || installingID != nil)
                        }
                        .padding(.vertical, 2)
                    }
                    .listStyle(.inset)
                    .overlay {
                        if catalog.themes.isEmpty {
                            ContentUnavailableView("No Themes Available", systemImage: "paintpalette")
                        }
                    }
                } else {
                    ProgressView()
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
        } actions: {
            Button("Done") { dismiss() }
                .keyboardShortcut(.cancelAction)
        }
        .task {
            guard let api = Daemon.shared.api else {
                error = fluent("daemon_unreachable")
                return
            }
            do { catalog = try await api.getCommunityThemes(.init()) }
            catch { self.error = Daemon.describe(error) }
        }
    }

    private func install(_ theme: Kopuz_V1_CommunityTheme) {
        installingID = theme.id
        installError = nil
        let task = Preferences.shared.saveTheme(id: "community-" + theme.id, name: theme.name, vars: theme.vars)
        Task {
            let refusal = await task.value
            installingID = nil
            if let refusal {
                installError = refusal
            } else {
                dismiss()
            }
        }
    }
}

/// Compact 3-part swatch showing background, text, and accent so Light vs Dark is obvious at a glance.
private struct ThemeSwatch: View {
    let vars: ThemeColors.Variables

    var body: some View {
        let bg = Color(hex: vars["bg"] ?? "") ?? Color(nsColor: .windowBackgroundColor)
        let accent = Color(hex: vars["accent"] ?? "") ?? .accentColor
        let text = Color(hex: vars["text"] ?? "") ?? .primary
        ZStack {
            RoundedRectangle(cornerRadius: 6, style: .continuous)
                .fill(bg)
            HStack(spacing: 3) {
                Circle().fill(accent).frame(width: 8, height: 8)
                Circle().fill(text).frame(width: 6, height: 6)
            }
        }
        .frame(width: 28, height: 22)
        .overlay {
            RoundedRectangle(cornerRadius: 6, style: .continuous)
                .strokeBorder(.primary.opacity(0.18), lineWidth: 0.75)
        }
        .accessibilityHidden(true)
    }
}
