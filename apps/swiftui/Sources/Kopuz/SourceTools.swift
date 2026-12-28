import KopuzProto
import SwiftUI

struct DraftTest: View {
    let draft: Kopuz_V1_SourceDraft
    @State private var response: Kopuz_V1_DraftProbe?
    @State private var error: String?
    @State private var testing = false
    @State private var task: Task<Void, Never>?

    var body: some View {
        Section {
            LabeledContent("Connection") {
                HStack(spacing: 8) {
                    if testing {
                        ProgressView().controlSize(.small)
                    }
                    Button(testing ? "Testing…" : "Test Connection") { test() }
                        .disabled(testing)
                }
            }
            if let error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .font(.callout)
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
            switch response?.outcome {
            case .folders(let list):
                ForEach(list.folders, id: \.path) { folder in
                    LabeledContent {
                        if !folder.exists {
                            Text("Not found").foregroundStyle(.red)
                        } else if !folder.readable {
                            Text("No read access").foregroundStyle(.orange)
                        } else if folder.atLeast {
                            Text("At least \(counted(folder.audioFiles, "audio file"))")
                        } else {
                            Text(counted(folder.audioFiles, "audio file"))
                        }
                    } label: {
                        Text((folder.path as NSString).abbreviatingWithTildeInPath)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                }
            case .server(let server):
                switch server.outcome {
                case .reachable:
                    Label {
                        Text("Connected")
                    } icon: {
                        Image(systemName: "checkmark.circle.fill")
                            .foregroundStyle(.green)
                    }
                case .unreachable:
                    Label("Server unavailable", systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red)
                case .status(let code):
                    Label {
                        Text("HTTP \(String(code))")
                    } icon: {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(.orange)
                    }
                case nil:
                    EmptyView()
                }
            case .notProbeable:
                Text("Sign in to test this source.")
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            case nil:
                EmptyView()
            }
        }
        .onChange(of: draft) {
            cancelProbe()
        }
        .onDisappear {
            cancelProbe()
        }
    }

    private func cancelProbe() {
        task?.cancel()
        task = nil
        testing = false
        response = nil
        error = nil
    }

    private func test() {
        task?.cancel()
        testing = true
        response = nil
        error = nil
        let targetDraft = draft
        task = Task {
            defer {
                if !Task.isCancelled { testing = false }
            }
            guard let api = Daemon.shared.api else {
                if !Task.isCancelled { error = fluent("daemon_unreachable") }
                return
            }
            do {
                let probe = try await api.probeSourceDraft(targetDraft)
                guard !Task.isCancelled else { return }
                response = probe
            } catch {
                guard !Task.isCancelled, !Daemon.cancelled(error) else { return }
                self.error = Daemon.describe(error)
            }
        }
    }
}

struct SourceFolderBrowser: View {
    let source: String
    let choose: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var stack = ["/"]
    @State private var entries: [Kopuz_V1_SourceFolderEntry]?
    @State private var selectedPath: String?
    @State private var error: String?
    @State private var reloadToken = 0

    private var currentPath: String { stack.last ?? "/" }
    private var chosenPath: String { selectedPath ?? currentPath }

    var body: some View {
        SheetScaffold(
            title: "Choose Folder",
            width: 460,
            height: 400
        ) {
            VStack(spacing: 0) {
                HStack(spacing: 8) {
                    Button {
                        selectedPath = nil
                        stack.removeLast()
                    } label: {
                        Image(systemName: "chevron.backward")
                            .frame(width: 24, height: 22)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.borderless)
                    .disabled(stack.count < 2)
                    .help("Back")
                    .accessibilityLabel("Back")

                    Text(currentPath)
                        .font(.callout.monospaced())
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .help(currentPath)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 8)

                Divider()

                List(entries ?? [], id: \.path, selection: $selectedPath) { entry in
                    HStack {
                        Label(entry.name, systemImage: "folder")
                            .lineLimit(1)
                        Spacer()
                        Button {
                            open(entry.path)
                        } label: {
                            Image(systemName: "chevron.forward")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.secondary)
                                .frame(width: 24, height: 22)
                                .contentShape(.rect)
                        }
                        .buttonStyle(.borderless)
                        .help("Open \(entry.name)")
                        .accessibilityLabel("Open \(entry.name)")
                    }
                    .tag(entry.path)
                    .contentShape(.rect)
                    .onTapGesture(count: 2) { open(entry.path) }
                }
                .listStyle(.inset)
                .overlay {
                    if let error {
                        ContentUnavailableView {
                            Label("Couldn't Open Folder", systemImage: "exclamationmark.triangle")
                        } description: {
                            Text(error)
                        } actions: {
                            Button("Try Again") { reloadToken += 1 }
                        }
                    } else if entries == nil {
                        ProgressView()
                    } else if entries?.isEmpty == true {
                        Text("No subfolders")
                            .foregroundStyle(.secondary)
                    }
                }
            }
        } actions: {
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
            Button(selectedPath == nil ? "Choose This Folder" : "Choose Folder") {
                choose(chosenPath)
                dismiss()
            }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(.defaultAction)
            .disabled(entries == nil && selectedPath == nil)
        }
        .task(id: "\(currentPath)-\(reloadToken)") {
            error = nil
            entries = nil
            selectedPath = nil
            guard let api = Daemon.shared.api else {
                error = fluent("daemon_unreachable")
                return
            }
            do {
                let result = try await api.browseSource(.with { $0.id = source; $0.path = currentPath })
                try Task.checkCancellation()
                entries = result.entries
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error) {
                    self.error = Daemon.describe(error)
                }
            }
        }
    }

    private func open(_ path: String) {
        selectedPath = nil
        stack.append(path)
    }
}

