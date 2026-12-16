import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

struct ArtworkActions: View {
    let target: Kopuz_V1_ArtworkTarget
    var removable = false

    var body: some View {
        Button(fluent("mac_choose_artwork") + "…", systemImage: "photo") { Self.choose(for: target) }
        if removable {
            Button(fluent("mac_remove_artwork") + "…", systemImage: "trash", role: .destructive) {
                let alert = NSAlert()
                alert.messageText = fluent("mac_remove_this_artwork_question")
                alert.addButton(withTitle: fluent("remove"))
                alert.addButton(withTitle: fluent("cancel"))
                alert.buttons.first?.hasDestructiveAction = true
                Task {
                    guard await alert.confirmed() else { return }
                    _ = await Daemon.shared.perform { [target] in try await $0.removeArtwork(target) }
                }
            }
        }
    }

    static func pick() -> URL? {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.jpeg, .png, .webP, .gif, .bmp] + [UTType(filenameExtension: "avif")].compactMap { $0 }
        return panel.runModal() == .OK ? panel.url : nil
    }

    /// Pick a picture file and upload it as `target`'s artwork.
    static func choose(for target: Kopuz_V1_ArtworkTarget) {
        guard let url = pick(),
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
