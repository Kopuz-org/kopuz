import KopuzProto
import SwiftUI

extension Kopuz_V1_DraftProbe {
    var warning: String? {
        switch outcome {
        case .folders(let list) where !list.folders.contains(where: { $0.exists && $0.readable && $0.audioFiles > 0 }):
            return fluent("mac_no_readable_audio_files_were_found")
        case .server(let server):
            switch server.outcome {
            case .unreachable: return fluent("mac_the_server_is_unreachable_check_the_address")
            case .status(let code) where code >= 500: return fluent("mac_the_server_returned_http_arg1", ["v1": "\(code)"])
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
                        if !folder.exists { Text(fluent("mac_not_found")) }
                        else if !folder.readable { Text(fluent("mac_no_read_access")) }
                        else if folder.atLeast { Text(fluent("mac_at_least_arg1_audio_files", ["v1": "\(folder.audioFiles)"])) }
                        else { Text(fluent("mac_arg1_audio_files", ["v1": "\(folder.audioFiles)"])) }
                    }
                }
            case .server(let server):
                switch server.outcome {
                case .reachable: Label(fluent("mac_connected"), systemImage: "checkmark.circle")
                case .unreachable: Label(fluent("mac_server_unavailable"), systemImage: "exclamationmark.triangle")
                case .status(let code): Text("HTTP \(String(code))")
                case nil: EmptyView()
                }
            case .notProbeable: Text(fluent("mac_sign_in_to_test_this_source"))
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
                Button(fluent("go_back"), systemImage: "chevron.backward") { stack.removeLast() }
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
                else if entries?.isEmpty == true { Text(fluent("no_subfolders")) }
            }
            HStack {
                Button(fluent("cancel")) { dismiss() }.keyboardShortcut(.cancelAction)
                Spacer()
                Button(fluent("mac_choose_this_folder")) {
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
    @State private var adding = false
    @State private var expanded = true
    @State private var removed: Kopuz_V1_RegistryEntry?

    var body: some View {
        let entries = preferences.config.radioRegistries
        let url = address.trimmingCharacters(in: .whitespacesAndNewlines)
        let duplicate = entries.contains { $0.url == url }
        Section(fluent("radio_registries")) {
            DisclosureGroup(fluent("radio_registries_active", [
                "enabled_count": String(entries.filter(\.enabled).count), "total": String(entries.count)
            ]), isExpanded: $expanded) {
                ForEach(entries, id: \.url) { entry in
                    HStack {
                        Toggle(isOn: Binding(get: { entry.enabled }, set: { enabled in
                            var updated = entry
                            updated.enabled = enabled
                            if enabled { validate(updated) }
                            else { put(updated) }
                        })) {
                            if entry.isDefault { Text(fluent("radio_default_registry")) }
                            Text(entry.url).lineLimit(2).truncationMode(.middle).help(entry.url)
                        }
                        .toggleStyle(.checkbox)
                        Spacer()
                        if !entry.isDefault {
                            Button(fluent("remove"), systemImage: "minus.circle", role: .destructive) {
                                removed = entry
                                preferences.edit(.radioRegistries(.with { $0.remove.url = entry.url }))
                            }
                            .labelStyle(.iconOnly)
                            .help(fluent("mac_remove_registry"))
                        }
                    }
                }
                HStack {
                    Button(fluent("mac_add_registry") + "…") { address = ""; result = nil; adding = true }
                    if checking { ProgressView().controlSize(.small) }
                    if let result { Text(result).font(.caption) }
                }
            }
            .disabled(checking)
            .setting(.radioRegistries)
        }
        .onChange(of: entries) {
            guard let removed, !entries.contains(where: { $0.url == removed.url }) else { return }
            self.removed = nil
            Daemon.shared.raise(.init(level: .info, text: fluent("mac_registry_removed")) {
                if !preferences.config.radioRegistries.contains(where: { $0.url == removed.url }) { put(removed) }
            })
        }
        .sheet(isPresented: $adding) {
            VStack(alignment: .leading, spacing: 16) {
                Text(fluent("add_radio_registry")).font(.headline)
                TextField(fluent("radio_registry_url_placeholder"), text: $address)
                    .autocorrectionDisabled()
                if duplicate { Text(fluent("radio_registry_exists")).foregroundStyle(.secondary) }
                if let result { Text(result).foregroundStyle(.secondary) }
                HStack {
                    if checking { ProgressView().controlSize(.small) }
                    Spacer()
                    Button(fluent("cancel"), role: .cancel) { adding = false }.keyboardShortcut(.cancelAction)
                    Button(fluent("add")) { validate(.with { $0.url = url; $0.enabled = true }) }
                        .disabled(url.isEmpty || duplicate)
                        .keyboardShortcut(.defaultAction)
                }
            }
            .padding(20)
            .frame(width: 420)
            .disabled(checking)
            .interactiveDismissDisabled(checking)
        }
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
                result = fluent("mac_arg1_stations", ["v1": "\(info.stations)"])
                put(entry)
                if address.trimmingCharacters(in: .whitespacesAndNewlines) == entry.url { address = ""; adding = false }
            } catch { result = Daemon.describe(error) }
        }
    }
}
