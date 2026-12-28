import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

struct SourceStorage: View {
    private var daemon: Daemon { .shared }
    let source: Source
    @State private var uploading = false
    @State private var quota: Kopuz_V1_StorageQuota?
    @State private var loading = false
    @State private var error: String?

    var body: some View {
        Section("Storage") {
            if let quota {
                LabeledContent("Available") {
                    Text(quota.remainingBytes.formatted(.byteCount(style: .file)))
                        .monospacedDigit()
                }
                if quota.quotaBytes > 0 {
                    ProgressView(
                        value: Double(min(quota.usedBytes, quota.quotaBytes)),
                        total: Double(quota.quotaBytes)
                    ) {
                        Text("Used")
                    } currentValueLabel: {
                        Text("\(quota.usedBytes.formatted(.byteCount(style: .file))) of \(quota.quotaBytes.formatted(.byteCount(style: .file)))")
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                    }
                }
            } else if loading {
                LabeledContent("Available") {
                    ProgressView().controlSize(.small)
                }
            }
            if let error {
                Label(error, systemImage: "exclamationmark.triangle")
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if source.capabilities.uploads {
                LabeledContent("Uploads") {
                    Button("Upload Music…") { uploading = true }
                }
                .sheet(isPresented: $uploading) { MusicUploadSheet(source: source) }
            }
        }
        .task(id: "\(uploading)-\(daemon.connected)") {
            guard !uploading, source.capabilities.storageQuota, let api = daemon.api else { return }
            loading = quota == nil
            defer { loading = false }
            do {
                quota = try await api.getStorageQuota(.with { $0.id = source.id })
                error = nil
            } catch {
                if !Task.isCancelled, !Daemon.cancelled(error) {
                    self.error = Daemon.describe(error)
                }
            }
        }
    }
}

enum UploadFileError: LocalizedError {
    case empty(String)
    case tooLarge(String)
    case unreadable(String)

    var errorDescription: String? {
        switch self {
        case .empty(let name):
            String(localized: "\u{201C}\(name)\u{201D} is empty and can’t be uploaded.")
        case .tooLarge(let name):
            String(localized: "\u{201C}\(name)\u{201D} exceeds the 500 MB upload limit.")
        case .unreadable(let name):
            String(localized: "\u{201C}\(name)\u{201D} couldn’t be read.")
        }
    }
}

struct UploadFile: Sendable {
    static let maxBytes: UInt64 = 500 * 1024 * 1024

    let url: URL
    let size: UInt64

    init(_ url: URL) throws {
        self.url = url
        let bytes = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        guard bytes > 0 else { throw UploadFileError.empty(url.lastPathComponent) }
        let fileSize = UInt64(bytes)
        guard fileSize <= Self.maxBytes else { throw UploadFileError.tooLarge(url.lastPathComponent) }
        size = fileSize
    }

    func stream(_ write: (Data) async throws -> Void) async throws {
        let file = try FileHandle(forReadingFrom: url)
        defer { try? file.close() }
        var remaining = size
        while remaining > 0 {
            try Task.checkCancellation()
            let count = Int(min(remaining, 256 * 1024))
            guard let data = try file.read(upToCount: count), !data.isEmpty else {
                throw UploadFileError.unreadable(url.lastPathComponent)
            }
            try await write(data)
            remaining -= UInt64(data.count)
        }
    }
}

@MainActor
@Observable
private final class UploadProgress {
    var uploaded = 0
    var total = 0

    func reset(total: Int) {
        uploaded = 0
        self.total = total
    }

    func advance() {
        uploaded += 1
    }
}

private struct MusicUploadSheet: View {
    enum Destination: Hashable { case tags, existing(String), new }

    private static let audioTypes: [UTType] = {
        var types: [UTType] = [.audio]
        for ext in ["flac", "opus", "ogg", "m4a", "mp3", "wav", "aiff", "wv"] {
            if let type = UTType(filenameExtension: ext), !types.contains(type) {
                types.append(type)
            }
        }
        return types
    }()

    let source: Source
    @Environment(\.dismiss) private var dismiss
    @State private var targets = Kopuz_V1_UploadTargets()
    @State private var targetsLoaded = false
    @State private var targetsError: String?
    @State private var urls: [URL] = []
    @State private var sizes: [URL: UInt64] = [:]
    @State private var destination = Destination.tags
    @State private var title = ""
    @State private var artist = ""
    @State private var sending = false
    @State private var progress = UploadProgress()
    @State private var uploadTask: Task<Void, Never>?
    @State private var confirmingCancel = false
    @State private var dropTargeted = false
    @State private var error: String?
    private var daemon: Daemon { .shared }

