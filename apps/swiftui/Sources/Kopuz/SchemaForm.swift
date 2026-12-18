import AppKit
import KopuzProto
import SwiftUI

typealias FieldSpec = Kopuz_V1_FieldSpec

/// The answers to a form the daemon describes: each field's value by key, starting from the
/// values the daemon filled in.
struct FormAnswers: Equatable {
    var values: [String: String] = [:]

    init(_ fields: [FieldSpec] = []) {
        for field in fields where field.hasValue && field.kind.tag != .secret {
            values[field.key] = field.value
        }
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

    func visible(_ field: FieldSpec) -> Bool {
        guard field.hasShowWhen else { return true }
        return values[field.showWhen.key, default: ""] == field.showWhen.value
    }
}

extension FieldSpec {
    func matches(_ setting: Kopuz_V1_SettingKey) -> Bool {
        guard hasConfigKey else { return false }
        let name = configKey.filter { $0.isLetter || $0.isNumber }.lowercased()
        return String(describing: setting).lowercased() == name
    }
}

/// Keep edits in order when leaving one field immediately changes another.
struct SavedSchemaFields: View {
    let fields: [FieldSpec]
    var remote: Source?
    var secretsHeld = false
    let save: @MainActor (Kopuz_V1_FieldValue) async throws -> [FieldSpec]
    @State private var edits = SchemaEdits()

    var body: some View {
        @Bindable var edits = edits
        SchemaFields(fields: fields, answers: $edits.answers, problems: edits.failure, remote: remote,
                     secretsHeld: secretsHeld, revision: edits.revision) { change in
            edits.submit(change, save: save)
        }
        .onChange(of: fields, initial: true) { _, fields in edits.refresh(fields) }
    }
}

/// A folder Undo may outlive the pane. Its binding and serialized writes must
/// still reach the source that issued the notice after navigation.
@MainActor @Observable
final class SchemaEdits {
    var answers = FormAnswers()
    private var accepted = FormAnswers()
    private var pending: [String: Int] = [:]
    private var previous: Task<Void, Never>?
    private(set) var failure: [String: String] = [:]
    private(set) var revision: [String: Int] = [:]

    func refresh(_ fields: [FieldSpec]) {
        let current = FormAnswers(fields)
        for field in fields where pending[field.key] == nil {
            answers[field.key] = current[field.key]
            accepted[field.key] = current[field.key]
        }
    }

    func submit(_ change: Kopuz_V1_FieldValue,
                save: @escaping @MainActor (Kopuz_V1_FieldValue) async throws -> [FieldSpec]) {
        let key = change.key
        pending[key, default: 0] += 1
        failure[key] = nil
        let predecessor = previous
        previous = Task {
            await predecessor?.value
            do {
                let updated = try await save(change)
                accepted[key] = FormAnswers(updated)[key]
                failure[key] = nil
            } catch {
                failure[key] = Daemon.describe(error)
                Daemon.shared.raise(.failure(error))
            }
            if pending[key] == 1 {
                answers[key] = accepted[key]
                pending[key] = nil
                if failure[key] != nil { revision[key, default: 0] += 1 }
            } else {
                pending[key, default: 1] -= 1
            }
        }
    }
}

/// The rows of a daemon-described form, grouped into sections where the fields name one. Lives
/// inside a `Form`.
struct SchemaFields: View {
    let fields: [FieldSpec]
    @Binding var answers: FormAnswers
    var problems: [String: String] = [:]
    var remote: Source?
    var secretsHeld = false
    var revision: [String: Int] = [:]
    var commit: ((Kopuz_V1_FieldValue) -> Void)?

    var body: some View {
        let shown = fields.filter(answers.visible)
        ForEach(sections(shown), id: \.title) { section in
            Section {
                ForEach(section.fields, id: \.key) { field in
                    SchemaField(field: field, value: binding(field.key), problem: problems[field.key],
                                remote: remote, secretsHeld: secretsHeld, deferred: commit != nil)
                        .id("\(field.key)-\(revision[field.key, default: 0])")
                }
            } header: {
                if !section.title.isEmpty { Text(section.title) }
            }
        }
    }

