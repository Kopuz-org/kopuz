import AppKit
import KopuzProto
import SwiftUI

struct DownloadBatch {
    enum State { case queued, downloading, failed, done }

    struct Item: Identifiable {
        let id: String
        var state: State
    }

    private(set) var job: String?
    private(set) var items: [Item] = []
    private(set) var inFlight = Set<String>()
    var pending: Int { inFlight.count }
    private(set) var failed: [String] = []
    var summary: String { String(localized: "\(items.count - failed.count - pending) downloaded, \(failed.count) failed") }

    mutating func update(job id: String, statuses: [Kopuz_V1_DownloadItemStatus]) {
        if job != id {
            self = DownloadBatch()
            job = id
        }
        var seen = Set<String>()
        var states: [String: State] = [:]
        for status in statuses {
            switch status.state {
            case .downloadItemDownloading: states[status.key] = .downloading
            case .downloadItemFailed: states[status.key] = .failed
            default: states[status.key] = .queued
            }
        }
        for index in items.indices {
            let item = items[index]
            seen.insert(item.id)
            items[index].state = states[item.id] ?? (item.state == .failed ? .failed : .done)
        }
        for status in statuses where seen.insert(status.key).inserted {
            items.append(Item(id: status.key, state: states[status.key] ?? .queued))
        }
        recount()
    }

    mutating func finish(id: String, success: Bool) {
        guard id == job else { return }
        job = nil
        for index in items.indices where items[index].state == .queued || items[index].state == .downloading {
            items[index].state = success ? .done : .failed
        }
        recount()
    }

    private mutating func recount() {
        inFlight = Set(items.compactMap { $0.state == .queued || $0.state == .downloading ? $0.id : nil })
        failed = items.compactMap { $0.state == .failed ? $0.id : nil }
    }
}

@MainActor @Observable
final class Downloads {
    static let shared = Downloads()
    private(set) var batch = DownloadBatch()
    @ObservationIgnored private var request: Task<Void, Never>?
    @ObservationIgnored private var refreshAgain = false

    func clear() {
        request?.cancel()
        request = nil
        batch = DownloadBatch()
    }

    func started(id: String, keys: [String]) {
        guard (batch.job != id || batch.items.isEmpty), Daemon.shared.finishedJobs.allSatisfy({ $0.id != id }) else { return }
        let queued = keys.map { key in Kopuz_V1_DownloadItemStatus.with { $0.key = key } }
        batch.update(job: id, statuses: queued)
    }

    func refresh(id: String) {
        guard let api = Daemon.shared.api else { return }
        if batch.job != id { clear(); batch.update(job: id, statuses: []) }
        if request != nil { refreshAgain = true; return }
        request = Task {
            repeat {
                refreshAgain = false
                let statuses = try? await api.getDownloadStatuses(.init())
                guard !Task.isCancelled else { return }
                if let statuses { batch.update(job: id, statuses: statuses.items) }
            } while refreshAgain
            request = nil
        }
    }

    func finish(_ outcome: JobOutcome) -> Bool {
        request?.cancel()
        request = nil
        guard batch.job == outcome.id, !batch.items.isEmpty else { return false }
        batch.finish(id: outcome.id, success: outcome.success)
        guard !outcome.stopped, !outcome.automatic || !outcome.success else { return true }
        let message = outcome.success ? batch.summary : "\(batch.summary). \(outcome.message)"
        Daemon.shared.raise(Notice(level: outcome.success ? .info : .error, text: message, job: .download,
                                  actionLabel: String(localized: "View")) { Shell.shared.select(.downloads) })
        return true
    }
}

extension Daemon {
    /// Keep songs on this Mac through the source's own downloads.
    func download(_ keys: [String]) {
        let keys = keys.filter { !Downloads.shared.batch.inFlight.contains($0) }
        guard !keys.isEmpty else { return }
        Task {
            if let result = await perform({ try await $0.startDownloads(.with { $0.keys = keys }) }) {
                Downloads.shared.started(id: result.jobID, keys: keys)
                raise(Notice(level: .info, text: String(localized: "Downloading \(counted(keys.count, "song"))")))
            }
        }
    }

    /// Save songs' audio as files in a folder the person picks.
    func ripAudio(_ keys: [String]) {
        guard !keys.isEmpty else { return }
        RipSession.shared.present(keys)
    }
}

struct DownloadButton: View {
    let keys: [String]
    var title: LocalizedStringKey = "Download"

