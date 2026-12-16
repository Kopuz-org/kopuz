import AppKit
import KopuzProto
import SwiftUI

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

/// The rows of a daemon-described form, grouped into sections where the fields name one. Lives
/// inside a `Form`.
struct SchemaFields: View {
    let fields: [FieldSpec]
    @Binding var answers: FormAnswers
    var problems: [String: String] = [:]
    var remote: Source?

    var body: some View {
        let shown = fields.filter(answers.visible)
        ForEach(sections(shown), id: \.title) { section in
            Section {
                ForEach(section.fields, id: \.key) { field in
                    SchemaField(field: field, value: $answers[field.key], problem: problems[field.key], remote: remote)
                }
            } header: {
                if !section.title.isEmpty { Text(section.title) }
            }
        }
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

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            control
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
            SecureField(label, text: $value, prompt: placeholder)
        case .url:
            TextField(label, text: $value, prompt: placeholder)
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
                    Text(value.isEmpty ? String(localized: "None") : (value as NSString).abbreviatingWithTildeInPath)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Button("Choose…") {
                        if let path = chooseFolders(multiple: false).first { value = path }
                    }
                }
            }
        case .directories:
            FolderListField(label: label, value: $value, remote: remote)
        case .choice where field.kind.custom:
            LabeledContent(label) {
                HStack(spacing: 6) {
                    TextField(label, text: $value, prompt: placeholder)
                        .labelsHidden()
                    Menu {
                        ForEach(field.kind.options, id: \.value) { option in
                            Button(option.label.string) { value = option.value }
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
            TextField(label, text: $value, prompt: placeholder)
                .autocorrectionDisabled()
        }
    }

    private var choices: some View {
        Picker(label, selection: $value) {
            if !field.kind.options.contains(where: { $0.value == value }) {
                Text("Choose…").tag(value)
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
private struct FolderListField: View {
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
                    Text("No folders yet")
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
                .accessibilityLabel("Add Folder")
                .disabled(remote.map { !$0.active || !$0.authenticated } ?? false)
                .sheet(isPresented: $browsing) {
                    if let remote {
                        SourceFolderBrowser(source: remote.id) { path in
                            if !paths.contains(path) { store(paths + [path]) }
                        }
                    }
                }
                Button {
                    guard let selection, paths.contains(selection) else { return }
                    let before = paths
                    let after = before.filter { $0 != selection }
                    store(after)
                    self.selection = nil
                    Daemon.shared.raise(.init(level: .info, text: "Removed \((selection as NSString).lastPathComponent)") {
                        if paths == after { store(before) }
                    })
                } label: {
                    Image(systemName: "minus").frame(width: 22, height: 18)
                }
                .accessibilityLabel("Remove Folder")
                .disabled(selection == nil)
            }
            .buttonStyle(.borderless)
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
    panel.prompt = String(localized: "Choose")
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
