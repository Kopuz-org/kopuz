import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

struct SourceStorage: View {
    let source: Source
    @State private var uploading = false
    @State private var revision = 0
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
                    .sheet(isPresented: $uploading) { MusicUploadSheet(source: source) { revision += 1 } }
            }
        }
        .task(id: revision) {
            guard source.capabilities.storageQuota, let api = Daemon.shared.api else { return }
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

struct UploadEntry: Identifiable {
    enum Status: Equatable {
        case waiting, sending, done, failed(String)
    }

    static let maxBytes: UInt64 = 500 * 1024 * 1024
    let id: URL
    let size: UInt64
    var status: Status

    init(_ url: URL) {
        id = url
        do {
            size = try UploadFile(url).size
            status = size > Self.maxBytes ? .failed(String(localized: "Larger than 500 MB")) : .waiting
        } catch {
            size = 0
            status = .failed(error.localizedDescription)
        }
    }

    static func append(_ urls: [URL], to entries: inout [Self]) -> Bool {
        var seen = Set(entries.map(\.id))
        let count = entries.count
        for url in urls where url.isFileURL {
            let path = url.standardizedFileURL.resolvingSymlinksInPath()
            guard UTType(filenameExtension: path.pathExtension)?.conforms(to: .audio) == true,
                  seen.insert(path).inserted else { continue }
            entries.append(Self(path))
        }
        return count != entries.count
    }
}

struct MusicUploadSheet: View {
    enum Destination: Hashable { case tags, existing(String), new }
    let source: Source
    var uploaded: () -> Void = {}
    @Environment(\.dismiss) private var dismiss
    @State private var targets = Kopuz_V1_UploadTargets()
    @State private var entries: [UploadEntry] = []
    @State private var destination = Destination.tags
    @State private var title = ""
    @State private var artist = ""
    @State private var sending = false
    @State private var error: String?
    @State private var discarding = false
    @State private var targeted = false
    private var daemon: Daemon { .shared }
    private var pending: [Int] { entries.indices.filter { entries[$0].status == .waiting } }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Upload to \(source.name)").font(.title2.bold())
            HStack {
                Label("Drop audio files here", systemImage: "square.and.arrow.down")
                Spacer()
                Button("Choose Audio Files…") {
                    let panel = NSOpenPanel()
                    panel.allowedContentTypes = [.audio]
                    panel.allowsMultipleSelection = true
                    if panel.runModal() == .OK { _ = add(panel.urls) }
                }
            }
            .padding(16)
            .background(targeted ? Color.accentColor.opacity(0.14) : Color.secondary.opacity(0.08), in: .rect(cornerRadius: 10))
            .overlay { RoundedRectangle(cornerRadius: 10).stroke(targeted ? Color.accentColor : Color.secondary.opacity(0.35), style: StrokeStyle(dash: [5, 4])) }
            .dropDestination(for: URL.self) { urls, _ in add(urls) } isTargeted: { targeted = $0 }
            if !entries.isEmpty {
                List(entries) { entry in row(entry) }.frame(height: 182)
            }
            if targets.newAlbums || !targets.albums.isEmpty {
                Picker("Album", selection: $destination) {
                    Text("From File Tags").tag(Destination.tags)
                    if targets.newAlbums { Text("New Album").tag(Destination.new) }
                    ForEach(targets.albums, id: \.id) { album in
                        Text(album.hasArtist ? "\(album.title) · \(album.artist)" : album.title)
                            .tag(Destination.existing(album.id))
                    }
                }
            }
            if destination == .new {
                TextField("Album Title", text: $title)
                TextField("Artist (Optional)", text: $artist)
            }
            if let error { Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.red) }
            HStack {
                if sending {
                    let done = entries.count { $0.status == .done }
                    ProgressView(value: Double(done), total: Double(entries.count)).frame(maxWidth: 200)
                    Text("\(done) of \(entries.count)").monospacedDigit()
                }
                Spacer()
                Button("Cancel", role: .cancel) {
                    if pending.isEmpty { dismiss() } else { discarding = true }
                }
                .keyboardShortcut(.cancelAction)
                .confirmationDialog("Discard pending uploads?", isPresented: $discarding) {
                    Button("Discard", role: .destructive) { dismiss() }
                    Button("Keep Editing", role: .cancel) {}
                }
                Button("Upload \(pending.count)") { Task { await upload(pending) } }
                    .keyboardShortcut(.defaultAction)
                    .disabled(pending.isEmpty || (destination == .new && title.trimmingCharacters(in: .whitespaces).isEmpty))
            }
        }
        .frame(width: 520).padding(20)
        .disabled(sending)
        .interactiveDismissDisabled(sending || !pending.isEmpty)
        .task {
            guard let api = daemon.api else { return }
            do { targets = try await api.getUploadTargets(.with { $0.id = source.id }) }
            catch { self.error = Daemon.describe(error) }
        }
    }

    private func add(_ urls: [URL]) -> Bool {
        guard !sending else { return false }
        let added = UploadEntry.append(urls, to: &entries)
        error = added ? nil : String(localized: "Choose an audio file that isn’t listed yet.")
        return added
    }

    private func row(_ entry: UploadEntry) -> some View {
        HStack {
            VStack(alignment: .leading) {
                Text(entry.id.lastPathComponent).lineLimit(1).truncationMode(.middle)
                if case .failed(let reason) = entry.status {
                    Text(reason).foregroundStyle(.red).font(.caption).textSelection(.enabled)
                }
            }
            Spacer()
            Text(entry.size.formatted(.byteCount(style: .file))).foregroundStyle(.secondary)
            switch entry.status {
            case .sending: ProgressView().controlSize(.small)
            case .done: Image(systemName: "checkmark.circle.fill").foregroundStyle(.green).accessibilityLabel("Uploaded")
            case .waiting, .failed:
                if case .failed = entry.status {
                    Button("Retry") {
                        if let index = entries.firstIndex(where: { $0.id == entry.id }) {
                            entries[index] = UploadEntry(entry.id)
                        }
                    }
                } else {
                    Image(systemName: "clock").accessibilityLabel("Waiting")
                }
                Button("Remove", systemImage: "minus.circle") { entries.removeAll { $0.id == entry.id } }
                    .labelStyle(.iconOnly).accessibilityLabel("Remove \(entry.id.lastPathComponent)")
            }
        }
        .buttonStyle(.borderless)
    }

    private func upload(_ indices: [Int]) async {
        guard let api = daemon.api, !sending, !indices.isEmpty else { return }
        sending = true
        error = nil
        defer { sending = false }
        let id = source.id
        if destination == .new {
            do {
                let files = try indices.map { try UploadFile(entries[$0].id) }
                guard files.reduce(0, { $0 + $1.size }) <= UploadEntry.maxBytes else {
                    for index in indices { entries[index].status = .failed(String(localized: "The album is larger than 500 MB.")) }
                    return
                }
                for index in indices { entries[index].status = .sending }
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
                for index in indices { entries[index].status = .done }
            } catch {
                for index in indices { entries[index].status = .failed(Daemon.describe(error)) }
            }
        } else {
            for index in indices {
                entries[index].status = .sending
                do {
                    let file = try UploadFile(entries[index].id)
                    guard file.size <= UploadEntry.maxBytes else {
                        entries[index].status = .failed(String(localized: "Larger than 500 MB"))
                        continue
                    }
                    _ = try await api.uploadTrack(requestProducer: { [destination] writer in
                        try await writer.write(.with {
                            $0.sourceID = id
                            $0.filename = file.url.lastPathComponent
                            $0.totalBytes = file.size
                            if case .existing(let album) = destination { $0.album = album }
                        })
                        try await file.stream { data in try await writer.write(.with { $0.content = data }) }
                    })
                    entries[index].status = .done
                } catch { entries[index].status = .failed(Daemon.describe(error)) }
            }
        }
        let count = indices.count { entries[$0].status == .done }
        if count > 0 {
            daemon.raise(.init(level: .info, text: String(localized: "Uploaded \(counted(count, "song"))")))
            uploaded()
            if daemon.activeSource?.id == id { daemon.startJob(.librarySync) }
        }
        if entries.allSatisfy({ $0.status == .done }) { dismiss() }
    }
}