    var body: some View {
        let busy = !Downloads.shared.batch.inFlight.isDisjoint(with: keys)
        Button { Daemon.shared.download(keys) } label: {
            if busy {
                Label { Text("Downloading…") } icon: { ProgressView().controlSize(.small) }
            } else { Label(title, systemImage: "arrow.down.circle") }
        }
        .disabled(busy || keys.isEmpty)
    }
}

struct DownloadQueue: View {
    let showAll: () -> Void
    @State private var tracks: [String: Track] = [:]
    private var batch: DownloadBatch { Downloads.shared.batch }

    var body: some View {
        ToolbarPopover(title: "Downloads") {
            Button("Show All", action: showAll)
        } rows: {
            if batch.items.isEmpty {
                PopoverEmpty(title: "No Active Downloads", symbol: "arrow.down.circle")
            } else {
                ForEach(batch.items.prefix(20)) { item in
                    DownloadRow(item: item, track: tracks[item.id])
                }
                if batch.items.count > 20 {
                    Button("Show All Downloads", action: showAll)
                }
            }
        }
        .task(id: batch.items.prefix(20).map(\.id)) {
            let keys = batch.items.prefix(20).map(\.id)
            guard !keys.isEmpty, let api = Daemon.shared.api,
                  let response = try? await api.getTracksByKeys(.with { $0.keys = keys }),
                  !Task.isCancelled else { return }
            tracks = Dictionary(response.items.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        }
    }
}

private struct DownloadRow: View {
    let item: DownloadBatch.Item
    let track: Track?

