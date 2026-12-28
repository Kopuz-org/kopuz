import KopuzProto
import SwiftUI
import Synchronization

typealias FieldSpec = Kopuz_V1_FieldSpec

/// The answers to a form the daemon describes: each field's value by key, starting from the
/// values the daemon filled in.
struct FormAnswers: Equatable {
    var values: [String: String] = [:]

    init(_ fields: [FieldSpec] = []) {
        for field in fields where field.hasValue {
            values[field.key] = field.value
        }
    }

    static func == (lhs: FormAnswers, rhs: FormAnswers) -> Bool {
        lhs.normalized == rhs.normalized
    }

    private var normalized: [String: String] {
        values.filter { !$0.value.isEmpty }
    }

    subscript(key: String) -> String {
        get { values[key, default: ""] }
        set { values[key] = newValue }
    }

    /// The answers as the daemon takes them, without the fields a condition hides.
    func fieldValues(_ fields: [FieldSpec], secrets: Bool) -> [Kopuz_V1_FieldValue] {
        fields
            .filter { visible($0) && ($0.kind.tag == .secret) == secrets && $0.kind.tag != .note }
            .compactMap { field in
                guard let value = values[field.key] else { return nil }
                return .with {
                    $0.key = field.key
                    $0.value = value
                }
            }
    }

    /// Only the answers that differ from what the daemon holds, which leaves an absent key alone.
    /// Sending the rest too would refuse the whole save when one of them is pinned.
    func changes(from fields: [FieldSpec]) -> [Kopuz_V1_FieldValue] {
        (fieldValues(fields, secrets: false) + fieldValues(fields, secrets: true)).filter { answer in
            fields.contains { $0.key == answer.key && ($0.hasValue ? $0.value : "") != answer.value }
        }
    }

    /// These answers over fields the daemon has since changed: what was typed stays, the rest is taken.
    func rebased(from old: [FieldSpec], to new: [FieldSpec]) -> FormAnswers {
        let before = FormAnswers(old)
        var after = FormAnswers(new)
        for field in new where self[field.key] != before[field.key] { after[field.key] = self[field.key] }
        return after
    }

    func visible(_ field: FieldSpec) -> Bool {
        guard field.hasShowWhen else { return true }
        return values[field.showWhen.key, default: ""] == field.showWhen.value
    }
}

/// The rows of a daemon-described form, grouped into sections where the fields name one. Lives
/// inside a `Form`.
struct SchemaFields: View {
    let fields: [FieldSpec]
    @Binding var answers: FormAnswers
    var problems: [String: String] = [:]
    var remote: Source?

    private struct FieldSection: Identifiable {
        let id: String
        let title: String
        var fields: [FieldSpec]
    }

    var body: some View {
        let shown = fields.filter(answers.visible)
        ForEach(sections(shown)) { section in
            Section {
                ForEach(section.fields, id: \.key) { field in
                    SchemaField(field: field, value: $answers[field.key], problem: problems[field.key], remote: remote)
                }
            } header: {
                if !section.title.isEmpty { Text(section.title) }
            }
        }
    }

    private func sections(_ fields: [FieldSpec]) -> [FieldSection] {
        var groups: [FieldSection] = []
        for field in fields {
            if field.hasSection {
                groups.append(FieldSection(id: field.key, title: field.section.string, fields: [field]))
            } else if groups.isEmpty {
                groups.append(FieldSection(id: field.key, title: "", fields: [field]))
            } else {
                groups[groups.count - 1].fields.append(field)
            }
        }
        return groups
    }
}

struct SchemaField: View {
    let field: FieldSpec
    @Binding var value: String
    let problem: String?
    let remote: Source?

    private var lock: String? {
        field.hasConfigKey ? Preferences.shared.lock(named: field.configKey) : nil
    }

    private var label: String {
        field.label.string
    }

    private var placeholder: Text? {
        field.hasPlaceholder ? Text(field.placeholder.string) : nil
    }

    private var helpText: String? {
        field.hasHelp && field.kind.tag != .note ? field.help.string : nil
    }

    private var hasAnnotation: Bool {
        lock != nil || problem != nil || helpText != nil
    }