@MainActor @Observable
final class RipSession {
    static let shared = RipSession()
    var shown = false
    var folder = ""
    private(set) var keys: [String] = []
    private(set) var jobID: String?
    private(set) var starting = false
    private(set) var stopping = false
    private(set) var message: String?
    private(set) var failed = false
    var busy: Bool { starting || jobID != nil }

    func present(_ keys: [String]) {
        if !busy {
            self.keys = keys
            message = nil
            failed = false
            jobID = Daemon.shared.runningJobs.first { $0.kind == .audioRip }?.id
        }
        shown = true
    }

    func start() async {
        let path = folder.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !busy, !path.isEmpty, !keys.isEmpty, let api = Daemon.shared.api else { return }
        let keys = keys
        starting = true
        failed = false
        message = nil
        defer { starting = false }
        do {
            let job = try await api.ripAudio(.with { $0.keys = keys; $0.outputDir = path })
            if message == nil { jobID = job.jobID }
        } catch {
            failed = true
            message = Daemon.describe(error)
        }
    }

    func stop() async {
        guard let id = jobID, !stopping else { return }
        stopping = true
        if await Daemon.shared.perform({ try await $0.cancelJob(.with { $0.id = id }) }) == nil {
            stopping = false
        }
    }

    func disconnected() {
        guard busy else { return }
        jobID = nil
        message = String(localized: "Connection lost. Check Activity before trying again.")
        failed = true
        stopping = false
    }

