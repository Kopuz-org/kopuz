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
    /// What the theme lays over Liquid Glass and over the sidebar and inspector materials. Nil
    /// leaves the system's own.
    @Entry var glassTint: Color? = nil
    @Entry var columnTint: Color? = nil
}

struct AppAppearance: ViewModifier {
    @State private var live: ThemeColors.Variables = [:]
    @State private var samples: [Color] = []
    @Environment(\.colorScheme) private var scheme
    @Environment(\.colorSchemeContrast) private var contrast

    func body(content: Content) -> some View {
        let config = Preferences.shared.config
        let track = config.theme == "album-art" ? Daemon.shared.track : nil
        let art = track?.hasArtwork == true ? track?.artwork : nil
        let path = config.theme == "live" ? config.liveThemePath : nil
        let bg = contrast == .increased ? nil : ThemeColors.background(for: config, live: live).flatMap(Color.init(hex:))
        let coverAccent = art != nil && contrast != .increased ? ThemeColors.artworkAccent(samples, scheme: scheme) : nil
        let vars = config.theme == "live" ? live : (bg == nil ? [:] : ThemeColors.vars(for: config))
        let palette: [String: Color] = contrast == .increased ? [:] : vars.compactMapValues(Color.init(hex:))
        // The album-art theme has no palette: the cover gives it an accent, and a deep shade of
        // the same hue for glass and the columns, where the accent itself would wash them out.
        let colors: [String: Color] = coverAccent.map { ["accent": $0, "accent-soft": $0] } ?? palette
        let coverSurface: Color? = coverAccent.flatMap { ThemeColors.surface(of: $0, scheme: scheme) }
        let surface: Color? = colors["bg"]
        let glassTint: Color? = surface?.opacity(0.85) ?? coverSurface?.opacity(0.55)
        let columnTint: Color? = surface?.opacity(0.82) ?? coverSurface?.opacity(0.35)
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
            .task(id: art) {
                guard let art else { samples = []; return }
                let image = await ArtworkStore.shared.image(for: art, hq: false, pixels: 64, scale: 1, api: Daemon.shared.api)
                guard !Task.isCancelled else { return }
                samples = image.flatMap { CoverWash.sample($0) } ?? []
            }
            .task(id: path) {
                live = [:]
                guard let path else { return }
                var last: Date?
                while !Task.isCancelled {
                    if let (date, vars) = await ThemeColors.readLive(path: path, since: last) {
                        guard !Task.isCancelled else { return }
                        live = vars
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
    @Environment(\.appearsActive) private var active

    // The system drops a glass tint while the window is inactive, so the theme's color is
    // painted over the glass there instead.
    func body(content: Content) -> some View {
        content
            .background { if !active, let tint { shape.fill(tint) } }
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
            content.buttonStyle(.glass)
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
    @State private var editing = false
    @State private var editingNew = false
    @State private var community = false
    @State private var removing = false
    @State private var error: String?

    var body: some View {
        let config = prefs.config
        let custom = config.customThemes[config.theme]
        let normalizedTheme = (config.theme.isEmpty || config.theme == "default") ? "system" : config.theme
        let knownTheme = ["system", "album-art", "live"].contains(normalizedTheme)
            || ThemeColors.builtIns.dropFirst().contains(where: { $0.id == normalizedTheme })
            || config.customThemes[normalizedTheme] != nil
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
                Picker("Colors", selection: Binding(
                    get: { normalizedTheme },
                    set: { value in prefs.edit(.theme(value)) { $0.theme = value } }
                )) {
                    Text("System").tag("system")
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
                    if !knownTheme {
                        Divider()
                        Text(normalizedTheme).tag(normalizedTheme)
                    }
                }.setting(.theme)
                if config.theme == "live" {
                    LabeledContent("JSON File") {
                        HStack(spacing: 8) {
                            Text(ThemeColors.liveURL(config.liveThemePath).path)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Button("Choose…") { chooseFile(live: true) }
                            Button("Reset") { prefs.edit(.liveThemePath("")) }
                        }
                    }.setting(.liveThemePath)
                }
                HStack {
                    Button("New Theme…") {
                        editingNew = true
                        editing = true
                    }
                    if custom != nil {
                        Button("Edit Theme…") {
                            editingNew = false
                            editing = true
                        }
                    }
                    Button("Import…") { chooseFile(live: false) }
                    if custom != nil {
                        Button("Delete…", role: .destructive) { removing = true }
                            .disabled(prefs.lock(.theme) != nil)
                    }
                }.setting(.customThemes)
                HStack {
                    Button("Export Current Theme…") { export() }
                    Button("Browse Community Themes…") { community = true }
                }
                if let error {
                    Text(error)
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .sheet(isPresented: $editing) {
            ThemeEditor(
                id: editingNew ? nil : (custom == nil ? nil : config.theme),
                name: editingNew ? "" : (custom?.name ?? ""),
                vars: ThemeColors.vars(for: config)
            )
        }
        .sheet(isPresented: $community) { CommunityThemes() }
        .confirmationDialog("Delete this theme?", isPresented: $removing) {
            Button("Delete", role: .destructive) {
                prefs.editAll([.theme("default"), .customThemes(.with { $0.delete = .with { $0.name = config.theme } })])
            }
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
    @State private var confirming = false
    @State private var submitting = false
    @State private var result: String?
    @State private var saving = false
    @State private var error: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let trimmedName = name.trimmingCharacters(in: .whitespaces)
        let trimmedAuthor = author.trimmingCharacters(in: .whitespaces)
        VStack(spacing: 0) {
            GroupedSettingsForm {
                Section {
                    TextField("Name", text: $name)
                }
                Section("Colors") {
                    ForEach(ThemeColors.keys, id: \.self) { key in
                        ColorPicker(key.replacingOccurrences(of: "-", with: " ").capitalized, selection: Binding(
                            get: { Color(hex: vars[key] ?? "") ?? .primary },
                            set: { vars[key] = ThemeColors.hex($0) }
                        ), supportsOpacity: false)
                    }
                }
                Section {
                    DisclosureGroup("Share with the Community") {
                        TextField("Author", text: $author)
                        TextField("Description", text: $details)
                        Button("Submit…") { confirming = true }
                            .disabled(submitting || trimmedAuthor.isEmpty || trimmedName.isEmpty)
                        if let result {
                            Text(result)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
            }
            .disabled(saving)
            Divider()
            HStack {
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction).disabled(saving)
                Spacer()
                if let error {
                    Text(error)
                        .font(.caption)
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                }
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
            .padding(16)
        }
        .frame(width: 460, height: 540)
        .interactiveDismissDisabled(saving)
        .confirmationDialog("Publish this theme, author name and description to the community?", isPresented: $confirming) {
            Button("Submit") { submit() }
        }
    }

    private func submit() {
        let submission = Kopuz_V1_ThemeSubmission.with {
            $0.name = name.trimmingCharacters(in: .whitespaces)
            $0.author = author.trimmingCharacters(in: .whitespaces)
            $0.description_p = details.trimmingCharacters(in: .whitespaces)
            $0.vars = vars
        }
        submitting = true
        Task {
            defer { submitting = false }
            guard let api = Daemon.shared.api else {
                result = fluent("daemon_unreachable")
                return
            }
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
        let locked = Preferences.shared.lock(.customThemes)
        VStack(spacing: 12) {
            Text("Community Themes").font(.headline)
            if let locked {
                LockNote(text: locked)
                    .frame(maxWidth: .infinity, alignment: .leading)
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
                }
                List(catalog.themes, id: \.id) { theme in
                    HStack {
                        Circle().fill(Color(hex: theme.vars["accent"] ?? "") ?? .secondary).frame(width: 20, height: 20)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(theme.name).bold()
                            if !theme.author.isEmpty {
                                Text(theme.author).font(.callout).foregroundStyle(.secondary)
                            }
                            if !theme.description_p.isEmpty {
                                Text(theme.description_p)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                        Spacer()
                        Button("Install") {
                            Preferences.shared.saveTheme(id: "community-" + theme.id, name: theme.name, vars: theme.vars)
                            dismiss()
                        }
                        .disabled(locked != nil)
                    }
                }
                .listStyle(.bordered)
                .overlay {
                    if catalog.themes.isEmpty {
                        ContentUnavailableView("No Themes Available", systemImage: "paintpalette")
                    }
                }
            } else {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            HStack {
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            }
        }
        .padding(16)
        .frame(width: 480, height: 420)
        .task {
            guard let api = Daemon.shared.api else {
                error = fluent("daemon_unreachable")
                return
            }
            do { catalog = try await api.getCommunityThemes(.init()) }
            catch { self.error = Daemon.describe(error) }
        }
    }
}
