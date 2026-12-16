import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

struct ArtworkActions: View {
    let target: Kopuz_V1_ArtworkTarget
    var removable = false

    var body: some View {
        Button("Choose Artwork…", systemImage: "photo") { choose() }
        if removable {
            Button("Remove Artwork…", systemImage: "trash", role: .destructive) {
                let alert = NSAlert()
                alert.messageText = String(localized: "Remove this artwork?")
                alert.addButton(withTitle: String(localized: "Remove"))
                alert.addButton(withTitle: String(localized: "Cancel"))
                alert.buttons.first?.hasDestructiveAction = true
                guard alert.runModal() == .alertFirstButtonReturn else { return }
                Task { _ = await Daemon.shared.perform { [target] in try await $0.removeArtwork(target) } }
            }
        }
    }

    static func pick() -> URL? {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.jpeg, .png, .webP, .gif, .bmp] + [UTType(filenameExtension: "avif")].compactMap { $0 }
        return panel.runModal() == .OK ? panel.url : nil
    }

    private func choose() {
        guard let url = Self.pick(),
              let mime = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType else { return }
        Task {
            _ = await Daemon.shared.perform { [target] api in
                let bytes = try Data(contentsOf: url)
                return try await api.uploadArtwork(.with {
                    $0.target = target
                    $0.contentType = mime
                    $0.bytes = bytes
                })
            }
        }
    }
}
