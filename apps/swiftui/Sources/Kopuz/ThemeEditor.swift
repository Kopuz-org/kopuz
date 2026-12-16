import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

struct ThemeEditor: View {
    private enum Change {
        case open(String?)
        case cancel
        case delete
        case load(ThemeDocument)
        case reset
    }

    private var prefs: Preferences { .shared }
    @Environment(\.dismiss) private var dismiss
    @State private var selected: String?
    @State private var draft: ThemeDocument
    @State private var original: ThemeDocument
    @State private var pending: Change?
    @State private var confirming = false
    @State private var preview = false
    @State private var dark: Bool
    @State private var seed: Color
    @State private var author = ""
    @State private var details = ""
    @State private var submitting = false
    @State private var result: String?
    @State private var problem: String?
    @State private var imageTask: Task<Void, Never>?

    init(id: String?, name: String, vars: ThemeColors.Variables) {
        let doc = ThemeDocument(name: name, vars: vars)
        _selected = State(initialValue: id)
        _draft = State(initialValue: doc)
        _original = State(initialValue: doc)
        _dark = State(initialValue: ThemeColors.scheme(Color(hex: vars["bg"] ?? "") ?? .black) == .dark)
        _seed = State(initialValue: Color(hex: vars["accent"] ?? "") ?? .accentColor)
    }