    func binding(_ key: String) -> Binding<String> {
        return Binding(get: { answers[key] }, set: { value in
            guard answers[key] != value else { return }
            answers[key] = value
            commit?(.with { $0.key = key; $0.value = value })
        })
    }

    private func sections(_ fields: [FieldSpec]) -> [(title: String, fields: [FieldSpec])] {
        var order: [String] = []
        var grouped: [String: [FieldSpec]] = [:]
        for field in fields {
            let title = field.hasSection ? field.section.string : ""
            if grouped[title] == nil { order.append(title) }
            grouped[title, default: []].append(field)
        }
        return order.map { ($0, grouped[$0] ?? []) }
    }
}

private struct SchemaField: View {
    let field: FieldSpec
    @Binding var value: String
    let problem: String?
    let remote: Source?
    let secretsHeld: Bool
    let deferred: Bool
    @State private var draft: String?
    @FocusState private var editing: Bool

    private var lock: String? {
        guard field.hasConfigKey,
              let key = Preferences.shared.view?.locks.first(where: { field.matches($0.key) })?.key else { return nil }
        return Preferences.shared.lock(key)
    }

    private var text: Binding<String> {
        guard deferred else { return $value }
        let current = draft ?? value
        return Binding(get: { current }, set: { draft = $0 })
    }

    private func submit() {
        guard let draft else { return }
        if lock == nil { value = draft }
        self.draft = nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            control
                .disabled(lock != nil)
                .onSubmit { submit() }
                .onChange(of: editing) { if !editing { submit() } }
            if let lock { LockNote(text: lock) }
            if field.hasHelp, field.kind.tag != .note, field.kind.tag != .toggle {
                Text(field.help.string)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let problem {
                Label(problem, systemImage: "exclamationmark.circle.fill")
                    .font(.caption)
                    .foregroundStyle(.red)
            }
        }
    }

    private var label: String {
        field.label.string
    }

    private var placeholder: Text? {
        field.hasPlaceholder ? Text(field.placeholder.string) : nil
    }

    @ViewBuilder
    private var control: some View {
        switch field.kind.tag {
        case .secret:
            SecureField(label, text: text, prompt: secretsHeld ? Text(fluent("setting_saved")) : placeholder)
                .focused($editing)
        case .url:
            TextField(label, text: text, prompt: placeholder)
                .focused($editing)
                .textContentType(.URL)
                .autocorrectionDisabled()
        case .toggle:
            Toggle(isOn: Binding(get: { value == "true" }, set: { value = $0 ? "true" : "false" })) {
                Text(label)
                if field.hasHelp { Text(field.help.string) }
            }
        case .directory:
            LabeledContent(label) {
                HStack {
                    Text(value.isEmpty ? fluent("mac_none") : (value as NSString).abbreviatingWithTildeInPath)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Button(fluent("choose") + "…") {
                        if let path = chooseFolders(multiple: false).first { value = path }
                    }
                }
            }
        case .directories:
            FolderListField(label: label, value: $value, remote: remote)
        case .choice where field.kind.custom:
            LabeledContent(label) {
                HStack(spacing: 6) {
                    TextField(label, text: text, prompt: placeholder)
                        .focused($editing)
                        .labelsHidden()
                    Menu {
                        ForEach(field.kind.options, id: \.value) { option in
                            Button(option.label.string) { draft = nil; value = option.value }
                                .disabled(option.hasUnavailable)
                        }
                    } label: {
                        Image(systemName: "chevron.down")
                    }
                    .menuIndicator(.hidden)
                    .fixedSize()
                }
            }
        case .radio:
            choices.pickerStyle(.radioGroup)
        case .choice:
            choices.pickerStyle(.menu)
        case .note:
            Text(field.hasHelp ? field.help.string : label)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        default:
            TextField(label, text: text, prompt: placeholder)
                .focused($editing)
                .autocorrectionDisabled()
        }
    }

