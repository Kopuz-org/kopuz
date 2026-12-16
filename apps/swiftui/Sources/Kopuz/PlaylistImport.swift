import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

enum PlaylistInput: Equatable {
    case file(Kopuz_V1_ImportPlaylistRequest)
    case external(Kopuz_V1_ImportExternalPlaylistRequest)

    init(url: URL, data: Data) {
        let name = url.deletingPathExtension().lastPathComponent
        let text = String(decoding: data, as: UTF8.self)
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
    @State private var error: String?
    private var daemon: Daemon { .shared }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(fluent("mac_import_playlist")).font(.headline)
            Button(fluent("mac_choose_m3u_m3u8_or_csv_file") + "…") { chooseFile() }
            Divider()
            TextField(fluent("mac_public_spotify_playlist_or_album_link"), text: $link)
                .textFieldStyle(.roundedBorder)
            if let error {
                Label(error, systemImage: "exclamationmark.triangle")
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
            HStack {
                if busy { ProgressView().controlSize(.small) }
                Spacer()
                Button(fluent("cancel"), role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button(fluent("mac_import_link")) {
                    let url = trimmed
                    run { .external(.with { $0.link = url }) }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(trimmed.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 420)
        .disabled(busy)
        .interactiveDismissDisabled(busy)
    }

    private var trimmed: String { link.trimmingCharacters(in: .whitespacesAndNewlines) }

    private func chooseFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = ["m3u", "m3u8", "csv"].compactMap { UTType(filenameExtension: $0) }
        guard panel.runModal() == .OK, let url = panel.url else { return }
        run { PlaylistInput(url: url, data: try Data(contentsOf: url)) }
    }

    private func run(_ input: @escaping @Sendable () throws -> PlaylistInput) {
        guard let api = daemon.api, !busy else { return }
        busy = true
        error = nil
        Task {
            defer { busy = false }
            do {
                let request = try await Task.detached(priority: .userInitiated, operation: input).value
                let result = try await request.send(to: api)
                if daemon.capabilities.sync { daemon.startJob(.playlistSync) }
                await daemon.loadPlaylists()
                dismiss()
                let key = result.missing.isEmpty ? "playlist_imported" : "playlist_imported_partly"
                daemon.raise(.init(level: .info, text: fluent(key, [
                    "matched": "\(result.matched)", "missing": "\(result.missing.count)",
                ])))
            } catch {
                self.error = Daemon.describe(error)
            }
        }
    }
}
