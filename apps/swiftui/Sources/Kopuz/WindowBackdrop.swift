import ImageIO
import SwiftUI
import UniformTypeIdentifiers

struct BackdropSettings: View {
    private var prefs: Preferences { .shared }
    @State private var choosing = false
    @State private var error: String?

    var body: some View {
        let config = prefs.config
        Section(fluent("mac_window_background")) {
            Toggle(fluent("mac_use_playing_cover"), isOn: prefs.binding(\.coverArtBackground) { .coverArtBackground($0) })
                .setting(.coverArtBackground)
            LabeledContent(fluent("mac_custom_image")) {
                HStack {
                    if !config.customBackgroundPath.isEmpty {
                        Text(config.customBackgroundPath).lineLimit(1).truncationMode(.middle)
                            .help(config.customBackgroundPath)
                        Button(fluent("remove")) { prefs.edit(.customBackgroundPath("")) }
                    }
                    Button(fluent("choose_image") + "…") { choosing = true }
                }
            }
            .setting(.customBackgroundPath)
            if let error { Text(error).foregroundStyle(.red) }
            if config.coverArtBackground || !config.customBackgroundPath.isEmpty {
                BackgroundLevel(title: fluent("mac_darkening"), unit: "%", maximum: 95,
                                value: config.coverArtDarkening) { prefs.edit(.coverArtDarkening($0)) }
                    .setting(.coverArtDarkening)
                BackgroundLevel(title: fluent("mac_blur"), unit: " px", maximum: 100,
                                value: config.coverArtBlur) { prefs.edit(.coverArtBlur($0)) }
                    .setting(.coverArtBlur)
            }
        }
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.image]) { result in
            do {
                let url = try result.get()
                guard CGImageSourceCreateWithURL(url as CFURL, nil) != nil else { throw CocoaError(.fileReadCorruptFile) }
                error = nil
                prefs.edit(.customBackgroundPath(url.path))
            } catch { self.error = error.localizedDescription }
        }
    }
}

private struct BackgroundLevel: View {
    let title: String
    let unit: String
    let maximum: Double
    let value: UInt32
    let save: (UInt32) -> Void
    @State private var dragging: Double?
    @State private var tracking = false

    var body: some View {
        let shown = dragging ?? Double(value)
        LabeledContent(title) {
            Slider(value: Binding(get: { shown }, set: { next in
                if tracking { dragging = next } else { save(UInt32(next)) }
            }), in: 0...maximum, step: 5) { editing in
                tracking = editing
                if !editing, let dragging {
                    save(UInt32(dragging))
                    self.dragging = nil
                }
            }
            .accessibilityLabel(title)
            .accessibilityValue(Text("\(Int(shown))\(unit)"))
            Text("\(Int(shown))\(unit)").monospacedDigit().frame(minWidth: 56, alignment: .trailing)
        }
    }
}

struct WindowBackdrop: Equatable {
    var cover = false
    var path = ""
    var darkening: UInt32 = 60
    var blur: UInt32 = 0

    var opacity: Double { 1 - Double(min(95, darkening)) / 100 }
    var radius: Double { Double(min(100, blur)) }
}

struct BackgroundImage: View {
    let options: WindowBackdrop
    @State private var file: CGImage?

    var body: some View {
        Color.clear.overlay {
            if let file, !options.path.isEmpty {
                Image(decorative: file, scale: 1).resizable().scaledToFill()
            } else if options.cover {
                Artwork(ref: Daemon.shared.playingArtwork, hq: true, showsPlaceholder: false)
            }
        }
        .blur(radius: options.radius)
        .clipped()
        .opacity(options.opacity)
        .task(id: options.path) {
            file = nil
            guard !options.path.isEmpty else { return }
            let image = await Self.thumbnail(options.path)
            if !Task.isCancelled { file = image }
        }
    }

    @concurrent nonisolated static func thumbnail(_ path: String) async -> CGImage? {
        guard let source = CGImageSourceCreateWithURL(URL(filePath: path) as CFURL, nil) else { return nil }
        return CGImageSourceCreateThumbnailAtIndex(source, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceThumbnailMaxPixelSize: 2048,
            kCGImageSourceCreateThumbnailWithTransform: true,
        ] as CFDictionary)
    }
}
