import AppKit
import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

enum PlaylistInput: Equatable {
    case file(Kopuz_V1_ImportPlaylistRequest)
    case external(Kopuz_V1_ImportExternalPlaylistRequest)

    init(url: URL, data: Data) {
        let name = url.deletingPathExtension().lastPathComponent
        // Older players write .m3u in the system's code page, and a mangled path finds no song.
        let text = String(data: data, encoding: .utf8) ?? String(data: data, encoding: .windowsCP1252)
            ?? String(decoding: data, as: UTF8.self)
        let contents = text.hasPrefix("\u{feff}") ? String(text.dropFirst()) : text
        if url.pathExtension.lowercased() == "csv" {
            self = .external(.with { $0.csv = .with {
                $0.name = name
                $0.text = contents
            } })
        } else {
            self = .file(.with {
                $0.name = name
                $0.m3U = contents
                $0.baseDir = url.deletingLastPathComponent().path
            })
        }
    }

    func send(to api: KopuzClient) async throws -> Kopuz_V1_PlaylistImport {
        switch self {
        case .file(let request): try await api.importPlaylist(request)
        case .external(let request): try await api.importExternalPlaylist(request)
        }
    }
}

struct PlaylistImportSheet: View {
    private enum SourceMode: String, CaseIterable, Identifiable {
        case file, link
        var id: Self { self }
        var title: LocalizedStringKey {
            switch self {
            case .file: "File"
            case .link: "Link"
            }
        }
    }

    private nonisolated static let maxFileBytes = 20 * 1024 * 1024

    @Environment(\.dismiss) private var dismiss
    @State private var mode: SourceMode = .file
    @State private var selectedFile: URL?
    @State private var link = ""
    @State private var busy = false
    @State private var importTask: Task<Void, Never>?
    @State private var error: String?
    @State private var summary: Kopuz_V1_PlaylistImport?
    @State private var copiedMissing = false
    @FocusState private var linkFocused: Bool
    private var daemon: Daemon { .shared }

    private var sheetHeight: CGFloat {
        guard let summary else { return 268 }
        return summary.missing.isEmpty ? 216 : 380
    }

