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
    var summary: String { fluent("mac_arg1_downloaded_arg2_failed", ["v1": "\(items.count - failed.count - pending)", "v2": "\(failed.count)"]) }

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
    private(set) var statusError: String?
    @ObservationIgnored private var request: Task<Void, Never>?
    @ObservationIgnored private var refreshAgain = false

    func clear() {
        request?.cancel()
        request = nil
        statusError = nil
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
                do {
                    let statuses = try await api.getDownloadStatuses(.init())
                    guard !Task.isCancelled else { return }
                    statusError = nil
                    batch.update(job: id, statuses: statuses.items)
                } catch {
                    guard !Task.isCancelled else { return }
                    statusError = Daemon.describe(error)
                }
            } while refreshAgain
            request = nil
        }
    }

    func finish(_ outcome: JobOutcome) -> Bool {
        request?.cancel()
        request = nil
        guard batch.job == outcome.id, !batch.items.isEmpty else { return false }
        statusError = nil
        batch.finish(id: outcome.id, success: outcome.success)
        guard !outcome.stopped, !outcome.automatic || !outcome.success else { return true }
        let message = outcome.success ? batch.summary : [batch.summary, outcome.message].joined(separator: "\n")
        Daemon.shared.raise(Notice(level: outcome.success ? .info : .error, text: message, job: .download,
                                  actionLabel: fluent("view")) { Shell.shared.select(.downloads) })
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
                raise(Notice(level: .info, text: fluent("mac_downloading_arg1", ["v1": counted(keys.count, .song)])))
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
    var title: String = fluent("downloader_download")

    var body: some View {
        let busy = !Downloads.shared.batch.inFlight.isDisjoint(with: keys)
        Button { Daemon.shared.download(keys) } label: {
            if busy {
                Label { Text(fluent("mac_downloading") + "…") } icon: { ProgressView().controlSize(.small) }
            } else { Label(title, systemImage: "arrow.down.circle") }
        }
        .disabled(busy || keys.isEmpty)
    }
}

private struct DownloadStatusError: View {
    var body: some View {
        let downloads = Downloads.shared
        if let message = downloads.statusError, let job = downloads.batch.job {
            LabeledContent {
                Button(fluent("retry")) { downloads.refresh(id: job) }
            } label: {
                Label(message, systemImage: "exclamationmark.triangle")
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            }
        }
    }
}

struct DownloadQueue: View {
    let showAll: () -> Void
    @State private var tracks: [String: Track] = [:]
    private var batch: DownloadBatch { Downloads.shared.batch }