    private var choices: some View {
        Picker(label, selection: $value) {
            if !field.kind.options.contains(where: { $0.value == value }) {
                Text(fluent("choose") + "…").tag(value)
            }
            ForEach(field.kind.options, id: \.value) { option in
                Text(option.hasUnavailable ? "\(option.label.string) (\(option.unavailable.string))" : option.label.string)
                    .tag(option.value)
                    .selectionDisabled(option.hasUnavailable)
            }
        }
    }
}

/// Folders as a list with add and remove buttons under it, the answer kept as a JSON array the
/// way `api::schema::encode_directories` writes it.
struct FolderListField: View {
    let label: String
    @Binding var value: String
    let remote: Source?
    @State private var browsing = false
    @State private var selection: String?

    private var paths: [String] {
        (try? JSONDecoder().decode([String].self, from: Data(value.utf8))) ?? []
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label)
            List(paths, id: \.self, selection: $selection) { path in
                Label((path as NSString).abbreviatingWithTildeInPath, systemImage: "folder")
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            .frame(minHeight: 90, maxHeight: 140)
            .overlay {
                if paths.isEmpty {
                    Text(fluent("mac_no_folders_yet"))
                        .foregroundStyle(.secondary)
                }
            }
            HStack(spacing: 0) {
                Button {
                    if remote != nil { browsing = true; return }
                    store(paths + chooseFolders(multiple: true).filter { !paths.contains($0) })
                } label: {
                    Image(systemName: "plus").frame(width: 22, height: 18)
                }
                .accessibilityLabel(fluent("add_folder"))
                .disabled(remote.map { !$0.active || !$0.authenticated } ?? false)
                .sheet(isPresented: $browsing) {
                    if let remote {
                        SourceFolderBrowser(source: remote.id) { path in
                            if !paths.contains(path) { store(paths + [path]) }
                        }
                    }
                }
                Button {
                    guard let selection, let notice = remove(selection) else { return }
                    self.selection = nil
                    Daemon.shared.raise(notice)
                } label: {
                    Image(systemName: "minus").frame(width: 22, height: 18)
                }
                .accessibilityLabel(fluent("mac_remove_folder"))
                .disabled(selection == nil)
            }
            .buttonStyle(.borderless)
        }
    }

    func remove(_ path: String) -> Notice? {
        let before = paths
        guard before.contains(path) else { return nil }
        let after = before.filter { $0 != path }
        store(after)
        return Notice(level: .info, text: fluent("mac_removed_arg1", ["v1": (path as NSString).lastPathComponent])) {
            if paths == after { store(before) }
        }
    }

    private func store(_ paths: [String]) {
        let data = (try? JSONEncoder().encode(paths)) ?? Data("[]".utf8)
        value = String(decoding: data, as: UTF8.self)
    }
}

@MainActor
func chooseFolders(multiple: Bool) -> [String] {
    let panel = NSOpenPanel()
    panel.canChooseDirectories = true
    panel.canChooseFiles = false
    panel.allowsMultipleSelection = multiple
    panel.prompt = fluent("choose")
    return panel.runModal() == .OK ? panel.urls.map(\.path) : []
}

/// A service's or source's own icon when it ships one as SVG, else a generic symbol.
struct ServiceIcon: View {
    let icon: Kopuz_V1_Icon
    var size: CGFloat = 20

    var body: some View {
        Group {
            if icon.kind == .svg, let image = Self.image(icon.value) {
                Image(nsImage: image)
                    .resizable()
                    .renderingMode(.template)
                    .scaledToFit()
            } else {
                Image(systemName: "music.note.house")
                    .resizable()
                    .scaledToFit()
            }
        }
        .frame(width: size, height: size)
    }

    private static let decoded = NSCache<NSString, NSImage>()

    /// The SVG decoded once, instead of on every redraw of the row that shows it.
    private static func image(_ svg: String) -> NSImage? {
        if let image = decoded.object(forKey: svg as NSString) { return image }
        guard let image = NSImage(data: Data(svg.utf8)) else { return nil }
        decoded.setObject(image, forKey: svg as NSString)
        return image
    }
}
