import CoreText
import SwiftUI
import UniformTypeIdentifiers

struct InterfaceScale: ViewModifier {
    static let values = [80, 90, 100, 110, 125, 140]
    @WindowSetting private var percent: Int
    @WindowSetting("appearance.font") private var family = ""
    @State private var font: Font?

    init(scaleKey: String = "interface.scale") {
        _percent = WindowSetting(wrappedValue: 100, scaleKey)
    }

    private struct Choice: Equatable {
        let family: String
        let path: String
        let size: CGFloat
    }

    static func overrideSize(at percent: Int) -> ControlSize? {
        switch percent {
        case 80, 90: .small
        case 125, 140: .large
        default: nil
        }
    }

    func body(content: Content) -> some View {
        let ratio = Self.values.contains(percent) ? CGFloat(percent) / 100 : 1
        let choice = Choice(family: family, path: Preferences.shared.window.fontPath, size: NSFont.systemFontSize * ratio)
        // Keep the navigation stack and the Settings scroll position when a font changes.
        let size = Self.overrideSize(at: percent)
        let dynamic: DynamicTypeSize? = switch percent {
        case 80: .small
        case 90: .medium
        case 110: .xLarge
        case 125: .xxLarge
        case 140: .xxxLarge
        default: nil
        }
        content
            .transformEnvironment(\.self) { environment in
                // Mutate only overridden fields. Writing controlSize back at 100% opts
                // the entire toolbar out of automatic sizing, even with its inherited value.
                if let size { environment.controlSize = size }
                if let dynamic {
                    environment.dynamicTypeSize = dynamic
                    environment.defaultMinListRowHeight *= ratio
                    if font == nil { environment.font = .system(size: choice.size) }
                }
                if let font { environment.font = font }
            }
            .task(id: choice) {
                if let installed = InterfaceFont.installed(choice.family, size: choice.size) {
                    font = Font(installed)
                } else if !choice.path.isEmpty {
                    let loaded = await InterfaceFont.load(choice.path, size: choice.size)
                    guard !Task.isCancelled else { return }
                    if loaded == nil {
                        Daemon.shared.raise(.init(level: .error, text: fluent("mac_could_not_load_the_selected_font_file")))
                    }
                    font = loaded
                } else {
                    font = nil
                }
            }
    }
}

struct InterfacePreferences: View {
    @WindowSetting("interface.scale") private var scale = 100
    @WindowSetting("artists.similar") private var showSimilar = true

    var body: some View {
        Section(fluent("settings_group_interface")) {
            Picker(fluent("interface_scale"), selection: $scale) {
                ForEach(InterfaceScale.values, id: \.self) { value in Text("\(value)%").tag(value) }
            }
            .settingTarget("scale")
            Toggle(fluent("mac_show_similar_artists"), isOn: $showSimilar).settingTarget("similar")
            InterfaceFontSettings()
            InterfaceReset(.general)
        }
    }
}

/// Family names override a file only when macOS can actually resolve them.
/// A Core Text descriptor keeps file fonts private to this process.
@MainActor enum InterfaceFont {
    static func installed(_ family: String, size: CGFloat) -> NSFont? {
        guard !family.isEmpty else { return nil }
        return NSFont(name: family, size: size)
            ?? NSFontManager.shared.font(withFamily: family, traits: [], weight: 5, size: size)
    }

    @concurrent nonisolated static func load(_ path: String, size: CGFloat) async -> Font? {
        let url = URL(filePath: path) as CFURL
        guard let descriptors = CTFontManagerCreateFontDescriptorsFromURL(url) as? [CTFontDescriptor],
              let descriptor = descriptors.first else { return nil }
        return Font(CTFontCreateWithFontDescriptor(descriptor, size, nil))
    }
}

private struct InterfaceFontSettings: View {
    @WindowSetting("appearance.font") private var family = ""
    @State private var draft = ""
    @FocusState private var focused: Bool

    var body: some View {
        let text = Binding(get: { draft }, set: { value in
            draft = value
            // Accessibility can replace a field's value without beginning an edit.
            if !focused { apply() }
        })
        TextField(fluent("mac_font_family"), text: text, prompt: Text(fluent("theme_mode_system")))
            .focused($focused)
            .onAppear { draft = family }
            .onChange(of: family) { draft = family }
            .onChange(of: focused) { if !focused { apply() } }
            .onSubmit { apply() }
            .onDisappear { apply() }
            .settingTarget("font")
        if !family.isEmpty, InterfaceFont.installed(family, size: 13) == nil {
            Text(fluent("mac_font_not_found_using_the_fallback_font")).foregroundStyle(.secondary)
        }
    }

    private func apply() {
        let value = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        if value != family { family = value }
        draft = value
    }
}

struct FontFileSettings: View {
    private var prefs: Preferences { .shared }
    @WindowSetting("appearance.font") private var family = ""
    @State private var choosing = false

    var body: some View {
        let path = prefs.config.customFontPath
        Section(Strings.label("interface_font", "Interface Font")) {
            LabeledContent(fluent("mac_font_file")) {
                HStack {
                    if !path.isEmpty {
                        Text(path).lineLimit(1).truncationMode(.middle).help(path)
                        Button(fluent("remove")) { prefs.edit(.customFontPath("")) }
                    }
                    Button(fluent("choose_font") + "…") { choosing = true }
                }
            }
            .setting(.customFontPath)
            if !path.isEmpty, !family.isEmpty, InterfaceFont.installed(family, size: 13) != nil {
                Text(fluent("mac_the_installed_family_takes_precedence_over")).foregroundStyle(.secondary)
            }
        }
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.font]) { result in
            switch result {
            case .success(let url): prefs.edit(.customFontPath(url.path))
            case .failure(let error): Daemon.shared.raise(.init(level: .error, text: error.localizedDescription))
            }
        }
    }
}
