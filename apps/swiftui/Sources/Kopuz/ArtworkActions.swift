import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

struct ArtworkActions: View {
    private nonisolated static let maxBytes = 20 * 1024 * 1024

    let target: Kopuz_V1_ArtworkTarget
    var removable = false

    var body: some View {
        Button("Choose Artwork…", systemImage: "photo") {
            Task { await choose() }
        }
        if removable {
            Button("Remove Artwork…", systemImage: "trash", role: .destructive) {
                ConfirmCenter.shared.ask(
                    String(localized: "Remove this artwork?"),
                    confirmTitle: String(localized: "Remove"),
                    destructive: true
                ) {
                    Task {
                        let result = await Daemon.shared.perform { [target] in
                            try await $0.removeArtwork(target)
                        }
                        if result != nil {
                            Daemon.shared.raise(Notice(level: .info, text: String(localized: "Artwork removed")))
                        }
                    }
                }
            }
        }
    }

    @MainActor
    private func choose() async {
        guard let url = await pickFiles(types: [.jpeg, .png, .webP], multiple: false).first else { return }
        let contentType = (try? url.resourceValues(forKeys: [.contentTypeKey]).contentType)
            ?? UTType(filenameExtension: url.pathExtension)
        guard let mime = contentType?.preferredMIMEType,
              ["image/jpeg", "image/png", "image/webp"].contains(mime) else {
            Daemon.shared.raise(Notice(
                level: .error,
                text: String(localized: "Choose a JPEG, PNG, or WebP image.")
            ))
            return
        }
        if let fileSize = try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize, fileSize > Self.maxBytes {
            Daemon.shared.raise(Notice(
                level: .error,
                text: String(localized: "Artwork image must be 20 MB or smaller.")
            ))
            return
        }
        let result = await Daemon.shared.perform { [target] api in
            let bytes = try Data(contentsOf: url)
            guard bytes.count <= Self.maxBytes else {
                throw CocoaError(.fileReadTooLarge)
            }
            return try await api.uploadArtwork(.with {
                $0.target = target
                $0.contentType = mime
                $0.bytes = bytes
            })
        }
        if result != nil {
            Daemon.shared.raise(Notice(level: .info, text: String(localized: "Artwork updated")))
        }
    }
}
