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
        let vars = raw.filter { keys.contains($0.key) && Color(hex: $0.value) != nil }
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

struct AppLanguage: ViewModifier {
    func body(content: Content) -> some View {
        let saved = Preferences.shared.window.language
        let code = Strings.selected == "gr" ? "el" : Strings.selected
        let locale = saved.isEmpty || saved == "auto" ? Locale.autoupdatingCurrent : Locale(identifier: code)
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
    private(set) var reduceAnimations = false
    private(set) var showRowImages = false
    private(set) var showSourceToggle = true
    private(set) var playerBarAtTop = false
    private(set) var fullscreenUsePlayerBar = false
    private(set) var autoCheckUpdates = false
    private(set) var theme = WindowTheme()
    private(set) var usesArtwork = false
    private(set) var livePath: String?
    @ObservationIgnored private var variables: ThemeColors.Variables = [:]

    func update(_ config: Kopuz_V1_Config) {
        language = config.language
        reduceAnimations = config.reduceAnimations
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
    let colors: [String: Color]
    let scheme: ColorScheme?
    let glass: Color?
    let column: Color?
    let artwork: Color?

    init(_ variables: ThemeColors.Variables = [:]) {
        colors = variables.compactMapValues(Color.init(hex:))
        let background = colors["bg"]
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
    }
}

extension EnvironmentValues {
    @Entry var windowTheme = WindowTheme()
    var themeColors: [String: Color] { windowTheme.colors }
    var artworkAccent: Color? { windowTheme.artwork }
    var glassTint: Color? { windowTheme.glass }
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
        let art = window.usesArtwork ? Daemon.shared.playingArtwork.map { Cover(ref: $0, scheme: scheme) } : nil
        let path = window.livePath
        let theme: WindowTheme = if let path, let live, live.path == path {
            live.theme
        } else if art != nil {
            cover
        } else {
            window.theme
        }
        let foreground = contrast == .increased ? WindowTheme() : theme
        content
            .modifier(AppLanguage())
            .preferredColorScheme(theme.scheme)
            .background(theme.colors["bg"] ?? Color(nsColor: .windowBackgroundColor))
            .environment(\.windowTheme, foreground)
            .tint(foreground.colors["accent"])
            .task(id: art) {
                guard let art else {
                    if cover.artwork != nil { cover = WindowTheme() }
                    return
                }
                let image = await ArtworkStore.shared.image(for: art.ref, hq: false, pixels: 64, scale: 1, api: Daemon.shared.api)
                guard !Task.isCancelled else { return }
                let samples = image.flatMap { CoverWash.sample($0) } ?? []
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

    func body(content: Content) -> some View {
        content.glassEffect(glass.themed(tint), in: shape)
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
    @Environment(\.artworkAccent) private var accent
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        if let accent {
            LinearGradient(colors: [accent.opacity(0.15), accent.opacity(0.03)],
                           startPoint: .topLeading, endPoint: .bottomTrailing)
                .animation(reduceMotion || Preferences.shared.window.reduceAnimations ? nil : .easeInOut(duration: 0.5), value: accent)
                .allowsHitTesting(false)
                .accessibilityHidden(true)
        }
    }
}

struct AppearanceSettings: View {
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
                Text("This macOS preview is in English. The selected language applies to shared labels and messages.")
                    .foregroundStyle(.secondary)
            }
            Section("Theme") {
                Picker("Colors", selection: prefs.binding(\.theme) { .theme($0) }) {
                    Text("System").tag(config.theme == "default" ? "default" : "system")
                    Text("Album Artwork").tag("album-art")
                    Text("Live Theme").tag("live")
                    Divider()
                    ForEach(ThemeColors.builtIns.dropFirst(), id: \.id) { item in
                        Text(item.id == "amoled" ? "AMOLED" : item.id.replacingOccurrences(of: "-", with: " ").capitalized).tag(item.id)
                    }
                    if !config.customThemes.isEmpty {
                        Divider()
                        ForEach(config.customThemes.keys.sorted(), id: \.self) { id in
                            Text(config.customThemes[id]?.name ?? id).tag(id)
                        }
                    }
                }.setting(.theme)
                if config.theme == "live" {
                    LabeledContent("JSON File") {
                        Text(ThemeColors.liveURL(config.liveThemePath).path).lineLimit(1).truncationMode(.middle)
                        Button("Choose…") { chooseFile(live: true) }
                        Button("Reset") { prefs.edit(.liveThemePath("")) }
                    }.setting(.liveThemePath)
                }
                HStack {
                    Button(custom == nil ? "Create Theme…" : "Edit Theme…") { editing = true }
                    Button("Import…") { chooseFile(live: false) }
                    Button("Export…") { export() }
                    if custom != nil {
                        Button("Delete…", role: .destructive) { removing = true }
                    }
                }.setting(.customThemes)
                Button("Browse Community Themes…") { community = true }
                if let error { Text(error).foregroundStyle(.red) }
            }
        }
        .sheet(isPresented: $editing) {
            ThemeEditor(id: custom == nil ? nil : config.theme, name: custom?.name ?? "", vars: ThemeColors.vars(for: config))
        }
        .sheet(isPresented: $community) { CommunityThemes() }
        .confirmationDialog("Delete this theme?", isPresented: $removing) {
            Button("Delete", role: .destructive) {
                prefs.editAll([.theme("default"), .customThemes(.with { $0.delete = .with { $0.name = config.theme } })])
            }.disabled(prefs.lock(.theme) != nil)
        }
    }

