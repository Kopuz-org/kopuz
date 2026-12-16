import KopuzProto
import SwiftUI

extension Kopuz_V1_DraftProbe {
    var warning: String? {
        switch outcome {
        case .folders(let list) where !list.folders.contains(where: { $0.exists && $0.readable && $0.audioFiles > 0 }):
            return "No readable audio files were found in the selected folders."
        case .server(let server):
            switch server.outcome {
            case .unreachable: return "The server is unreachable. Check the address."
            case .status(let code) where code >= 500: return "The server returned HTTP \(code)."
            default: return nil
            }
        default: return nil
        }
    }
}

struct DraftTest: View {
    let response: Kopuz_V1_DraftProbe

    var body: some View {
        Section {
            switch response.outcome {
            case .folders(let list):
                ForEach(list.folders, id: \.path) { folder in
                    LabeledContent(folder.path) {
                        if !folder.exists { Text("Not found") }
                        else if !folder.readable { Text("No read access") }
                        else if folder.atLeast { Text("At least \(folder.audioFiles) audio files") }
                        else { Text("\(folder.audioFiles) audio files") }
                    }
                }
            case .server(let server):
                switch server.outcome {
                case .reachable: Label("Connected", systemImage: "checkmark.circle")
                case .unreachable: Label("Server unavailable", systemImage: "exclamationmark.triangle")
                case .status(let code): Text("HTTP \(String(code))")
                case nil: EmptyView()
                }
            case .notProbeable: Text("Sign in to test this source.")
            case nil: EmptyView()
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
    @State private var error: String?

    var body: some View {
        let path = stack.last ?? "/"
        VStack {
            HStack {
                Button("Back", systemImage: "chevron.backward") { stack.removeLast() }
                    .disabled(stack.count < 2)
                Text(path).lineLimit(1).truncationMode(.middle)
                Spacer()
            }
            List(entries ?? [], id: \.path) { entry in
                Button {
                    stack.append(entry.path)
                } label: {
                    HStack {
                        Label(entry.name, systemImage: "folder")
                        Spacer()
                        Image(systemName: "chevron.forward")
                    }.contentShape(Rectangle())
                }.buttonStyle(.plain)
            }
            .overlay {
                if let error { Text(error) }
                else if entries == nil { ProgressView() }
                else if entries?.isEmpty == true { Text("No subfolders") }
            }
            HStack {
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Spacer()
                Button("Choose This Folder") {
                    choose(path)
                    dismiss()
                }.keyboardShortcut(.defaultAction).disabled(entries == nil)
            }
        }
        .padding()
        .frame(width: 460, height: 380)
        .task(id: path) {
            error = nil
            entries = nil
            do {
                let result = try await Daemon.shared.api?.browseSource(.with { $0.id = source; $0.path = path })
                try Task.checkCancellation()
                entries = result?.entries
            } catch {
                if !Task.isCancelled { self.error = Daemon.describe(error) }
            }
        }
    }
}

struct RadioRegistries: View {
    private var preferences: Preferences { .shared }
    @State private var address = ""
    @State private var checking = false
    @State private var result: String?
    @State private var removing: Kopuz_V1_RegistryEntry?

    var body: some View {
        let entries = preferences.config.radioRegistries
        let url = address.trimmingCharacters(in: .whitespacesAndNewlines)
        Section("Radio Registries") {
            VStack(alignment: .leading, spacing: 10) {
                ForEach(entries, id: \.url) { entry in
                    HStack {
                        Toggle(entry.url, isOn: Binding(get: { entry.enabled }, set: { enabled in
                            var updated = entry
                            updated.enabled = enabled
                            if enabled { validate(updated) }
                            else { put(updated) }
                        }))
                        Spacer()
                        if !entry.isDefault {
                            Button("Remove", systemImage: "minus.circle", role: .destructive) { removing = entry }
                                .labelStyle(.iconOnly)
                        }
                    }
                }
                HStack {
                    TextField("Registry URL", text: $address)
                    Button("Add") {
                        validate(.with { $0.url = url; $0.enabled = true })
                    }.disabled(url.isEmpty || entries.contains { $0.url == url })
                }
                if checking { ProgressView().controlSize(.small) }
                if let result { Text(result).font(.caption) }
            }
            .disabled(checking)
            .setting(.radioRegistries)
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
        checking = true
        result = nil
        Task {
            defer { checking = false }
            guard let api = Daemon.shared.api else { return }
            do {
                let info = try await api.validateRadioRegistry(.with { $0.url = entry.url })
                result = String(localized: "\(info.stations) stations")
                put(entry)
                if address.trimmingCharacters(in: .whitespacesAndNewlines) == entry.url { address = "" }
            } catch { result = Daemon.describe(error) }
        }
    }
}
