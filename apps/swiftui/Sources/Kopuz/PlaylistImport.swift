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
    @Environment(\.dismiss) private var dismiss
    @State private var link = ""
    @State private var busy = false
    @State private var importTask: Task<Void, Never>?
    @State private var error: String?
    private var daemon: Daemon { .shared }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Import Playlist").font(.headline)
            Button("Choose M3U, M3U8, or CSV File…") { chooseFile() }
                .disabled(busy)
            Divider()
            TextField("Public Spotify playlist or album link", text: $link)
                .textFieldStyle(.roundedBorder)
                .disabled(busy)
            if let error {
                Label(error, systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
            HStack {
                if busy { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel", role: .cancel) {
                    importTask?.cancel()
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)
                Button("Import Link") {
                    let url = trimmed
                    run { .external(.with { $0.link = url }) }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(busy || trimmed.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 420)
        .interactiveDismissDisabled(busy)
        .onDisappear { importTask?.cancel() }
    }

    private var trimmed: String { link.trimmingCharacters(in: .whitespacesAndNewlines) }

    private func chooseFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = ["m3u", "m3u8", "csv"].compactMap { UTType(filenameExtension: $0) }
        guard panel.runModal() == .OK, let url = panel.url else { return }
        run { PlaylistInput(url: url, data: try Data(contentsOf: url)) }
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
                dismiss()
                let key = result.missing.isEmpty ? "playlist_imported" : "playlist_imported_partly"
                daemon.raise(.init(level: .info, text: fluent(key, [
                    "matched": "\(result.matched)", "missing": "\(result.missing.count)",
                ])))
            } catch {
                if !Task.isCancelled { self.error = Daemon.describe(error) }
            }
        }
    }
}