    private func chooseFile(live: Bool) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let vars = try ThemeColors.parse(Data(contentsOf: url))
            error = nil
            if live { prefs.edit(.liveThemePath(url.path)) }
            else { prefs.saveTheme(name: url.deletingPathExtension().lastPathComponent, vars: vars) }
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func export() {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.json]
        panel.nameFieldStringValue = "Theme.json"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let data = try JSONSerialization.data(withJSONObject: ThemeColors.vars(for: prefs.config), options: [.prettyPrinted, .sortedKeys])
            try data.write(to: url, options: .atomic)
            error = nil
        } catch { self.error = error.localizedDescription }
    }
}

private extension Preferences {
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

private struct ThemeEditor: View {
    let id: String?
    @State var name: String
    @State var vars: ThemeColors.Variables
    @State private var author = ""
    @State private var details = ""
    @State private var confirming = false
    @State private var submitting = false
    @State private var result: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        GroupedSettingsForm {
            TextField("Name", text: $name)
            Section("Colors") {
                ForEach(ThemeColors.keys, id: \.self) { key in
                    ColorPicker(key.replacingOccurrences(of: "-", with: " ").capitalized, selection: Binding(
                        get: { Color(hex: vars[key] ?? "") ?? .primary },
                        set: { vars[key] = ThemeColors.hex($0) }
                    ), supportsOpacity: false)
                }
            }
            DisclosureGroup("Share with the Community") {
                TextField("Author", text: $author)
                TextField("Description", text: $details)
                Button("Submit…") { confirming = true }.disabled(submitting || author.isEmpty || name.isEmpty)
                if let result { Text(result) }
            }
        }
        .frame(width: 460, height: 480)
        .confirmationDialog("Publish this theme, author name and description to the community?", isPresented: $confirming) {
            Button("Submit") { submit() }
        }
        HStack {
            Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
            Spacer()
            Button("Save") {
                Preferences.shared.saveTheme(id: id, name: name, vars: vars)
                dismiss()
            }.disabled(name.trimmingCharacters(in: .whitespaces).isEmpty).keyboardShortcut(.defaultAction)
        }.padding()
    }

    private func submit() {
        let submission = Kopuz_V1_ThemeSubmission.with {
            $0.name = name
            $0.author = author
            $0.description_p = details
            $0.vars = vars
        }
        submitting = true
        Task {
            defer { submitting = false }
            guard let api = Daemon.shared.api else { return }
            do {
                _ = try await api.submitCommunityTheme(submission)
                result = String(localized: "Theme submitted.")
            } catch { result = Daemon.describe(error) }
        }
    }
}

private struct CommunityThemes: View {
    @Environment(\.dismiss) private var dismiss
    @State private var catalog: Kopuz_V1_ThemeCatalog?
    @State private var error: String?

    var body: some View {
        VStack {
            Text("Community Themes").font(.headline)
            if let error { Text(error) }
            if let catalog {
                if catalog.hasMarketplaceError { Text(catalog.marketplaceError) }
                List(catalog.themes, id: \.id) { theme in
                    HStack {
                        Circle().fill(Color(hex: theme.vars["accent"] ?? "") ?? .secondary).frame(width: 20)
                        VStack(alignment: .leading) {
                            Text(theme.name).bold()
                            Text(theme.author).foregroundStyle(.secondary)
                            Text(theme.description_p).font(.caption)
                        }
                        Spacer()
                        Button("Install") {
                            Preferences.shared.saveTheme(id: "community-" + theme.id, name: theme.name, vars: theme.vars)
                            dismiss()
                        }.setting(.customThemes)
                    }
                }
                .overlay { if catalog.themes.isEmpty { Text("No themes available") } }
            } else if error == nil { ProgressView() }
            Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
        }
        .padding()
        .frame(width: 480, height: 420)
        .task {
            do { catalog = try await Daemon.shared.api?.getCommunityThemes(.init()) }
            catch { self.error = Daemon.describe(error) }
        }
    }
}