    @ViewBuilder
    var body: some View {
        let locked = lock != nil
        switch field.kind.tag {
        case .toggle:
            Toggle(isOn: Binding(get: { value == "true" }, set: { value = $0 ? "true" : "false" })) {
                labelColumn
            }
            .disabled(locked)

        case .note:
            Text(field.hasHelp ? field.help.string : label)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

        case .directory:
            LabeledContent {
                HStack(spacing: 8) {
                    Text(value.isEmpty ? String(localized: "None") : (value as NSString).abbreviatingWithTildeInPath)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .help(value.isEmpty ? "" : value)
                    if !value.isEmpty {
                        Button("Clear") { value = "" }
                            .disabled(locked)
                    }
                    Button("Choose…") {
                        Task {
                            if let path = await chooseFolders(multiple: false).first { value = path }
                        }
                    }
                    .disabled(locked)
                }
            } label: {
                labelColumn
            }

        case .directories:
            FolderListField(
                label: label,
                help: helpText,
                lock: lock,
                problem: problem,
                value: $value,
                remote: remote
            )

        case .choice where field.kind.custom:
            LabeledContent {
                HStack(spacing: 6) {
                    TextField(label, text: $value, prompt: placeholder)
                        .labelsHidden()
                        .textFieldStyle(.roundedBorder)
                        .frame(minWidth: 150, maxWidth: 210)
                        .disabled(locked)
                    Menu {
                        ForEach(field.kind.options, id: \.value) { option in
                            Button(option.hasUnavailable ? "\(option.label.string) (\(option.unavailable.string))" : option.label.string) {
                                value = option.value
                            }
                            .disabled(option.hasUnavailable)
                        }
                    } label: {
                        Image(systemName: "chevron.down")
                            .font(.caption.weight(.semibold))
                    }
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .disabled(locked)
                    .help("Choose a preset")
                    .accessibilityLabel("Presets")
                }
            } label: {
                labelColumn
            }

        case .radio:
            if hasAnnotation {
                LabeledContent {
                    radioChoices
                        .labelsHidden()
                        .pickerStyle(.radioGroup)
                        .disabled(locked)
                } label: {
                    labelColumn
                }
            } else {
                radioChoices
                    .pickerStyle(.radioGroup)
                    .disabled(locked)
            }

        case .choice:
            if hasAnnotation {
                LabeledContent {
                    menuChoices
                        .labelsHidden()
                        .pickerStyle(.menu)
                        .disabled(locked)
                } label: {
                    labelColumn
                }
            } else {
                menuChoices
                    .pickerStyle(.menu)
                    .disabled(locked)
            }

        case .secret:
            if hasAnnotation {
                LabeledContent {
                    SecureField(label, text: $value, prompt: placeholder)
                        .labelsHidden()
                        .multilineTextAlignment(.trailing)
                        .frame(minWidth: 160, maxWidth: 240)
                        .disabled(locked)
                } label: {
                    labelColumn
                }
            } else {
                SecureField(label, text: $value, prompt: placeholder)
                    .disabled(locked)
            }

        case .url:
            if hasAnnotation {
                LabeledContent {
                    TextField(label, text: $value, prompt: placeholder)
                        .labelsHidden()
                        .multilineTextAlignment(.trailing)
                        .frame(minWidth: 160, maxWidth: 240)
                        .textContentType(.URL)
                        .autocorrectionDisabled()
                        .disabled(locked)
                } label: {
                    labelColumn
                }
            } else {
                TextField(label, text: $value, prompt: placeholder)
                    .textContentType(.URL)
                    .autocorrectionDisabled()
                    .disabled(locked)
            }

        default:
            if hasAnnotation {
                LabeledContent {
                    TextField(label, text: $value, prompt: placeholder)
                        .labelsHidden()
                        .multilineTextAlignment(.trailing)
                        .frame(minWidth: 160, maxWidth: 240)
                        .autocorrectionDisabled()
                        .disabled(locked)
                } label: {
                    labelColumn
                }
            } else {
                TextField(label, text: $value, prompt: placeholder)
                    .autocorrectionDisabled()
                    .disabled(locked)
            }
        }
    }