    var body: some View {
        ToolbarPopover(title: fluent("downloader")) {
            Button(fluent("menu_show_all"), action: showAll)
        } rows: {
            DownloadStatusError()
            if batch.items.isEmpty, Downloads.shared.statusError == nil {
                PopoverEmpty(title: fluent("mac_no_active_downloads"), symbol: "arrow.down.circle")
            } else {
                ForEach(batch.items.prefix(20)) { item in
                    DownloadRow(item: item, track: tracks[item.id])
                }
                if batch.items.count > 20 {
                    Button(fluent("mac_show_all_downloads"), action: showAll)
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
                        PageHeader(fluent("downloader"))
                        Text(fluent("mac_save_music_from_a_link_or"))
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 28)
                    }
                }
                DownloadStatusError().padding(.horizontal, 28)
                if let activeJob { JobProgressView(job: activeJob).padding(.horizontal, 28) }
                if !batch.items.isEmpty { activeList }
                else if loaded, activeJob == nil, kept.isEmpty, history.isEmpty {
                    ContentUnavailableView {
                        Label(fluent("mac_no_downloads"), systemImage: "arrow.down.circle")
                    } description: {
                        Text(fluent("mac_add_a_link_or_download_songs_from_your_library"))
                    } actions: {
                        Button(fluent("mac_add_url")) { addingURL = true }
                    }
                    .frame(maxWidth: .infinity)
                }
                if !kept.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionHeading(title: fluent("mac_on_this_mac"))
                            .padding(.horizontal, 28)
                        TrackRows(tracks: kept) { Playback.shared.play(row: $0, of: kept, in: .songs("downloads")) }
                            .padding(.horizontal, 18)
                    }
                }
                if !history.isEmpty { historyList }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle(fluent("downloader"))
        .toolbar {
            if !Shell.shared.fullPlayer {
                ToolbarItemGroup {
                    Button(fluent("mac_add_url"), systemImage: "plus") { addingURL = true }
                        .help(fluent("mac_add_url"))
                    if let job = activeJob {
                        Button(fluent("stop"), systemImage: "stop.circle") { daemon.cancelJob(job.id) }
                            .disabled(daemon.stoppingJobs.contains(job.id))
                    } else if !batch.items.isEmpty {
                        Button(fluent("clear"), systemImage: "xmark.circle") { Downloads.shared.clear() }.help(fluent("mac_clear_queue"))
                    }
                    Button(fluent("downloader_options"), systemImage: "slider.horizontal.3") { options = true }
                        .help(fluent("mac_downloader_options"))
                }
            }
        }
        .sheet(isPresented: $options) { ServiceOptionsSheet(kind: .downloader) }
        .sheet(isPresented: $addingURL) {
            VStack(alignment: .leading, spacing: 16) {
                Text(fluent("mac_download_from_url")).font(.title2.bold())
                fetch
                if let failure {
                    Label(failure, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.red).textSelection(.enabled)
                }
                if let candidates {
                    PopoverContent { results(candidates) }
                }
                HStack {
                    Spacer()
                    Button(fluent("cancel"), role: .cancel) { addingURL = false }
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
                    TextField(fluent("mac_link"), text: $url, prompt: Text(fluent("mac_paste_a_link_to_a_song_video_or_playlist")))
                        .textFieldStyle(.roundedBorder)
                        .focused($linkFocused)
                        .onSubmit { start(url) }
                    if !formats.isEmpty {
                        Picker(fluent("library_column_format"), selection: $format) {
                            ForEach(formats, id: \.value) { option in
                                Text(option.label.string).tag(option.value)
                            }
                        }
                        .labelsHidden()
                        .fixedSize()
                    }
                    Button(fluent("downloader_download")) { start(url) }
                        .disabled(starting || url.trimmingCharacters(in: .whitespaces).isEmpty)
                }
                HStack {
                    TextField(fluent("search"), text: $query, prompt: Text(fluent("mac_or_search_for_something_to_download")))
                        .textFieldStyle(.roundedBorder)
                        .onSubmit(search)
                    if searching { ProgressView().controlSize(.small) }
                    Button(fluent("search"), action: search)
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
                SectionHeading(title: fluent("mac_results"))
                Spacer()
                Button(fluent("clear")) { self.candidates = nil }
                    .buttonStyle(.link)
            }
            .padding(.horizontal, 28)
            if candidates.isEmpty {
                Text(fluent("mac_no_results")).foregroundStyle(.secondary).padding(.horizontal, 28)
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
                        Image(systemName: "checkmark.circle.fill").foregroundStyle(.green).accessibilityLabel(fluent("mac_added"))
                    } else {
                        Button(fluent("downloader_download"), systemImage: "arrow.down.circle") { start(candidate.url) }
                            .labelStyle(.iconOnly).buttonStyle(.borderless).help(fluent("downloader_download")).disabled(starting)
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
                SectionHeading(title: fluent("shortcuts_queue"))
                Spacer()
                if activeJob == nil {
                    Text(batch.summary).foregroundStyle(.secondary)
                    if !batch.failed.isEmpty {
                        Button(Strings.label("retry_failed", "Retry Failed")) { daemon.download(batch.failed) }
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
                SectionHeading(title: fluent("catalog_page_history"))
                Spacer()
                Button(Strings.label("downloader_clear_history", "Clear History")) {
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
                        Button(fluent("retry")) { start(entry.url, format: entry.format) }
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
                daemon.raise(Notice(level: .info, text: fluent("mac_download_started")))
            } catch {
                if addingURL { failure = Daemon.describe(error) }
                else { daemon.raise(.failure(error)) }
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
    @State private var attempt = 0
    @State private var loading = true

    var body: some View {
        VStack(spacing: 0) {
            GroupedSettingsForm {
                if loading {
                    ProgressView().frame(maxWidth: .infinity)
                } else if let error {
                    LabeledContent {
                        Button(fluent("retry")) { attempt += 1 }
                    } label: {
                        Text(error).textSelection(.enabled)
                    }
                } else {
                    SavedSchemaFields(fields: fields, save: save)
                }
            }
            .frame(minHeight: 320)
            HStack {
                Spacer()
                Button(fluent("done_editing")) { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
            .padding(16)
        }
        .frame(width: 480)
        .task(id: attempt) {
            loading = true
            error = nil
            defer { if !Task.isCancelled { loading = false } }
            guard let api = daemon.api else { error = fluent("mac_service_unreachable"); return }
            do {
                switch kind {
                case .artwork: fields = try await api.getArtworkSettings(.init()).fields
                case .downloader: fields = try await api.getDownloaderSettings(.init()).fields
                }
            } catch { self.error = Daemon.describe(error) }
        }
    }

    private func save(_ change: Kopuz_V1_FieldValue) async throws -> [FieldSpec] {
        guard let api = daemon.api else { throw URLError(.notConnectedToInternet) }
        switch kind {
        case .artwork: fields = try await api.setArtworkSettings(.with { $0.values = [change] }).fields
        case .downloader: fields = try await api.setDownloaderSettings(.with { $0.values = [change] }).fields
        }
        return fields
    }
}