    private var totalBytes: UInt64 {
        urls.reduce(0) { $0 + (sizes[$1] ?? 0) }
    }

    private var exceedsAlbumLimit: Bool {
        destination == .new && totalBytes > UploadFile.maxBytes
    }

    var body: some View {
        SheetScaffold(
            verbatim: String(localized: "Upload to \(source.name)"),
            error: error,
            width: 460,
            height: 500,
            minHeight: 400
        ) {
            GroupedSettingsForm {
                Section {
                    List {
                        ForEach(urls, id: \.self) { url in
                            HStack(spacing: 8) {
                                Text(url.lastPathComponent)
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                Spacer(minLength: 6)
                                if let bytes = sizes[url] {
                                    Text(bytes.formatted(.byteCount(style: .file)))
                                        .font(.caption.monospacedDigit())
                                        .foregroundStyle(.secondary)
                                }
                                Button {
                                    urls.removeAll { $0 == url }
                                    sizes.removeValue(forKey: url)
                                } label: {
                                    Image(systemName: "xmark.circle.fill")
                                        .foregroundStyle(.secondary)
                                        .frame(width: 22, height: 22)
                                        .contentShape(.rect)
                                }
                                .buttonStyle(.borderless)
                                .disabled(sending)
                                .help("Remove \(url.lastPathComponent)")
                                .accessibilityLabel("Remove \(url.lastPathComponent)")
                            }
                        }
                    }
                    .listStyle(.bordered)
                    .frame(height: 140)
                    .overlay {
                        if urls.isEmpty {
                            VStack(spacing: 6) {
                                Image(systemName: "arrow.down.doc")
                                    .font(.title3)
                                    .foregroundStyle(.tertiary)
                                    .accessibilityHidden(true)
                                Text("Drop audio files here or choose files below")
                                    .font(.callout)
                                    .foregroundStyle(.secondary)
                                    .multilineTextAlignment(.center)
                            }
                            .padding(.horizontal, 16)
                        }
                    }
                    .overlay {
                        if dropTargeted {
                            RoundedRectangle(cornerRadius: 6, style: .continuous)
                                .strokeBorder(.tint, lineWidth: 2)
                                .allowsHitTesting(false)
                        }
                    }
                    .dropDestination(for: URL.self) { dropped, _ in
                        guard !sending else { return false }
                        appendFiles(dropped.filter(\.isFileURL))
                        return true
                    } isTargeted: { targeted in
                        dropTargeted = !sending && targeted
                    }

                    HStack {
                        Button("Choose Audio Files…") {
                            Task {
                                let picked = await pickFiles(
                                    types: Self.audioTypes,
                                    multiple: true,
                                    prompt: String(localized: "Add")
                                )
                                appendFiles(picked)
                            }
                        }
                        .disabled(sending)
                        Spacer()
                        if !urls.isEmpty {
                            Text("\(counted(urls.count, "file")) · \(totalBytes.formatted(.byteCount(style: .file)))")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(exceedsAlbumLimit ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
                        }
                    }
                } header: {
                    Text("Files")
                }

                Section("Destination") {
                    LabeledContent("Album") {
                        HStack(spacing: 8) {
                            if !targetsLoaded {
                                ProgressView().controlSize(.small)
                            }
                            Picker("Album", selection: $destination) {
                                Text("From File Tags").tag(Destination.tags)
                                if targets.newAlbums { Text("New Album").tag(Destination.new) }
                                ForEach(targets.albums, id: \.id) { album in
                                    Text(album.hasArtist && !album.artist.isEmpty ? "\(album.title) · \(album.artist)" : album.title)
                                        .tag(Destination.existing(album.id))
                                }
                            }
                            .labelsHidden()
                            .disabled(sending || !targetsLoaded)
                        }
                    }
                    if let targetsError {
                        HStack(spacing: 8) {
                            Label(targetsError, systemImage: "exclamationmark.triangle")
                                .font(.caption)
                                .foregroundStyle(.orange)
                                .fixedSize(horizontal: false, vertical: true)
                            Spacer(minLength: 8)
                            Button("Retry") { Task { await loadTargets() } }
                                .controlSize(.small)
                        }
                    }
                    if destination == .new {
                        TextField("Album Title", text: $title, prompt: Text("Required"))
                            .disabled(sending)
                        TextField("Artist", text: $artist, prompt: Text("Optional"))
                            .disabled(sending)
                        if exceedsAlbumLimit {
                            Label("New album uploads can be at most 500 MB in total.", systemImage: "exclamationmark.triangle.fill")
                                .font(.caption)
                                .foregroundStyle(.red)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
            }
        } actions: {
            if sending {
                ProgressView().controlSize(.small)
                if progress.total > 0 {
                    Text("Uploading \(min(progress.uploaded + 1, progress.total)) of \(progress.total)…")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                        .lineLimit(1)
                }
            }
            Button("Cancel", role: .cancel) {
                if sending {
                    confirmingCancel = true
                } else {
                    dismiss()
                }
            }
            .keyboardShortcut(.cancelAction)
            Button("Upload") {
                uploadTask = Task { await upload() }
            }
            .buttonStyle(.borderedProminent)
            .keyboardShortcut(.defaultAction)
            .disabled(
                sending
                    || urls.isEmpty
                    || exceedsAlbumLimit
                    || (destination == .new && title.trimmingCharacters(in: .whitespaces).isEmpty)
            )
        }
        .interactiveDismissDisabled(sending)
        .confirmationDialog("Cancel upload?", isPresented: $confirmingCancel) {
            Button("Cancel Upload", role: .destructive) {
                uploadTask?.cancel()
                dismiss()
            }
            Button("Keep Uploading", role: .cancel) {}
        } message: {
            Text("Files that haven’t finished uploading yet will not be added to \(source.name).")
        }
        .onDisappear { uploadTask?.cancel() }
        .task { await loadTargets() }
    }

    private func appendFiles(_ incoming: [URL]) {
        for url in incoming where !urls.contains(url) {
            let bytes = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize).map { UInt64(max(0, $0)) } ?? 0
            urls.append(url)
            sizes[url] = bytes
        }
        error = nil
    }

    private func loadTargets() async {
        targetsLoaded = false
        targetsError = nil
        guard let api = daemon.api else {
            targetsError = fluent("daemon_unreachable")
            targetsLoaded = true
            return
        }
        do {
            targets = try await api.getUploadTargets(.with { $0.id = source.id })
        } catch {
            if !Task.isCancelled, !Daemon.cancelled(error) {
                targetsError = Daemon.describe(error)
            }
        }
        targetsLoaded = true
    }

    private func upload() async {
        guard !sending else { return }
        guard let api = daemon.api else {
            error = fluent("daemon_unreachable")
            return
        }
        sending = true
        error = nil
        let count = urls.count
        progress.reset(total: count)
        let progress = self.progress
        defer {
            sending = false
            if urls.count < count, daemon.activeSource?.id == source.id { daemon.startJob(.librarySync) }
        }
        let id = source.id
        do {
            if destination == .new {
                let files = try urls.map(UploadFile.init)
                let total = files.reduce(UInt64(0)) { $0 + $1.size }
                guard total <= UploadFile.maxBytes else {
                    error = String(localized: "Album uploads can be at most 500 MB in total.")
                    return
                }
                let title = title.trimmingCharacters(in: .whitespaces)
                let artist = artist.trimmingCharacters(in: .whitespaces)
                _ = try await api.uploadAlbum(requestProducer: { [progress] writer in
                    try await writer.write(.with {
                        $0.sourceID = id
                        $0.title = title
                        if !artist.isEmpty { $0.artist = artist }
                        $0.totalBytes = total
                    })
                    for file in files {
                        try Task.checkCancellation()
                        try await writer.write(.with {
                            $0.filename = file.url.lastPathComponent
                            $0.totalBytes = file.size
                        })
                        try await file.stream { data in try await writer.write(.with { $0.content = data }) }
                        await progress.advance()
                    }
                })
                urls = []
                sizes = [:]
            } else {
                while let url = urls.first {
                    try Task.checkCancellation()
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
                    sizes.removeValue(forKey: url)
                    progress.advance()
                }
            }
            dismiss()
        } catch {
            if !Task.isCancelled { self.error = Daemon.describe(error) }
        }
    }
}