    var body: some View {
        HStack(spacing: 12) {
            switch item.state {
            case .downloading: ProgressView().controlSize(.small)
            case .done: Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
            case .failed: Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
            default: Image(systemName: "clock").foregroundStyle(.secondary)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(track?.title ?? item.id).lineLimit(1)
                if let track {
                    Text(track.artist).font(.callout).lineLimit(1)
                }
            }
        }
    }
}

/// Downloads from a link or a search, the songs the source keeps offline, and what came before.
struct DownloadsPage: View {
    private var daemon: Daemon { .shared }
    @FocusState private var linkFocused: Bool
    @State private var addingURL = false
    @State private var failure: String?
    @State private var starting = false
    @State private var requested: Set<String> = []
    @State private var url = ""
    @State private var format = ""
    @State private var formats: [Kopuz_V1_ChoiceOption] = []
    @State private var query = ""
    @State private var candidates: [Kopuz_V1_DownloadCandidate]?
    @State private var searching = false
    private var batch: DownloadBatch { Downloads.shared.batch }
    private var activeJob: Kopuz_V1_JobProgress? {
        daemon.runningJobs.first { $0.kind == .download || $0.kind == .urlDownload }
    }
    @State private var loaded = false
    @State private var activeTracks: [String: Track] = [:]
    @State private var kept: [Track] = []
    @State private var history: [Kopuz_V1_DownloadHistoryEntry] = []
    @State private var options = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 34) {
                VStack(alignment: .leading, spacing: 14) {
                    VStack(alignment: .leading, spacing: 2) {
                        PageHeader("Downloads")
                        Text("Save music from a link or a search, and keep your source's songs on this Mac.")
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 28)
                    }
                }
                if let activeJob { JobProgressView(job: activeJob).padding(.horizontal, 28) }
                if !batch.items.isEmpty { activeList }
                else if loaded, activeJob == nil, kept.isEmpty, history.isEmpty {
                    ContentUnavailableView {
                        Label("No Downloads", systemImage: "arrow.down.circle")
                    } description: {
                        Text("Add a link or download songs from your library.")
                    } actions: {
                        Button("Add URL") { addingURL = true }
                    }
                    .frame(maxWidth: .infinity)
                }
                if !kept.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionHeading(title: "On This Mac")
                            .padding(.horizontal, 28)
                        TrackRows(tracks: kept) { Playback.shared.play(row: $0, of: kept, in: .songs("downloads")) }
                            .padding(.horizontal, 18)
                    }
                }
                if !history.isEmpty { historyList }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle("Downloads")
        .toolbar {
            if !Shell.shared.fullPlayer {
                ToolbarItemGroup {
                    Button("Add URL", systemImage: "plus") { addingURL = true }
                        .help("Add URL")
                    if let job = activeJob {
                        Button("Stop", systemImage: "stop.circle") { daemon.cancelJob(job.id) }
                            .disabled(daemon.stoppingJobs.contains(job.id))
                    } else if !batch.items.isEmpty {
                        Button("Clear", systemImage: "xmark.circle") { Downloads.shared.clear() }.help("Clear Queue")
                    }
                    Button("Options", systemImage: "slider.horizontal.3") { options = true }
                        .help("Downloader options")
                }
            }
        }
        .sheet(isPresented: $options) { ServiceOptionsSheet(kind: .downloader) }
        .sheet(isPresented: $addingURL) {
            VStack(alignment: .leading, spacing: 16) {
                Text("Download from URL").font(.title2.bold())
                fetch
                if let failure {
                    Label(failure, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red).textSelection(.enabled)
                }
                if let candidates { ScrollView { results(candidates) }.frame(height: 240) }
                HStack {
                    Spacer()
                    Button("Cancel", role: .cancel) { addingURL = false }
                        .keyboardShortcut(.cancelAction)
                }
            }
            .padding(22).frame(width: 580)
            .onAppear { linkFocused = true }
            .onChange(of: url) { failure = nil }
            .onChange(of: query) { failure = nil }
        }
        .task(id: Shell.shared.focusDownloadURL) {
            if Shell.shared.focusDownloadURL {
                addingURL = true
                Shell.shared.focusDownloadURL = false
            }
        }
        .task(id: daemon.connected) { await loadFormats() }
        .task(id: "\(daemon.jobs.count)-\(daemon.generation(.tracks))-\(batch.items.count)") { await load() }
    }

    private var fetch: some View {
        Group {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    TextField("Link", text: $url, prompt: Text("Paste a link to a song, video or playlist"))
                        .textFieldStyle(.roundedBorder)
                        .focused($linkFocused)
                        .onSubmit { start(url) }
                    if !formats.isEmpty {
                        Picker("Format", selection: $format) {
                            ForEach(formats, id: \.value) { option in
                                Text(option.label.string).tag(option.value)
                            }
                        }
                        .labelsHidden()
                        .fixedSize()
                    }
                    Button("Download") { start(url) }
                        .disabled(starting || url.trimmingCharacters(in: .whitespaces).isEmpty)
                }
                HStack {
                    TextField("Search", text: $query, prompt: Text("Or search for something to download"))
                        .textFieldStyle(.roundedBorder)
                        .onSubmit(search)
                    if searching { ProgressView().controlSize(.small) }
                    Button("Search", action: search)
                        .disabled(searching || query.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
            .padding(14)
        }
        .glassPanel(radius: 14)
    }

    private func results(_ candidates: [Kopuz_V1_DownloadCandidate]) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline) {
                SectionHeading(title: "Results")
                Spacer()
                Button("Clear") { self.candidates = nil }
                    .buttonStyle(.link)
            }
            .padding(.horizontal, 28)
            if candidates.isEmpty {
                Text("No Results").foregroundStyle(.secondary).padding(.horizontal, 28)
            }
            ForEach(candidates, id: \.url) { candidate in
                HStack(spacing: 12) {
                    AsyncImage(url: candidate.hasCoverURL ? URL(string: candidate.coverURL) : nil) { image in
                        image.resizable().scaledToFill()
                    } placeholder: {
                        Image(systemName: "music.note").foregroundStyle(.secondary)
                    }
                    .frame(width: 36, height: 36)
                    .background(.quaternary)
                    .clipShape(.rect(cornerRadius: 5, style: .continuous))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(candidate.title).lineLimit(1)
                        Text([candidate.artist, candidate.album].filter { !$0.isEmpty }.joined(separator: " · "))
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    Spacer()
                    if candidate.durationSecs > 0 {
                        Text(Duration.seconds(Int64(candidate.durationSecs)).clock)
                            .font(.callout.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                    if requested.contains(candidate.url) {
                        Image(systemName: "checkmark.circle.fill").foregroundStyle(.green).accessibilityLabel("Added")
                    } else {
                        Button("Download", systemImage: "arrow.down.circle") { start(candidate.url) }
                            .labelStyle(.iconOnly).buttonStyle(.borderless).help("Download").disabled(starting)
                    }
                }
                .padding(.vertical, 6)
                .padding(.horizontal, 28)
            }
        }
    }

    private var activeList: some View {
        LazyVStack(alignment: .leading, spacing: 10) {
            HStack {
                SectionHeading(title: "Queue")
                Spacer()
                if activeJob == nil {
                    Text(batch.summary).foregroundStyle(.secondary)
                    if !batch.failed.isEmpty {
                        Button("Retry Failed") { daemon.download(batch.failed) }
                    }
                }
            }
            .padding(.horizontal, 28)
            ForEach(batch.items) { item in
                DownloadRow(item: item, track: activeTracks[item.id])
                .padding(.vertical, 6)
                .padding(.horizontal, 28)
            }
        }
    }

    private var historyList: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                SectionHeading(title: "History")
                Spacer()
                Button("Clear History") {
                    Task {
                        _ = await daemon.perform { try await $0.clearDownloaderHistory(.init()) }
                        await load()
                    }
                }
                .buttonStyle(.link)
            }
            .padding(.horizontal, 28)
            ForEach(Array(history.enumerated()), id: \.offset) { _, entry in
                HStack(alignment: .firstTextBaseline, spacing: 12) {
                    Image(systemName: entry.state == .failed ? "xmark.circle.fill" : "checkmark.circle.fill")
                        .foregroundStyle(entry.state == .failed ? AnyShapeStyle(.red) : AnyShapeStyle(.green))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(entry.title.isEmpty ? entry.url : entry.title).lineLimit(1)
                        Text(entry.hasError ? entry.error : entry.format.uppercased())
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    }
                    Spacer()
                    if entry.state == .failed {
                        Button("Retry") { start(entry.url, format: entry.format) }
                            .buttonStyle(.borderless)
                    }
                }
                .padding(.vertical, 6)
                .padding(.horizontal, 28)
            }
        }
    }

    private func start(_ link: String, format: String? = nil) {
        let link = link.trimmingCharacters(in: .whitespaces)
        guard !link.isEmpty, !starting, let api = daemon.api else { return }
        let format = format ?? self.format
        starting = true
        failure = nil
        Task {
            defer { starting = false }
            do {
                _ = try await api.downloadUrl(.with { $0.url = link; $0.format = format })
                requested.insert(link)
                if link == url.trimmingCharacters(in: .whitespaces) { url = ""; addingURL = false }
                daemon.raise(Notice(level: .info, text: String(localized: "Download started")))
            } catch {
                if addingURL { failure = Daemon.describe(error) }
                else { daemon.raise(Notice(level: .error, text: Daemon.describe(error))) }
            }
        }
    }

    private func search() {
        let query = query.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty, !searching, let api = daemon.api else { return }
        searching = true
        failure = nil
        candidates = nil
        Task {
            defer { searching = false }
            do { candidates = try await api.searchDownloads(.with { $0.query = query }).candidates }
            catch { failure = Daemon.describe(error) }
        }
    }

    private func loadFormats() async {
        guard let api = daemon.api, let answer = try? await api.getDownloadFormats(.init()) else { return }
        formats = answer.formats
        if format.isEmpty || !formats.contains(where: { $0.value == format }) {
            format = formats.first?.value ?? ""
        }
    }

    private func load() async {
        guard let api = daemon.api else { return }
        async let downloads = api.getDownloads(.init())
        async let past = api.getDownloaderHistory(.init())
        let entries = (try? await past.entries) ?? []
        let keys = (try? await downloads.keys) ?? []
        let wanted = Array(Set(keys + batch.items.map(\.id)))
        let found = wanted.isEmpty ? [] : ((try? await api.getTracksByKeys(.with { $0.keys = wanted }))?.items ?? [])
        let byKey = Dictionary(found.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        guard !Task.isCancelled else { return }
        history = entries.reversed()
        loaded = true
        activeTracks = byKey
        kept = keys.compactMap { byKey[$0] }
    }
}

