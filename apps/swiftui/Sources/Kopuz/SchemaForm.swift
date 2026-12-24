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

    var body: some View {
        let shown = fields.filter(answers.visible)
        ForEach(Array(sections(shown).enumerated()), id: \.offset) { _, section in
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
        var groups: [(title: String, fields: [FieldSpec])] = []
        for field in fields {
            if field.hasSection {
                groups.append((field.section.string, [field]))
            } else if groups.isEmpty {
                groups.append(("", [field]))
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

    var body: some View {
        let lock = field.hasConfigKey ? Preferences.shared.lock(named: field.configKey) : nil
        VStack(alignment: .leading, spacing: 4) {
            control.disabled(lock != nil)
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
                    .fixedSize(horizontal: false, vertical: true)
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
                    .disabled(option.hasUnavailable)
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
            .listStyle(.bordered)
            .frame(height: 120)
            .overlay {
                if paths.isEmpty {
                    Text("No folders yet")
                        .foregroundStyle(.secondary)
                }
            }
            let canAdd = remote.map { $0.active && $0.authenticated } ?? true
            HStack(spacing: 0) {
                Button {
                    if remote != nil { browsing = true; return }
                    store(paths + chooseFolders(multiple: true).filter { !paths.contains($0) })
                } label: {
                    Image(systemName: "plus").frame(width: 22, height: 18)
                }
                .accessibilityLabel("Add Folder")
                .help(canAdd ? "Add Folder" : "Sign in and select this source to browse remote folders")
                .disabled(!canAdd)
                .sheet(isPresented: $browsing) {
                    if let remote {
                        SourceFolderBrowser(source: remote.id) { path in
                            if !paths.contains(path) { store(paths + [path]) }
                        }
                    }
                }
                Button {
                    store(paths.filter { $0 != selection })
                    selection = nil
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

/// A service's or source's own icon when it ships one as SVG or Font Awesome class, else a generic symbol.
struct ServiceIcon: View {
    let icon: Kopuz_V1_Icon
    var size: CGFloat = 20

    var body: some View {
        Group {
            if icon.kind == .svg, let shape = SVGPathShape(d: icon.value) {
                shape.fill()
            } else {
                Image(systemName: Self.symbol(for: icon))
                    .resizable()
                    .scaledToFit()
            }
        }
        .frame(width: size, height: size)
    }

    private static func symbol(for icon: Kopuz_V1_Icon) -> String {
        guard icon.kind == .class else { return "music.note.house" }
        let name = icon.value.split(separator: " ").last.map(String.init) ?? ""
        return switch name {
        case "fa-youtube": "play.rectangle.fill"
        case "fa-soundcloud": "cloud.fill"
        case "fa-apple": "apple.logo"
        case "fa-spotify": "waveform.circle.fill"
        case "fa-server": "server.rack"
        case "fa-compact-disc": "opticaldisc"
        case "fa-folder-tree": "folder.fill"
        case "fa-cloud": "cloud"
        case "fa-puzzle-piece": "puzzlepiece.extension"
        default: icon.symbol
        }
    }
}

/// Renders an SVG path `d` string (normalized to its bounding box inside a square frame).
private struct SVGPathShape: Shape {
    let path: Path
    let bounds: CGRect

    init?(d: String) {
        let parsed = Self.parse(d)
        let box = parsed.boundingRect
        guard !box.isEmpty, box.width > 0, box.height > 0 else { return nil }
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
                command = relative ? "l" : "L"
            case "L":
                guard let x = scanner.nextNumber(), let y = scanner.nextNumber() else { return path }
                current = relative ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
                path.addLine(to: current)
                lastControl = nil
                command = next
            case "H":
                guard let x = scanner.nextNumber() else { return path }
                current.x = relative ? current.x + x : x
                path.addLine(to: current)
                lastControl = nil
                command = next
            case "V":
                guard let y = scanner.nextNumber() else { return path }
                current.y = relative ? current.y + y : y
                path.addLine(to: current)
                lastControl = nil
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
                command = next
            case "S":
                guard let x2 = scanner.nextNumber(), let y2 = scanner.nextNumber(),
                      let x = scanner.nextNumber(), let y = scanner.nextNumber() else { return path }
                let c1 = lastControl.map { CGPoint(x: 2 * current.x - $0.x, y: 2 * current.y - $0.y) } ?? current
                let c2 = relative ? CGPoint(x: current.x + x2, y: current.y + y2) : CGPoint(x: x2, y: y2)
                let end = relative ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
                path.addCurve(to: end, control1: c1, control2: c2)
                lastControl = c2
                current = end
                command = next
            case "Q":
                guard let x1 = scanner.nextNumber(), let y1 = scanner.nextNumber(),
                      let x = scanner.nextNumber(), let y = scanner.nextNumber() else { return path }
                let c = relative ? CGPoint(x: current.x + x1, y: current.y + y1) : CGPoint(x: x1, y: y1)
                let end = relative ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
                path.addQuadCurve(to: end, control: c)
                lastControl = c
                current = end
                command = next
            case "Z":
                path.closeSubpath()
                current = subpathStart
                lastControl = nil
                command = "M"
            default:
                return path
            }
        }
        return path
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

        mutating func nextNumber() -> CGFloat? {
            skipSeparators()
            guard index < chars.count else { return nil }
            let start = index
            if chars[index] == "+" || chars[index] == "-" { index += 1 }
            var sawDot = false
            while index < chars.count {
                let c = chars[index]
                if c.isNumber { index += 1 }
                else if c == ".", !sawDot { sawDot = true; index += 1 }
                else if (c == "e" || c == "E"), index > start {
                    index += 1
                    if index < chars.count, chars[index] == "+" || chars[index] == "-" { index += 1 }
                } else { break }
            }
            guard index > start, let value = Double(String(chars[start..<index])) else { return nil }
            return CGFloat(value)
        }
    }
}