    func finished(_ outcome: JobOutcome) {
        guard outcome.kind == .audioRip, outcome.id == jobID || starting else { return }
        jobID = nil
        message = stopping || outcome.stopped ? String(localized: "Cancelled") : outcome.message
        failed = !stopping && !outcome.stopped && !outcome.success
        stopping = false
    }
}

struct RipSheet: View {
    var body: some View {
        @Bindable var session = RipSession.shared
        VStack(alignment: .leading, spacing: 16) {
            Text("Save Audio").font(.title2.bold())
            HStack {
                TextField("Output folder", text: $session.folder)
                Button("Choose…") {
                    if let path = chooseFolders(multiple: false).first { session.folder = path }
                }
            }
            .disabled(session.busy)
            if let id = session.jobID, let job = Daemon.shared.jobs[id] {
                ProgressView(value: job.total > 0 ? Double(min(job.current, job.total)) : nil, total: Double(max(1, job.total))) {
                    Text(job.hasMessage ? job.message : job.phase)
                }
                .progressViewStyle(.linear)
            } else if session.busy {
                ProgressView("Preparing audio…").progressViewStyle(.linear)
            } else if let message = session.message {
                Label(message, systemImage: session.failed ? "exclamationmark.triangle" : "info.circle")
                    .foregroundStyle(session.failed ? Color.red : Color.secondary)
                    .textSelection(.enabled)
            }
            HStack {
                Spacer()
                if session.busy {
                    Button(session.stopping ? "Stopping…" : "Cancel") { Task { await session.stop() } }
                        .disabled(session.stopping || session.starting)
                    Button("Hide") { session.shown = false }.keyboardShortcut(.cancelAction)
                } else {
                    Button(session.message == nil ? "Cancel" : "Close") { session.shown = false }.keyboardShortcut(.cancelAction)
                    Button("Start") { Task { await session.start() } }
                        .disabled(session.folder.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        .keyboardShortcut(.defaultAction)
                }
            }
        }
        .padding(22).frame(width: 460)
    }
}