    private var name: String { draft.name.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var dirty: Bool { draft != original }
    private var deleting: Bool { if case .delete = pending { true } else { false } }
    private var saved: [String] {
        let themes = prefs.config.customThemes
        return themes.keys.sorted {
            (themes[$0]?.name ?? $0).localizedStandardCompare(themes[$1]?.name ?? $1) == .orderedAscending
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            HSplitView {
                sidebar
                editor
            }
            HStack {
                Button("Cancel", role: .cancel) { choose(.cancel) }.keyboardShortcut(.cancelAction)
                if dirty { Text("Edited").foregroundStyle(.secondary) }
                Spacer()
                Button("Reset") { choose(.reset) }.disabled(!dirty)
                Button("Save") {
                    prefs.saveTheme(id: selected, name: name, vars: draft.vars)
                    dismiss()
                }
                .setting(.customThemes)
                .disabled(name.isEmpty || prefs.view == nil)
                .keyboardShortcut(.defaultAction)
            }
            .padding()
        }
        .frame(minWidth: 804, idealWidth: 860, minHeight: 450, idealHeight: 600)
        .interactiveDismissDisabled(dirty)
        .confirmationDialog(deleting ? "Delete this theme?" : "Discard unsaved changes?",
                            isPresented: Binding(get: { pending != nil }, set: { if !$0 { pending = nil } }),
                            presenting: pending) { next in
            Button(deleting ? "Delete" : "Discard", role: .destructive) { change(next) }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog("Publish this theme, author name and description to the community?", isPresented: $confirming) {
            Button("Submit") { submit() }
        }
        .onChange(of: preview ? draft.vars : nil) { _, variables in
            prefs.window.preview = variables.map { WindowTheme($0) }
        }
        .onDisappear {
            imageTask?.cancel()
            prefs.window.preview = nil
        }
    }

    private var sidebar: some View {
        List(selection: Binding(get: { selected }, set: { id in
            if let id, id != selected { choose(.open(id)) }
        })) {
            Section("Saved Themes") {
                ForEach(saved, id: \.self) { id in
                    let theme = prefs.config.customThemes[id]
                    Label {
                        Text(theme?.name ?? id)
                    } icon: {
                        Circle().fill(Color(hex: theme?.vars["accent"] ?? "") ?? .accentColor)
                            .frame(width: 14, height: 14)
                    }.tag(id)
                }
            }
        }
        .listStyle(.sidebar)
        .bottomBar {
            HStack {
                Button("New Theme", systemImage: "plus") { choose(.open(nil)) }
                Spacer()
                Button("Delete", systemImage: "trash", role: .destructive) { choose(.delete) }
                    .labelStyle(.iconOnly)
                    .disabled(selected == nil || selected == prefs.config.theme && prefs.lock(.theme) != nil)
                    .setting(.customThemes)
            }.padding()
        }
        .frame(minWidth: 174, idealWidth: 188, maxWidth: 202)
    }

    private var editor: some View {
        GroupedSettingsForm {
            Section {
                TextField("Name", text: $draft.name)
                HStack {
                    Button("Duplicate") {
                        new(ThemeDocument(name: name.isEmpty ? "My Custom Theme" : "Copy of \(name)", vars: draft.vars))
                    }
                    Button("Import…") { importFile() }
                    Button("Export…") {
                        do { try draft.export() } catch { problem = error.localizedDescription }
                    }
                }
                if let problem { Text(problem).foregroundStyle(.red) }
            }
            Section("Quick Start") {
                HStack {
                    ColorPicker("Seed", selection: $seed, supportsOpacity: false)
                    Picker("Appearance", selection: $dark) {
                        Text("Dark").tag(true)
                        Text("Light").tag(false)
                    }
                    .labelsHidden().pickerStyle(.segmented).fixedSize()
                    Button("Generate") {
                        imageTask?.cancel()
                        draft.vars = ThemeColors.generated(from: seed, dark: dark)
                    }
                }
                HStack {
                    Menu("From Preset") {
                        ForEach(ThemeColors.builtIns, id: \.id) { theme in
                            Button(ThemeColors.title(theme.id)) { apply(theme.vars) }
                        }
                    }.fixedSize()
                    Button("From Image…") { pickImage() }
                    Button("From Cover") { useCover() }
                        .disabled(Daemon.shared.playingArtwork == nil)
                }
            }
            Section("Preview") {
                ThemeSample(vars: draft.vars)
                Toggle("Live Preview", isOn: $preview)
                if let ratio = ThemeColors.minimumContrast(draft.vars), ratio < 4.5 {
                    Label("Low contrast (\(ratio, format: .number.precision(.fractionLength(2))) to 1). Aim for at least 4.5 to 1.",
                          systemImage: "exclamationmark.triangle")
                }
            }
            Section("Colors") {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 246), spacing: 22)], spacing: 10) {
                    ForEach(ThemeColors.keys, id: \.self) { key in
                        ThemeColorField(key: key, value: Binding(
                            get: { draft.vars[key] ?? "" }, set: { draft.vars[key] = $0 }
                        ))
                    }
                }
            }
            DisclosureGroup("Share with the Community") {
                TextField("Author", text: $author)
                TextField("Description", text: $details)
                Button("Submit…") { confirming = true }
                    .disabled(submitting || author.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || name.isEmpty)
                if let result { Text(result) }
            }
        }
    }

    private func choose(_ action: Change) {
        if case .delete = action { pending = action }
        else if dirty { pending = action }
        else { change(action) }
    }

    private func change(_ action: Change) {
        imageTask?.cancel()
        problem = nil
        result = nil
        switch action {
        case .cancel: dismiss()
        case .reset:
            draft = original
            apply(draft.vars)
        case .load(let doc): new(doc)
        case .delete:
            if let selected { prefs.deleteTheme(id: selected) }
            change(.open(nil))
        case .open(let id):
            let custom = id.flatMap { prefs.config.customThemes[$0] }
            selected = id
            draft = ThemeDocument(name: custom?.name ?? "", vars: custom?.vars ?? [:])
            original = draft
            apply(draft.vars)
        }
    }

    private func new(_ doc: ThemeDocument) {
        imageTask?.cancel()
        selected = nil
        original = ThemeDocument(name: "", vars: [:])
        draft = doc
        apply(doc.vars)
    }

    private func apply(_ vars: ThemeColors.Variables) {
        imageTask?.cancel()
        draft.vars = vars
        seed = Color(hex: vars["accent"] ?? "") ?? .accentColor
        dark = ThemeColors.scheme(Color(hex: vars["bg"] ?? "") ?? .black) == .dark
    }

    private func importFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do { choose(.load(try ThemeDocument(importing: url))) }
        catch { problem = error.localizedDescription }
    }

    private func pickImage() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        imageTask?.cancel()
        generate(from: NSImage(contentsOf: url))
    }

    private func useCover() {
        guard let art = Daemon.shared.playingArtwork else { return }
        imageTask?.cancel()
        imageTask = Task {
            let image = await ArtworkStore.shared.image(for: art, hq: false, pixels: 64, scale: 1, api: Daemon.shared.api)
            if !Task.isCancelled { generate(from: image) }
        }
    }

    private func generate(from image: NSImage?) {
        guard let image, let samples = CoverWash.sample(image), let first = samples.first else {
            problem = String(localized: "Couldn’t read colors from this image.")
            return
        }
        problem = nil
        seed = ThemeColors.artworkAccent(samples, scheme: dark ? .dark : .light) ?? first
        draft.vars = ThemeColors.generated(from: seed, dark: dark)
    }

    private func submit() {
        let submission = Kopuz_V1_ThemeSubmission.with {
            $0.name = name
            $0.author = author
            $0.description_p = details
            $0.vars = draft.vars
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

private struct ThemeColorField: View {
    let key: String
    @Binding var value: String
    @State private var input = ""
    @FocusState private var editing: Bool

    private var title: String {
        key == "bg" ? String(localized: "Background") : key.replacingOccurrences(of: "-", with: " ").capitalized
    }

    var body: some View {
        HStack(spacing: 8) {
            ColorPicker(title, selection: Binding(
                get: { Color(hex: value) ?? .primary },
                set: { value = ThemeColors.hex($0) }
            ), supportsOpacity: false)
            TextField("\(title) Hex", text: $input)
                .textFieldStyle(.roundedBorder)
                .labelsHidden()
                .font(.body.monospaced())
                .frame(width: 88)
                .focused($editing)
                .onChange(of: value, initial: true) { _, value in
                    if ThemeColors.normalizedHex(input) != value { input = value }
                }
                .onChange(of: input) { _, text in
                    if editing, let valid = ThemeColors.normalizedHex(text) { value = valid }
                }
                .onChange(of: editing) { _, active in if !active { commit() } }
                .onSubmit { commit() }
                .submitScope()
        }
    }

    private func commit() {
        if let valid = ThemeColors.normalizedHex(input) { value = valid }
        input = value
    }
}

private struct ThemeSample: View {
    let vars: ThemeColors.Variables

    var body: some View {
        let colors = vars.compactMapValues(Color.init(hex:))
        HStack(spacing: 12) {
            Image(systemName: "music.note")
                .font(.title2)
                .foregroundStyle(colors["accent"] ?? .accentColor)
                .frame(width: 48, height: 48)
                .background(colors["raised"] ?? .gray, in: .rect(cornerRadius: 8))
            VStack(alignment: .leading, spacing: 4) {
                Text("Now Playing").font(.headline).foregroundStyle(colors["text"] ?? .primary)
                Text("Artist and album").foregroundStyle(colors["text-muted"] ?? .secondary)
            }
            Spacer()
            Image(systemName: "heart.fill").foregroundStyle(colors["highlight"] ?? .pink)
        }
        .padding()
        .background(colors["bg"] ?? .black, in: .rect(cornerRadius: 10))
    }
}