struct ServiceOptionsSheet: View {
    enum Kind { case downloader, artwork }
    let kind: Kind
    @State private var error: String?
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    @State private var fields: [FieldSpec] = []
    @State private var answers = FormAnswers()
    @State private var saving = false

    var body: some View {
        VStack(spacing: 0) {
            GroupedSettingsForm {
                if let error { Text(error).foregroundStyle(.red) }
                SchemaFields(fields: fields, answers: $answers)
            }
            .frame(minHeight: 320)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Save", action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(saving || answers == FormAnswers(fields))
            }
            .padding(16)
        }
        .frame(width: 480)
        .task {
            guard let api = daemon.api else { return }
            do {
                switch kind {
                case .artwork: fields = try await api.getArtworkSettings(.init()).fields
                case .downloader: fields = try await api.getDownloaderSettings(.init()).fields
                }
                answers = FormAnswers(fields)
            } catch { self.error = Daemon.describe(error) }
        }
    }

    private func save() {
        saving = true
        let values = answers.fieldValues(fields, secrets: false) + answers.fieldValues(fields, secrets: true)
        Task {
            defer { saving = false }
            guard let api = daemon.api else { return }
            do {
                switch kind {
                case .artwork: _ = try await api.setArtworkSettings(.with { $0.values = values })
                case .downloader: _ = try await api.setDownloaderSettings(.with { $0.values = values })
                }
                dismiss()
            } catch { self.error = Daemon.describe(error) }
        }
    }
}