    @ViewBuilder
    private var labelColumn: some View {
        Text(label)
        if let helpText {
            Text(helpText)
        }
        if let lock {
            LockNote(text: lock)
        }
        if let problem {
            Label(problem, systemImage: "exclamationmark.circle.fill")
                .font(.caption)
                .foregroundStyle(.red)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var menuChoices: some View {
        Picker(label, selection: $value) {
            if !field.kind.options.contains(where: { $0.value == value }) {
                Text(value.isEmpty ? String(localized: "Choose…") : value).tag(value)
            }
            optionRows
        }
    }

    private var radioChoices: some View {
        Picker(label, selection: $value) {
            optionRows
        }
    }

    @ViewBuilder
    private var optionRows: some View {
        ForEach(field.kind.options, id: \.value) { option in
            Text(option.hasUnavailable ? "\(option.label.string) (\(option.unavailable.string))" : option.label.string)
                .tag(option.value)
                .disabled(option.hasUnavailable)
        }
    }
}

/// Folders as a list with add and remove buttons under it, the answer kept as a JSON array the
/// way `api::schema::encode_directories` writes it.
private struct FolderListField: View {
    let label: String
    let help: String?
    let lock: String?
    let problem: String?
    @Binding var value: String
    let remote: Source?
    @State private var browsing = false
    @State private var selection: String?

    private var paths: [String] {
        (try? JSONDecoder().decode([String].self, from: Data(value.utf8))) ?? []
    }

    var body: some View {
        let locked = lock != nil
        let remoteReady = remote.map { $0.active && $0.authenticated } ?? true
        let canAdd = !locked && remoteReady
        let canRemove = !locked && (selection.map { paths.contains($0) } ?? false)
        VStack(alignment: .leading, spacing: 6) {
            if !label.isEmpty {
                Text(label)
            }
            if let help {
                Text(help)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            VStack(spacing: 0) {
                List(paths, id: \.self, selection: $selection) { path in
                    Label((path as NSString).abbreviatingWithTildeInPath, systemImage: "folder")
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .help(path)
                }
                .listStyle(.plain)
                .frame(minHeight: 108, maxHeight: 160)
                .onDeleteCommand {
                    if !locked { removeSelected() }
                }
                .onChange(of: paths) { _, updated in
                    if let current = selection, !updated.contains(current) {
                        selection = nil
                    }
                }
                .overlay {
                    if paths.isEmpty {
                        Text("No folders yet")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                }
                Divider()
                HStack(spacing: 0) {
                    Button {
                        if remote != nil {
                            browsing = true
                            return
                        }
                        Task {
                            let picked = await chooseFolders(multiple: true)
                            let added = picked.filter { !paths.contains($0) }
                            if !added.isEmpty { store(paths + added) }
                        }
                    } label: {
                        Image(systemName: "plus")
                            .frame(width: 28, height: 24)
                            .contentShape(.rect)
                    }
                    .accessibilityLabel("Add Folder")
                    .help(remoteReady ? "Add Folder" : "Sign in and select this source to browse remote folders")
                    .disabled(!canAdd)
                    .sheet(isPresented: $browsing) {
                        if let remote {
                            SourceFolderBrowser(source: remote.id) { path in
                                if !paths.contains(path) { store(paths + [path]) }
                            }
                        }
                    }
                    Divider().frame(height: 14)
                    Button {
                        removeSelected()
                    } label: {
                        Image(systemName: "minus")
                            .frame(width: 28, height: 24)
                            .contentShape(.rect)
                    }
                    .accessibilityLabel("Remove Folder")
                    .help("Remove Folder")
                    .disabled(!canRemove)
                    Spacer(minLength: 0)
                }
                .buttonStyle(.borderless)
                .background(.quaternary.opacity(0.35))
            }
            .clipShape(.rect(cornerRadius: 6, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .strokeBorder(.separator, lineWidth: 1)
            }
            if !locked, let remote, !(remote.active && remote.authenticated) {
                Text("Sign in and select this source to browse remote folders.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let lock {
                LockNote(text: lock)
            }
            if let problem {
                Label(problem, systemImage: "exclamationmark.circle.fill")
                    .font(.caption)
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func removeSelected() {
        guard let selection else { return }
        store(paths.filter { $0 != selection })
        self.selection = nil
    }

    private func store(_ paths: [String]) {
        let data = (try? JSONEncoder().encode(paths)) ?? Data("[]".utf8)
        value = String(decoding: data, as: UTF8.self)
    }
}

/// Non-blocking window-sheet folder picker.
@MainActor
func chooseFolders(multiple: Bool) async -> [String] {
    await pickFolders(multiple: multiple).map(\.path)
}

/// Renders a provider's authentic brand SVG mark (or daemon-supplied SVG path), falling back to
/// an SF Symbol only for generic non-brand icons such as local folders or SMB servers.
struct ServiceIcon: View {
    let icon: Kopuz_V1_Icon
    var id: String? = nil
    var size: CGFloat = 20

    var body: some View {
        Group {
            if let shape = resolvedBrandShape {
                shape
                    .fill(style: FillStyle(eoFill: true))
                    .padding(size * 0.04)
            } else {
                Image(systemName: Self.fallbackSymbol(for: icon))
                    .resizable()
                    .scaledToFit()
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }

    private var resolvedBrandShape: SVGPathShape? {
        if icon.kind == .svg, let shape = SVGPathShape(d: icon.value) {
            return shape
        }
        if let id, let d = BrandMarks.byID[id.lowercased()], let shape = SVGPathShape(d: d) {
            return shape
        }
        if icon.kind == .class {
            let token = icon.value.split(separator: " ").last.map(String.init) ?? ""
            if let d = BrandMarks.byClass[token], let shape = SVGPathShape(d: d) {
                return shape
            }
        }
        return nil
    }

    private static func fallbackSymbol(for icon: Kopuz_V1_Icon) -> String {
        guard icon.kind == .class else { return "music.note.house" }
        let name = icon.value.split(separator: " ").last.map(String.init) ?? ""
        return switch name {
        case "fa-server": "server.rack"
        case "fa-compact-disc": "opticaldisc"
        case "fa-folder-tree": "folder.fill"
        case "fa-cloud": "cloud.fill"
        case "fa-music": "music.note"
        case "fa-puzzle-piece": "puzzlepiece.extension"
        default: icon.symbol
        }
    }
}

/// Authentic brand vector marks extracted from the vendored brand icon font and official CC0 marks.
private enum BrandMarks {
    // Official Font Awesome 6 Free brand glyphs (normalized to 24pt bounding box).
    static let youtube =
        "M23.52 2.64 Q22.99 1.01 21.36 0.48 Q20.31 0.26 18.11 0.13 Q15.91 0.04 14.02 0 Q12.13 0 12 0 Q11.87 0 9.98 0 Q8.09 0.04 5.89 0.13 Q3.69 0.26 2.64 0.48 Q1.01 1.01 0.48 2.64 Q0.26 3.65 0.13 4.97 Q0.04 6.33 0 7.38 Q0 8.4 0 8.44 Q0 8.53 0 9.54 Q0.04 10.59 0.13 11.91 Q0.26 13.27 0.48 14.29 Q1.01 15.91 2.64 16.4 Q3.69 16.62 5.89 16.75 Q8.09 16.84 9.98 16.88 Q11.87 16.88 12 16.88 Q12.13 16.88 14.02 16.88 Q15.91 16.84 18.11 16.75 Q20.31 16.62 21.36 16.4 Q22.99 15.91 23.52 14.29 Q23.74 13.27 23.87 11.91 Q23.96 10.59 24 9.54 Q24 8.53 24 8.44 Q24 8.4 24 7.38 Q23.96 6.33 23.87 4.97 Q23.74 3.65 23.52 2.64 Z M9.54 12.04 L9.54 4.88 L15.82 8.44 Z"

    static let ytMusic =
        "M12 0C5.376 0 0 5.376 0 12s5.376 12 12 12 12-5.376 12-12S18.624 0 12 0zm0 19.4c-4.09 0-7.4-3.31-7.4-7.4S7.91 4.6 12 4.6s7.4 3.31 7.4 7.4-3.31 7.4-7.4 7.4zm0-13.4c-3.31 0-6 2.69-6 6s2.69 6 6 6 6-2.69 6-6-2.69-6-6-6zM9.95 15.5V8.5L16 12l-6.05 3.5z"

    static let spotify =
        "M12 0 Q8.66 0.05 5.95 1.65 Q3.24 3.24 1.65 5.95 Q0.05 8.66 0 12 Q0.05 15.34 1.65 18.05 Q3.24 20.76 5.95 22.35 Q8.66 23.95 12 24 Q15.34 23.95 18.05 22.35 Q20.76 20.76 22.35 18.05 Q23.95 15.34 24 12 Q23.95 8.66 22.35 5.95 Q20.76 3.24 18.05 1.65 Q15.34 0.05 12 0 Z M16.89 17.66 Q16.6 17.66 16.35 17.47 Q14.08 16.16 11.52 15.92 Q8.95 15.73 6.34 16.31 Q6.29 16.31 6.24 16.35 Q5.95 16.4 5.76 16.4 Q5.03 16.35 5.03 15.68 Q5.08 14.95 5.66 14.85 Q8.66 14.18 11.61 14.37 Q14.52 14.61 17.13 16.11 Q17.61 16.31 17.61 16.94 Q17.52 17.61 16.89 17.66 Z M18.19 14.47 Q17.85 14.47 17.66 14.32 Q17.61 14.27 17.56 14.27 Q15.24 12.92 12.19 12.48 Q9.1 12.05 6.05 12.87 Q5.95 12.87 5.85 12.92 Q5.66 12.97 5.47 12.97 Q4.6 12.92 4.5 12.05 Q4.5 11.27 5.27 11.03 Q6.24 10.74 7.4 10.55 Q8.52 10.4 10.02 10.4 Q14.85 10.4 18.58 12.58 Q19.11 12.92 19.11 13.55 Q19.02 14.42 18.19 14.47 Z M19.69 10.79 Q19.35 10.79 19.06 10.6 Q16.31 9.05 12.44 8.71 Q8.61 8.32 5.47 9.19 Q5.42 9.19 5.37 9.19 Q5.13 9.29 4.84 9.29 Q3.77 9.19 3.73 8.18 Q3.82 7.16 4.55 7.02 Q7.11 6.24 10.26 6.24 Q12.92 6.24 15.53 6.82 Q18.1 7.4 20.18 8.56 Q20.76 8.85 20.81 9.68 Q20.66 10.74 19.69 10.79 Z"

    static let soundcloud =
        "M4.16 5.21 L4.39 7.65 L4.16 10.24 Q4.16 10.39 4.01 10.39 Q3.86 10.39 3.86 10.24 L3.64 7.65 L3.86 5.21 Q3.86 5.1 4.01 5.06 Q4.16 5.1 4.16 5.21 Z M4.99 3.53 Q4.8 3.53 4.8 3.71 L4.61 7.65 L4.8 10.24 Q4.8 10.39 4.99 10.43 Q5.14 10.39 5.18 10.24 L5.36 7.65 L5.18 3.71 Q5.14 3.53 4.99 3.53 Z M5.93 2.63 Q5.74 2.63 5.74 2.81 L5.55 7.69 L5.74 10.24 Q5.74 10.43 5.93 10.43 Q6.11 10.43 6.15 10.24 L6.34 7.69 L6.15 2.81 Q6.11 2.63 5.93 2.63 Z M0.26 6.23 Q0.19 6.23 0.19 6.34 L0 7.65 L0.19 8.96 Q0.19 9.08 0.26 9.08 Q0.34 9.08 0.38 8.96 L0.56 7.65 L0.38 6.34 Q0.34 6.23 0.26 6.23 Z M1.16 5.4 Q1.09 5.44 1.05 5.51 L0.83 7.65 L1.05 9.75 Q1.09 9.86 1.16 9.86 Q1.24 9.86 1.28 9.79 L1.54 7.65 L1.28 5.51 Q1.24 5.44 1.16 5.4 Z M2.1 4.99 Q1.99 4.99 1.99 5.1 L1.76 7.65 L1.99 10.13 Q1.99 10.24 2.1 10.24 Q2.21 10.24 2.21 10.13 L2.48 7.65 L2.21 5.1 Q2.21 4.99 2.1 4.99 Z M3.04 4.91 Q2.93 4.91 2.93 5.03 L2.7 7.65 L2.93 10.2 Q2.93 10.35 3.04 10.35 Q3.19 10.35 3.19 10.2 L3.45 7.65 L3.19 5.03 Q3.19 4.91 3.04 4.91 Z M12.11 0.75 Q12.04 0.71 11.96 0.68 Q11.81 0.71 11.74 0.75 Q11.63 0.86 11.63 1.01 L11.63 1.05 L11.48 7.69 L11.55 8.89 L11.63 10.09 Q11.66 10.39 11.96 10.39 Q12.26 10.39 12.26 10.09 L12.41 7.69 L12.26 1.01 Q12.26 0.83 12.11 0.75 Z M11.1 1.31 Q11.03 1.28 10.95 1.28 Q10.84 1.28 10.76 1.31 Q10.65 1.39 10.65 1.58 L10.61 1.65 L10.54 7.65 Q10.54 7.58 10.54 7.99 Q10.54 8.36 10.65 10.13 Q10.65 10.24 10.69 10.31 Q10.8 10.43 10.95 10.43 Q11.06 10.43 11.14 10.35 Q11.25 10.24 11.25 10.13 L11.25 9.86 L11.36 7.69 L11.25 1.58 Q11.21 1.39 11.1 1.31 Z M6.94 2.18 Q6.71 2.18 6.71 2.4 L6.53 7.65 L6.71 10.2 Q6.75 10.39 6.94 10.39 Q7.13 10.39 7.16 10.2 L7.35 7.65 L7.16 2.4 Q7.13 2.18 6.94 2.18 Z M21.04 4.5 Q20.44 4.54 19.91 4.76 Q19.69 2.7 18.23 1.39 Q16.8 0.04 14.74 0 Q13.69 0 12.83 0.38 Q12.53 0.45 12.53 0.71 L12.53 10.05 Q12.56 10.35 12.86 10.43 L21.04 10.43 Q22.31 10.39 23.14 9.56 Q23.96 8.74 24 7.46 Q23.96 6.23 23.14 5.4 Q22.31 4.54 21.04 4.5 Z M9.94 2.25 Q9.68 2.29 9.64 2.55 L9.53 7.69 L9.64 10.13 Q9.68 10.39 9.94 10.43 Q10.2 10.39 10.2 10.13 L10.35 7.69 L10.2 2.55 Q10.16 2.29 9.94 2.25 Z M7.91 1.95 Q7.69 1.99 7.69 2.21 L7.54 7.65 L7.69 10.16 Q7.73 10.39 7.91 10.43 Q8.14 10.39 8.18 10.16 L8.33 7.65 L8.18 2.21 Q8.14 1.99 7.91 1.95 Z M8.93 2.1 Q8.66 2.1 8.66 2.36 L8.51 7.65 L8.66 10.16 Q8.7 10.39 8.93 10.43 Q9.15 10.39 9.19 10.16 L9.34 7.65 L9.19 2.36 Q9.15 2.1 8.93 2.1 Z"

    static let apple =
        "M16.87 12.7 Q16.82 9.75 19.55 8.14 Q18 6 15 5.73 Q14.09 5.68 13.18 5.95 Q12.27 6.21 11.57 6.48 Q10.71 6.8 10.29 6.86 Q9.7 6.8 8.79 6.43 Q7.5 5.89 6.16 5.79 Q3.8 5.84 1.98 7.61 Q0.11 9.38 0 12.96 Q0 15.05 0.75 17.3 Q1.13 18.32 1.98 19.93 Q2.84 21.48 4.02 22.71 Q5.2 23.95 6.54 24 Q7.39 23.95 8.25 23.57 Q9.21 23.09 10.55 23.04 Q11.84 23.09 12.75 23.52 Q13.61 23.95 14.68 24 Q15.96 23.89 17.09 22.77 Q18.21 21.59 19.02 20.14 Q19.82 18.64 20.14 17.63 Q17.73 16.29 17.25 14.63 Q16.77 13.02 16.87 12.7 Z M13.82 3.91 Q14.84 2.57 15.05 1.5 Q15.21 0.48 15.11 0 Q14.14 0.05 13.13 0.59 Q12.16 1.13 11.46 1.88 Q10.02 3.48 10.13 5.73 Q12.21 5.79 13.82 3.91 Z"

    static let discord =
        "M20.4 1.55 Q20.36 1.51 20.36 1.51 Q17.99 0.45 15.46 0 Q15.41 0 15.37 0.04 Q15.05 0.65 14.76 1.31 Q12.02 0.86 9.29 1.31 Q9 0.65 8.67 0.04 Q8.63 0 8.59 0 Q6.06 0.45 3.69 1.51 Q3.69 1.51 3.65 1.55 Q1.36 5.02 0.55 8.46 Q-0.23 11.85 0.1 15.2 Q0.14 15.24 0.14 15.28 Q2.87 17.28 6.14 18.3 Q6.18 18.3 6.22 18.26 Q6.92 17.32 7.45 16.26 Q7.45 16.26 7.45 16.22 Q7.45 16.18 7.41 16.18 Q6.43 15.81 5.53 15.28 Q5.49 15.24 5.49 15.2 Q5.49 15.15 5.53 15.15 Q5.73 14.99 5.9 14.87 Q5.94 14.83 5.98 14.83 Q8.96 16.18 12.02 16.18 Q15.13 16.18 18.07 14.83 Q18.11 14.83 18.11 14.87 Q18.32 14.99 18.52 15.15 Q18.52 15.15 18.52 15.2 Q18.52 15.24 18.48 15.28 Q17.58 15.81 16.64 16.18 Q16.6 16.18 16.56 16.22 Q16.56 16.26 16.6 16.26 Q17.13 17.32 17.82 18.26 Q17.82 18.3 17.91 18.3 Q21.13 17.28 23.91 15.28 Q23.91 15.24 23.91 15.2 Q24.56 7.48 20.4 1.55 Z M8.02 12.5 Q7.12 12.46 6.51 11.76 Q5.9 11.07 5.9 10.05 Q5.9 9.03 6.51 8.33 Q7.12 7.68 8.02 7.64 Q8.96 7.68 9.57 8.37 Q10.19 9.03 10.19 10.05 Q10.19 11.07 9.57 11.76 Q8.96 12.46 8.02 12.5 Z M16.03 12.5 Q15.13 12.46 14.52 11.76 Q13.9 11.07 13.86 10.05 Q13.9 9.03 14.48 8.33 Q15.09 7.68 16.03 7.64 Q16.97 7.68 17.58 8.37 Q18.15 9.03 18.19 10.05 Q18.15 11.07 17.54 11.76 Q16.97 12.46 16.03 12.5 Z"

    static let lastfm =
        "M10.59 11.86 L9.7 9.47 Q9.7 9.57 8.72 10.27 Q7.78 10.97 6.14 11.07 Q4.69 11.07 3.8 9.9 Q2.91 8.77 2.91 6.8 Q2.95 4.27 3.94 3.24 Q4.97 2.16 6.28 2.21 Q8.25 2.21 9.14 3.57 Q9.98 4.93 10.64 7.32 Q10.78 7.88 11.02 8.54 Q11.58 10.55 13.17 11.91 Q14.81 13.27 18.28 13.32 Q20.86 13.36 22.41 12.47 Q23.95 11.58 24 9.52 Q23.91 7.22 22.45 6.43 Q20.95 5.63 19.13 5.35 Q18.89 5.26 18.61 5.21 Q16.92 4.83 17.06 3.61 Q17.11 2.16 18.98 2.16 Q20.95 2.11 21.14 3.8 L23.91 3.47 Q23.44 -0.14 19.17 0.01 Q17.2 -0.04 15.8 0.85 Q14.34 1.69 14.25 3.94 Q14.16 6.71 17.44 7.55 Q17.86 7.6 18.19 7.69 Q19.55 7.97 20.34 8.35 Q21.14 8.72 21.19 9.66 Q21.14 11.16 18.33 11.11 Q16.27 11.07 15.23 10.13 Q14.2 9.19 13.73 7.65 Q13.55 7.13 13.41 6.61 Q12.61 3.61 11.2 1.83 Q9.84 0.05 6.19 0.01 Q3.14 0.01 1.59 1.83 Q0 3.61 0 6.9 Q0.09 13.22 6 13.32 Q8.3 13.22 9.47 12.61 Q10.59 11.96 10.59 11.86 Z"

    static let nextcloud =
        "M12.018 6.537c-2.5 0-4.6 1.712-5.241 4.015-.56-1.232-1.793-2.105-3.225-2.105A3.569 3.569 0 0 0 0 12a3.569 3.569 0 0 0 3.552 3.553c1.432 0 2.664-.874 3.224-2.106.641 2.304 2.742 4.016 5.242 4.016 2.487 0 4.576-1.693 5.231-3.977.569 1.21 1.783 2.067 3.198 2.067A3.568 3.568 0 0 0 24 12a3.569 3.569 0 0 0-3.553-3.553c-1.416 0-2.63.858-3.199 2.067-.654-2.284-2.743-3.978-5.23-3.977zm0 2.085c1.878 0 3.378 1.5 3.378 3.378 0 1.878-1.5 3.378-3.378 3.378A3.362 3.362 0 0 1 8.641 12c0-1.878 1.5-3.378 3.377-3.378zm-8.466 1.91c.822 0 1.467.645 1.467 1.468s-.644 1.467-1.467 1.468A1.452 1.452 0 0 1 2.085 12c0-.823.644-1.467 1.467-1.467zm16.895 0c.823 0 1.468.645 1.468 1.468s-.645 1.468-1.468 1.468A1.452 1.452 0 0 1 18.98 12c0-.823.644-1.467 1.467-1.467z"

    static let jellyfin =
        "M12 0C8.82 0 -.47 16.75 1.17 19.93 2.81 23.11 21.21 23.07 22.83 19.93 24.45 16.79 15.18 0 12 0zm0 4.69c2.07 0 7.98 10.67 6.95 12.71-1.04 2.04-12.87 2.04-13.9 0C4.02 15.36 9.93 4.69 12 4.69zm0 4.21c-1.15 0-4.43 5.93-3.85 7.06.58 1.13 7.12 1.13 7.7 0 .58-1.13-2.7-7.06-3.85-7.06z"

    static let listenbrainz =
        "M11.6 0.6L2.2 6.0v12.0l9.4 5.4V0.6zm0.8 0v22.8l9.4-5.4V6.0L12.4 0.6zm2.4 5.3l4.6 2.6v7.0l-4.6 2.6V5.9z"

    static let subsonic =
        "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 3.2c3.75 0 6.8 3.05 6.8 6.8 0 1.78-.69 3.4-1.81 4.62l-1.42-1.42A4.78 4.78 0 0 0 16.8 12c0-2.65-2.15-4.8-4.8-4.8S7.2 9.35 7.2 12c0 1.24.47 2.37 1.24 3.22l-1.42 1.42A6.77 6.77 0 0 1 5.2 12c0-3.75 3.05-6.8 6.8-6.8zm0 3.6c1.77 0 3.2 1.43 3.2 3.2a3.2 3.2 0 1 1-6.4 0c0-1.77 1.43-3.2 3.2-3.2zm0 2a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4z"

    static let byID: [String: String] = [
        "ytmusic": ytMusic,
        "yt-music": ytMusic,
        "youtube": youtube,
        "spotify": spotify,
        "soundcloud": soundcloud,
        "applemusic": apple,
        "apple-music": apple,
        "apple": apple,
        "nextcloud": nextcloud,
        "jellyfin": jellyfin,
        "subsonic": subsonic,
        "discord": discord,
        "lastfm": lastfm,
        "last.fm": lastfm,
        "last-fm": lastfm,
        "listenbrainz": listenbrainz,
    ]

    static let byClass: [String: String] = [
        "fa-youtube": youtube,
        "fa-spotify": spotify,
        "fa-soundcloud": soundcloud,
        "fa-apple": apple,
        "fa-discord": discord,
        "fa-lastfm": lastfm,
    ]
}

/// Renders a full SVG path `d` string (supporting M/L/H/V/C/S/Q/T/A/Z), cached by `d` string
/// and scaled proportionally into its bounding frame.
private struct SVGPathShape: Shape {
    private struct CachedPath: Sendable {
        let path: Path
        let bounds: CGRect
    }

    private static let cache = Mutex<[String: CachedPath]>([:])

    let path: Path
    let bounds: CGRect

    init?(d: String) {
        if let hit = Self.cache.withLock({ $0[d] }) {
            self.path = hit.path
            self.bounds = hit.bounds
            return
        }
        let parsed = Self.parse(d)
        let box = parsed.boundingRect
        guard !box.isEmpty, box.width > 0, box.height > 0 else { return nil }
        let entry = CachedPath(path: parsed, bounds: box)
        Self.cache.withLock { store in
            if store.count >= 256 { store.removeAll(keepingCapacity: true) }
            store[d] = entry
        }
        self.path = parsed
        self.bounds = box
    }

    func path(in rect: CGRect) -> Path {
        let scale = min(rect.width / bounds.width, rect.height / bounds.height)
        let dx = rect.midX - bounds.midX * scale
        let dy = rect.midY - bounds.midY * scale
        let transform = CGAffineTransform(translationX: dx, y: dy).scaledBy(x: scale, y: scale)
        return path.applying(transform)
    }

    private static func parse(_ d: String) -> Path {
        var path = Path()
        var scanner = Scanner(d)
        var current = CGPoint.zero
        var subpathStart = CGPoint.zero
        var lastControl: CGPoint?
        var lastOp: Character = " "
        var command: Character = "M"

        while let next = scanner.nextCommand(default: command) {
            let relative = next.isLowercase
            let op = next.uppercased().first ?? next
            switch op {
            case "M":
                guard let x = scanner.nextNumber(), let y = scanner.nextNumber() else { return path }
                current = relative ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
                subpathStart = current
                path.move(to: current)
                lastControl = nil
                lastOp = "M"
                command = relative ? "l" : "L"
            case "L":
                guard let x = scanner.nextNumber(), let y = scanner.nextNumber() else { return path }
                current = relative ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
                path.addLine(to: current)
                lastControl = nil
                lastOp = "L"
                command = next
            case "H":
                guard let x = scanner.nextNumber() else { return path }
                current.x = relative ? current.x + x : x
                path.addLine(to: current)
                lastControl = nil
                lastOp = "H"
                command = next
            case "V":
                guard let y = scanner.nextNumber() else { return path }
                current.y = relative ? current.y + y : y
                path.addLine(to: current)
                lastControl = nil
                lastOp = "V"
                command = next
            case "C":
                guard let x1 = scanner.nextNumber(), let y1 = scanner.nextNumber(),
                      let x2 = scanner.nextNumber(), let y2 = scanner.nextNumber(),
                      let x = scanner.nextNumber(), let y = scanner.nextNumber() else { return path }
                let c1 = relative ? CGPoint(x: current.x + x1, y: current.y + y1) : CGPoint(x: x1, y: y1)
                let c2 = relative ? CGPoint(x: current.x + x2, y: current.y + y2) : CGPoint(x: x2, y: y2)
                let end = relative ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
                path.addCurve(to: end, control1: c1, control2: c2)
                lastControl = c2
                current = end
                lastOp = "C"
                command = next
            case "S":
                guard let x2 = scanner.nextNumber(), let y2 = scanner.nextNumber(),
                      let x = scanner.nextNumber(), let y = scanner.nextNumber() else { return path }
                let c1: CGPoint
                if (lastOp == "C" || lastOp == "S"), let lc = lastControl {
                    c1 = CGPoint(x: 2 * current.x - lc.x, y: 2 * current.y - lc.y)
                } else {
                    c1 = current
                }
                let c2 = relative ? CGPoint(x: current.x + x2, y: current.y + y2) : CGPoint(x: x2, y: y2)
                let end = relative ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
                path.addCurve(to: end, control1: c1, control2: c2)
                lastControl = c2
                current = end
                lastOp = "S"
                command = next
            case "Q":
                guard let x1 = scanner.nextNumber(), let y1 = scanner.nextNumber(),
                      let x = scanner.nextNumber(), let y = scanner.nextNumber() else { return path }
                let c = relative ? CGPoint(x: current.x + x1, y: current.y + y1) : CGPoint(x: x1, y: y1)
                let end = relative ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
                path.addQuadCurve(to: end, control: c)
                lastControl = c
                current = end
                lastOp = "Q"
                command = next
            case "T":
                guard let x = scanner.nextNumber(), let y = scanner.nextNumber() else { return path }
                let c: CGPoint
                if (lastOp == "Q" || lastOp == "T"), let lc = lastControl {
                    c = CGPoint(x: 2 * current.x - lc.x, y: 2 * current.y - lc.y)
                } else {
                    c = current
                }
                let end = relative ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
                path.addQuadCurve(to: end, control: c)
                lastControl = c
                current = end
                lastOp = "T"
                command = next
            case "A":
                guard let rx = scanner.nextNumber(), let ry = scanner.nextNumber(),
                      let rotation = scanner.nextNumber(),
                      let largeArc = scanner.nextFlag(), let sweep = scanner.nextFlag(),
                      let x = scanner.nextNumber(), let y = scanner.nextNumber() else { return path }
                let end = relative ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
                addArc(
                    to: &path,
                    from: current,
                    to: end,
                    rx: rx,
                    ry: ry,
                    rotationDegrees: rotation,
                    largeArc: largeArc,
                    sweep: sweep
                )
                current = end
                lastControl = nil
                lastOp = "A"
                command = next
            case "Z":
                path.closeSubpath()
                current = subpathStart
                lastControl = nil
                lastOp = "Z"
                command = "M"
            default:
                return path
            }
        }
        return path
    }

    /// Converts an SVG elliptical arc (W3C SVG 1.1 F.6.5–F.6.6) into cubic Bézier segments.
    private static func addArc(
        to path: inout Path,
        from p1: CGPoint,
        to p2: CGPoint,
        rx rxIn: CGFloat,
        ry ryIn: CGFloat,
        rotationDegrees: CGFloat,
        largeArc: Bool,
        sweep: Bool
    ) {
        if hypot(p2.x - p1.x, p2.y - p1.y) < 1e-6 { return }
        var rx = abs(rxIn)
        var ry = abs(ryIn)
        if rx < 1e-6 || ry < 1e-6 {
            path.addLine(to: p2)
            return
        }
        let phi = rotationDegrees * .pi / 180
        let cosPhi = cos(phi)
        let sinPhi = sin(phi)
        let dx = (p1.x - p2.x) / 2
        let dy = (p1.y - p2.y) / 2
        let x1p = cosPhi * dx + sinPhi * dy
        let y1p = -sinPhi * dx + cosPhi * dy

        let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry)
        if lambda > 1 {
            let scale = sqrt(lambda)
            rx *= scale
            ry *= scale
        }

        let rx2 = rx * rx
        let ry2 = ry * ry
        let x1p2 = x1p * x1p
        let y1p2 = y1p * y1p
        let num = max(0, rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2)
        let den = rx2 * y1p2 + ry2 * x1p2
        let sign: CGFloat = (largeArc == sweep) ? -1 : 1
        let factor = sign * (den > 1e-12 ? sqrt(num / den) : 0)
        let cxp = factor * (rx * y1p / ry)
        let cyp = factor * (-ry * x1p / rx)
        let cx = cosPhi * cxp - sinPhi * cyp + (p1.x + p2.x) / 2
        let cy = sinPhi * cxp + cosPhi * cyp + (p1.y + p2.y) / 2

        func vectorAngle(_ ux: CGFloat, _ uy: CGFloat, _ vx: CGFloat, _ vy: CGFloat) -> CGFloat {
            let dot = ux * vx + uy * vy
            let length = hypot(ux, uy) * hypot(vx, vy)
            guard length > 1e-12 else { return 0 }
            let value = acos(min(1, max(-1, dot / length)))
            return (ux * vy - uy * vx) < 0 ? -value : value
        }

        let ux = (x1p - cxp) / rx
        let uy = (y1p - cyp) / ry
        let vx = (-x1p - cxp) / rx
        let vy = (-y1p - cyp) / ry
        let theta1 = vectorAngle(1, 0, ux, uy)
        var dTheta = vectorAngle(ux, uy, vx, vy)
        if !sweep && dTheta > 0 {
            dTheta -= 2 * .pi
        } else if sweep && dTheta < 0 {
            dTheta += 2 * .pi
        }

        let segments = max(1, Int(ceil(abs(dTheta) / (.pi / 2))))
        let delta = dTheta / CGFloat(segments)
        let alpha = (4.0 / 3.0) * tan(delta / 4.0)

        func map(_ u: CGFloat, _ v: CGFloat) -> CGPoint {
            CGPoint(
                x: cx + cosPhi * rx * u - sinPhi * ry * v,
                y: cy + sinPhi * rx * u + cosPhi * ry * v
            )
        }

        for i in 0..<segments {
            let a1 = theta1 + CGFloat(i) * delta
            let a2 = a1 + delta
            let cos1 = cos(a1), sin1 = sin(a1)
            let cos2 = cos(a2), sin2 = sin(a2)
            let c1 = map(cos1 - alpha * sin1, sin1 + alpha * cos1)
            let c2 = map(cos2 + alpha * sin2, sin2 - alpha * cos2)
            let end = map(cos2, sin2)
            path.addCurve(to: end, control1: c1, control2: c2)
        }
    }

    private struct Scanner {
        private let chars: [Character]
        private var index = 0

        init(_ string: String) { chars = Array(string) }

        mutating func skipSeparators() {
            while index < chars.count, chars[index].isWhitespace || chars[index] == "," { index += 1 }
        }

        mutating func nextCommand(default fallback: Character) -> Character? {
            skipSeparators()
            guard index < chars.count else { return nil }
            if chars[index].isLetter {
                let c = chars[index]
                index += 1
                return c
            }
            return fallback
        }

        mutating func nextFlag() -> Bool? {
            skipSeparators()
            guard index < chars.count else { return nil }
            let c = chars[index]
            if c == "0" { index += 1; return false }
            if c == "1" { index += 1; return true }
            return nil
        }

        mutating func nextNumber() -> CGFloat? {
            skipSeparators()
            guard index < chars.count else { return nil }
            let start = index
            if chars[index] == "+" || chars[index] == "-" { index += 1 }
            var sawDot = false
            var sawExp = false
            while index < chars.count {
                let c = chars[index]
                if c.isNumber { index += 1 }
                else if c == ".", !sawDot, !sawExp { sawDot = true; index += 1 }
                else if (c == "e" || c == "E"), !sawExp, index > start {
                    sawExp = true
                    index += 1
                    if index < chars.count, chars[index] == "+" || chars[index] == "-" { index += 1 }
                } else { break }
            }
            guard index > start, let value = Double(String(chars[start..<index])) else { return nil }
            return CGFloat(value)
        }
    }
}