struct RadioRegistries: View {
    private var preferences: Preferences { .shared }
    @State private var address = ""
    @State private var checking = false
    @State private var result: String?
    @State private var resultIsError = false
    @State private var removing: Kopuz_V1_RegistryEntry?
    @State private var validateTask: Task<Void, Never>?

    var body: some View {
        let entries = preferences.config.radioRegistries
        let url = address.trimmingCharacters(in: .whitespacesAndNewlines)
        let lock = preferences.lock(.radioRegistries)
        let disabled = checking || lock != nil

        Section {
            ForEach(entries, id: \.url) { entry in
                LabeledContent {
                    HStack(spacing: 8) {
                        Toggle(entry.url, isOn: Binding(get: { entry.enabled }, set: { enabled in
                            var updated = entry
                            updated.enabled = enabled
                            if enabled { validate(updated) }
                            else { put(updated) }
                        }))
                        .labelsHidden()
                        .disabled(disabled)
                        if !entry.isDefault {
                            Button(role: .destructive) {
                                removing = entry
                            } label: {
                                Image(systemName: "minus.circle")
                                    .frame(width: 22, height: 22)
                                    .contentShape(.rect)
                            }
                            .buttonStyle(.borderless)
                            .disabled(disabled)
                            .help("Remove Registry")
                            .accessibilityLabel("Remove \(entry.url)")
                        }
                    }
                } label: {
                    Text(entry.url)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
            }
            LabeledContent("Add Registry") {
                HStack(spacing: 8) {
                    TextField("Registry URL", text: $address, prompt: Text(verbatim: "https://example.com/registry.json"))
                        .textFieldStyle(.roundedBorder)
                        .labelsHidden()
                        .textContentType(.URL)
                        .autocorrectionDisabled()
                        .disabled(disabled)
                        .onSubmit {
                            if !url.isEmpty, !entries.contains(where: { $0.url == url }) {
                                validate(.with { $0.url = url; $0.enabled = true })
                            }
                        }
                    if checking { ProgressView().controlSize(.small) }
                    Button("Add") {
                        validate(.with { $0.url = url; $0.enabled = true })
                    }
                    .disabled(disabled || url.isEmpty || entries.contains { $0.url == url })
                }
            }
            if let result {
                if resultIsError {
                    Label(result, systemImage: "exclamationmark.triangle.fill")
                        .font(.caption)
                        .foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                } else {
                    Label {
                        Text(result)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    } icon: {
                        Image(systemName: "checkmark.circle.fill")
                            .font(.caption)
                            .foregroundStyle(.green)
                    }
                }
            }
        } header: {
            Text("Radio Registries")
        } footer: {
            if let lock { LockNote(text: lock) }
        }
        .onDisappear {
            validateTask?.cancel()
            validateTask = nil
            checking = false
        }
        .confirmationDialog("Remove this radio registry?", isPresented: Binding(
            get: { removing != nil }, set: { if !$0 { removing = nil } }
        ), presenting: removing) { entry in
            Button("Remove", role: .destructive) {
                preferences.edit(.radioRegistries(.with { $0.remove.url = entry.url }))
            }
        } message: { entry in Text(entry.url) }
    }

    private func put(_ entry: Kopuz_V1_RegistryEntry) {
        preferences.edit(.radioRegistries(.with { $0.put = entry }))
    }

    private func validate(_ entry: Kopuz_V1_RegistryEntry) {
        validateTask?.cancel()
        checking = true
        result = nil
        resultIsError = false
        validateTask = Task {
            defer {
                if !Task.isCancelled { checking = false }
            }
            guard let api = Daemon.shared.api else {
                if !Task.isCancelled {
                    result = fluent("daemon_unreachable")
                    resultIsError = true
                }
                return
            }
            do {
                let info = try await api.validateRadioRegistry(.with { $0.url = entry.url })
                guard !Task.isCancelled else { return }
                result = counted(info.stations, "station")
                resultIsError = false
                put(entry)
                if address.trimmingCharacters(in: .whitespacesAndNewlines) == entry.url { address = "" }
            } catch {
                guard !Task.isCancelled, !Daemon.cancelled(error) else { return }
                result = Daemon.describe(error)
                resultIsError = true
            }
        }
    }
}
