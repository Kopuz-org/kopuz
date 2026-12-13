import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

struct SourceStorage: View {
    let source: Source
    @State private var uploading = false
    @State private var quota: Kopuz_V1_StorageQuota?
    @State private var error: String?

    var body: some View {
        Section("Storage") {
            if let quota {
                LabeledContent("Available", value: quota.remainingBytes.formatted(.byteCount(style: .file)))
                if quota.quotaBytes > 0 {
                    ProgressView("Used", value: Double(min(quota.usedBytes, quota.quotaBytes)), total: Double(quota.quotaBytes))
                }
            }
            if let error { Text(error).foregroundStyle(.secondary) }
            if source.capabilities.uploads {
                Button("Upload Music…") { uploading = true }
                    .sheet(isPresented: $uploading) { MusicUploadSheet(source: source) }
            }
        }
        .task(id: uploading) {
            guard !uploading, source.capabilities.storageQuota, let api = Daemon.shared.api else { return }
            do {
                quota = try await api.getStorageQuota(.with { $0.id = source.id })
                error = nil
            } catch { self.error = Daemon.describe(error) }
        }
    }
}

struct UploadFile: Sendable {
    let url: URL
    let size: UInt64

    init(_ url: URL) throws {
        self.url = url
        let bytes = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        guard bytes > 0 else { throw CocoaError(.fileReadCorruptFile) }
        size = UInt64(bytes)
    }

    func stream(_ write: (Data) async throws -> Void) async throws {
        let file = try FileHandle(forReadingFrom: url)
        defer { try? file.close() }
        var remaining = size
        while remaining > 0 {
            try Task.checkCancellation()
            let count = Int(min(remaining, 256 * 1024))
            guard let data = try file.read(upToCount: count), !data.isEmpty else {
                throw CocoaError(.fileReadCorruptFile)
            }
            try await write(data)
            remaining -= UInt64(data.count)
        }
    }
}

private struct MusicUploadSheet: View {
    enum Destination: Hashable { case tags, existing(String), new }
    let source: Source
    @Environment(\.dismiss) private var dismiss
    @State private var targets = Kopuz_V1_UploadTargets()
    @State private var urls: [URL] = []
    @State private var destination = Destination.tags
    @State private var title = ""
    @State private var artist = ""
    @State private var sending = false
    @State private var error: String?
    private var daemon: Daemon { .shared }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Upload to \(source.name)").font(.headline)
            List(urls, id: \.self) { url in Text(url.lastPathComponent) }
                .frame(height: 140)
            Button("Choose Audio Files…") {
                let panel = NSOpenPanel()
                panel.allowedContentTypes = [.audio]
                panel.allowsMultipleSelection = true
                if panel.runModal() == .OK { urls = panel.urls }
            }
            Picker("Album", selection: $destination) {
                Text("From File Tags").tag(Destination.tags)
                if targets.newAlbums { Text("New Album").tag(Destination.new) }
                ForEach(targets.albums, id: \.id) { album in
                    Text(album.hasArtist ? "\(album.title) — \(album.artist)" : album.title)
                        .tag(Destination.existing(album.id))
                }
            }
            if destination == .new {
                TextField("Album Title", text: $title)
                TextField("Artist (Optional)", text: $artist)
            }
            if let error { Label(error, systemImage: "exclamationmark.triangle") }
            HStack {
                if sending { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Upload") { Task { await upload() } }
                    .keyboardShortcut(.defaultAction)
                    .disabled(urls.isEmpty || (destination == .new && title.trimmingCharacters(in: .whitespaces).isEmpty))
            }
        }
        .frame(width: 420)
        .padding(20)
        .disabled(sending)
        .interactiveDismissDisabled(sending)
        .task {
            guard let api = daemon.api else { return }
            do { targets = try await api.getUploadTargets(.with { $0.id = source.id }) }
            catch { self.error = Daemon.describe(error) }
        }
    }

    private func upload() async {
        guard let api = daemon.api, !sending else { return }
        sending = true
        error = nil
        let count = urls.count
        defer {
            sending = false
            if urls.count < count, daemon.activeSource?.id == source.id { daemon.startJob(.librarySync) }
        }
        let id = source.id
        do {
            if destination == .new {
                let files = try urls.map(UploadFile.init)
                let title = title.trimmingCharacters(in: .whitespaces)
                let artist = artist.trimmingCharacters(in: .whitespaces)
                _ = try await api.uploadAlbum(requestProducer: { writer in
                    try await writer.write(.with {
                        $0.sourceID = id
                        $0.title = title
                        if !artist.isEmpty { $0.artist = artist }
                        $0.totalBytes = files.reduce(0) { $0 + $1.size }
                    })
                    for file in files {
                        try await writer.write(.with {
                            $0.filename = file.url.lastPathComponent
                            $0.totalBytes = file.size
                        })
                        try await file.stream { data in try await writer.write(.with { $0.content = data }) }
                    }
                })
                urls = []
            } else {
                while let url = urls.first {
                    let file = try UploadFile(url)
                    _ = try await api.uploadTrack(requestProducer: { [destination] writer in
                        try await writer.write(.with {
                            $0.sourceID = id
                            $0.filename = url.lastPathComponent
                            $0.totalBytes = file.size
                            if case .existing(let album) = destination { $0.album = album }
                        })
                        try await file.stream { data in try await writer.write(.with { $0.content = data }) }
                    })
                    urls.removeFirst()
                }
            }
            dismiss()
        } catch { self.error = Daemon.describe(error) }
    }
}