    var body: some View {
        SheetScaffold(
            title: summary == nil ? "Import Playlist" : "Import Summary",
            error: error,
            busy: busy,
            width: 460,
            height: sheetHeight
        ) {
            if let summary {
                summaryView(summary)
            } else {
                inputView
            }
        } actions: {
            if let summary {
                if !summary.missing.isEmpty {
                    Button(copiedMissing ? "Copied" : "Copy Missing") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(summary.missing.joined(separator: "\n"), forType: .string)
                        copiedMissing = true
                    }
                }
                Button("Done") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            } else {
                if busy {
                    ProgressView().controlSize(.small)
                    Text("Importing…")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                Button("Cancel", role: .cancel) {
                    cancelImport()
                }
                .keyboardShortcut(.cancelAction)
                Button(mode == .file ? "Import File" : "Import Link", action: submit)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!canSubmit)
            }
        }
        .onExitCommand {
            if summary != nil {
                dismiss()
            } else if !busy {
                cancelImport()
            }
        }
        .onChange(of: mode) { _, next in
            error = nil
            if next == .link { linkFocused = true }
        }
        .onDisappear { importTask?.cancel() }
    }

    private var inputView: some View {
        VStack(alignment: .leading, spacing: 14) {
            Picker("Source", selection: $mode) {
                ForEach(SourceMode.allCases) { item in
                    Text(item.title).tag(item)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            if mode == .file {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Choose an M3U, M3U8, or CSV playlist file from this Mac.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                    HStack(spacing: 10) {
                        Button("Choose File…") {
                            Task { await chooseFile() }
                        }
                        if let selectedFile {
                            Text(selectedFile.lastPathComponent)
                                .font(.callout.weight(.medium))
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Spacer(minLength: 0)
                            Button("Clear") { self.selectedFile = nil }
                                .buttonStyle(.borderless)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            } else {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Paste a public Spotify playlist or album link.")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                    TextField("URL", text: $link, prompt: Text(verbatim: "https://open.spotify.com/playlist/…"))
                        .textFieldStyle(.roundedBorder)
                        .labelsHidden()
                        .focused($linkFocused)
                        .onSubmit(submit)
                    if let linkValidation {
                        Label(linkValidation, systemImage: "info.circle")
                            .font(.caption)
                            .foregroundStyle(.orange)
                    }
                }
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private func summaryView(_ result: Kopuz_V1_PlaylistImport) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: result.matched == 0 ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                    .foregroundStyle(result.matched == 0 ? .orange : .green)
                Text(result.matched == 0
                    ? String(localized: "No matching songs were found in your library.")
                    : String(localized: "Imported \(counted(Int(result.matched), "song")) · \(counted(result.missing.count, "song")) unmatched"))
                    .font(.callout.weight(.medium))
                    .fixedSize(horizontal: false, vertical: true)
            }
            if !result.missing.isEmpty {
                Text("Unmatched Songs")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.top, 2)
                List(Array(result.missing.enumerated()), id: \.offset) { _, entry in
                    Text(entry)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                        .lineLimit(2)
                }
                .listStyle(.bordered)
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private var trimmedLink: String { link.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var validURL: Bool {
        guard let url = URL(string: trimmedLink),
              let scheme = url.scheme?.lowercased(),
              scheme == "http" || scheme == "https",
              let host = url.host, !host.isEmpty else { return false }
        return true
    }

    private var linkValidation: String? {
        guard mode == .link, !trimmedLink.isEmpty, !validURL else { return nil }
        return String(localized: "Enter a valid http or https link.")
    }

    private var canSubmit: Bool {
        guard !busy else { return false }
        switch mode {
        case .file: return selectedFile != nil
        case .link: return !trimmedLink.isEmpty && validURL
        }
    }

    private func chooseFile() async {
        let types = ["m3u", "m3u8", "csv"].compactMap { UTType(filenameExtension: $0) }
        let urls = await pickFiles(types: types, multiple: false, prompt: String(localized: "Choose"))
        guard let url = urls.first else { return }
        if let size = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, size > Self.maxFileBytes {
            error = String(localized: "Playlist file is larger than 20 MB.")
            return
        }
        error = nil
        selectedFile = url
    }

    private func submit() {
        guard canSubmit else { return }
        switch mode {
        case .file:
            guard let url = selectedFile else { return }
            run {
                let data = try Data(contentsOf: url)
                guard data.count <= Self.maxFileBytes else {
                    throw NSError(domain: "Kopuz", code: 1, userInfo: [
                        NSLocalizedDescriptionKey: String(localized: "Playlist file is larger than 20 MB."),
                    ])
                }
                return PlaylistInput(url: url, data: data)
            }
        case .link:
            let url = trimmedLink
            run { .external(.with { $0.link = url }) }
        }
    }

    private func cancelImport() {
        let wasBusy = busy
        importTask?.cancel()
        if wasBusy {
            // Refresh playlists in case the daemon already created the playlist before cancellation.
            Task { await daemon.loadPlaylists() }
        }
        dismiss()
    }

    private func run(_ input: @escaping @Sendable () throws -> PlaylistInput) {
        guard !busy else { return }
        guard let api = daemon.api else {
            error = fluent("daemon_unreachable")
            return
        }
        busy = true
        error = nil
        importTask = Task {
            defer { busy = false }
            do {
                let request = try await Task.detached(priority: .userInitiated, operation: input).value
                try Task.checkCancellation()
                let result = try await request.send(to: api)
                try Task.checkCancellation()
                if daemon.capabilities.sync { daemon.startJob(.playlistSync) }
                await daemon.loadPlaylists()
                if result.missing.isEmpty && result.matched > 0 {
                    dismiss()
                    daemon.raise(.init(level: .info, text: fluent("playlist_imported", [
                        "matched": "\(result.matched)", "missing": "0",
                    ])))
                } else {
                    copiedMissing = false
                    summary = result
                }
            } catch {
                if !Task.isCancelled { self.error = Daemon.describe(error) }
            }
        }
    }
}
