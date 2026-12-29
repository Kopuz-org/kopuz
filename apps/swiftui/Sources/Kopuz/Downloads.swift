import AppKit
import KopuzProto
import SwiftUI

extension Daemon {
    /// Keep songs on this Mac through the source's own downloads.
    func download(_ keys: [String]) {
        guard !keys.isEmpty else { return }
        Task {
            if await perform({ try await $0.startDownloads(.with { $0.keys = keys }) }) != nil {
                raise(Notice(level: .info, text: String(localized: "Downloading \(counted(keys.count, "song"))")))
            }
        }
    }

    /// Save songs' audio as files in a folder the person picks.
    func ripAudio(_ keys: [String]) {
        guard !keys.isEmpty else { return }
        Task {
            guard let folder = await chooseFolders(multiple: false).first else { return }
            if await perform({ try await $0.ripAudio(.with {
                $0.keys = keys
                $0.outputDir = folder
            }) }) != nil {
                raise(Notice(level: .info, text: String(localized: "Exporting \(counted(keys.count, "song"))")))
            }
        }
    }
}

/// Downloads from a link or a search, the songs the source keeps offline, and what came before.
struct DownloadsPage: View {
    private var daemon: Daemon { .shared }
    @State private var url = ""
    @State private var format = ""
    @State private var formats: [Kopuz_V1_ChoiceOption] = []
    @State private var query = ""
    @State private var candidates: [Kopuz_V1_DownloadCandidate]?
    @State private var searching = false
    @State private var searchTask: Task<Void, Never>?
    @State private var startingLinks: Set<String> = []
    @State private var active: [Kopuz_V1_DownloadItemStatus] = []
    @State private var activeTracks: [String: Track] = [:]
    @State private var kept: [Track] = []
    @State private var history: [Kopuz_V1_DownloadHistoryEntry] = []
    @State private var loaded = false
    @State private var options = false
    @State private var clearing = false

    private var runningDownloadJobs: [Kopuz_V1_JobProgress] {
        daemon.runningJobs.filter {
            $0.kind == .urlDownload || $0.kind == .download || $0.kind == .audioRip
        }
    }

    /// A failed song stays in the list until the next download, so it alone is nothing to wait for.
    private var pending: Bool {
        active.contains { $0.state != .downloadItemFailed }
    }

    private var isEmpty: Bool {
        candidates == nil && runningDownloadJobs.isEmpty && active.isEmpty && kept.isEmpty && history.isEmpty
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                VStack(alignment: .leading, spacing: 14) {
                    PageHeader("Downloads")
                    fetch
                }
                if let candidates { results(candidates) }
                if !runningDownloadJobs.isEmpty || !active.isEmpty { activeList }
                if !kept.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        SectionHeader(title: "On This Mac")
                            .padding(.horizontal, 28)
                        TrackRows(tracks: kept) { Playback.shared.play(row: $0, of: kept, in: .songs("downloads")) }
                            .padding(.horizontal, 18)
                    }
                }
                if !history.isEmpty { historyList }
                if loaded && isEmpty {
                    ContentUnavailableView(
                        "No Downloads Yet",
                        systemImage: "arrow.down.circle",
                        description: Text("Paste a link or search above, or download songs from your library for offline listening.")
                    )
                    .frame(maxWidth: .infinity)
                    .padding(.top, 36)
                }
            }
            .padding(.bottom, 24)
        }
        .navigationTitle("Downloads")
        .toolbar {
            ToolbarItem {
                Button("Options", systemImage: "slider.horizontal.3") { options = true }
                    .help("Downloader options")
            }
        }
        .sheet(isPresented: $options) { DownloaderOptionsSheet() }
        .task(id: daemon.connected) { await loadFormats() }
        .task(id: "\(daemon.connected)-\(runningDownloadJobs.map { "\($0.id):\($0.phase)" }.joined(separator: ","))-\(daemon.generation(.tracks))") {
            await load()
        }
        .task(id: pending) {
            while !Task.isCancelled && pending {
                do { try await Task.sleep(for: .seconds(2)) } catch { return }
                guard !Task.isCancelled else { return }
                await load()
            }
        }
        .onDisappear { searchTask?.cancel() }
    }

    private var fetch: some View {
        let trimmedURL = url.trimmingCharacters(in: .whitespacesAndNewlines)
        let urlBusy = startingLinks.contains(trimmedURL)
        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                TextField("Link", text: $url, prompt: Text("Paste a link to a song, video or playlist"))
                    .textFieldStyle(.roundedBorder)
                    .autocorrectionDisabled()
                    .onSubmit { start(url) }
                if urlBusy { ProgressView().controlSize(.small) }
                Button {
                    start(url)
                } label: {
                    Text("Download")
                        .frame(minWidth: 72)
                }
                .buttonStyle(.borderedProminent)
                .disabled(!daemon.connected || trimmedURL.isEmpty || urlBusy)
            }
            HStack(spacing: 8) {
                TextField("Search", text: $query, prompt: Text("Or search for something to download"))
                    .textFieldStyle(.roundedBorder)
                    .onSubmit(search)
                if searching { ProgressView().controlSize(.small) }
                Button(action: search) {
                    Text("Search")
                        .frame(minWidth: 72)
                }
                .disabled(!daemon.connected || query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            if !formats.isEmpty {
                HStack(spacing: 8) {
                    Text("Format")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    Picker("Format", selection: $format) {
                        ForEach(formats, id: \.value) { option in
                            Text(option.hasUnavailable ? "\(option.label.string) (\(option.unavailable.string))" : option.label.string)
                                .tag(option.value)
                                .disabled(option.hasUnavailable)
                        }
                    }
                    .labelsHidden()
                    .fixedSize()
                    Spacer()
                }
            }
        }
        .padding(14)
        .contentCard(radius: 12)
        .padding(.horizontal, 28)
    }

    private func results(_ candidates: [Kopuz_V1_DownloadCandidate]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: "Results") {
                Button("Clear") { self.candidates = nil }
                    .buttonStyle(.link)
            }
            .padding(.horizontal, 28)
            if candidates.isEmpty {
                Text("No Results")
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 28)
            } else {
                LazyVStack(spacing: 0) {
                    ForEach(Array(candidates.enumerated()), id: \.offset) { offset, candidate in
                        let busy = startingLinks.contains(candidate.url)
                        HStack(spacing: 12) {
                            Artwork(
                                url: candidate.hasCoverURL ? URL(string: candidate.coverURL) : nil,
                                symbol: "music.note",
                                size: 36
                            )
                            .cover(36, radius: 5)
                            .accessibilityHidden(true)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(candidate.title).lineLimit(1)
                                let subtitle = [candidate.artist, candidate.album].filter { !$0.isEmpty }.joined(separator: " · ")
                                if !subtitle.isEmpty {
                                    Text(subtitle)
                                        .font(.callout)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                }
                            }
                            Spacer(minLength: 8)
                            if candidate.durationSecs > 0 {
                                Text(Duration.seconds(Int64(candidate.durationSecs)).clock)
                                    .font(.callout.monospacedDigit())
                                    .foregroundStyle(.secondary)
                            }
                            if busy {
                                ProgressView()
                                    .controlSize(.small)
                                    .frame(width: 28, height: 28)
                            } else {
                                Button { start(candidate.url) } label: {
                                    Image(systemName: "arrow.down.circle")
                                        .font(.title3)
                                        .foregroundStyle(.tint)
                                        .frame(width: 28, height: 28)
                                        .contentShape(.rect)
                                }
                                .buttonStyle(.borderless)
                                .accessibilityLabel("Download \(candidate.title)")
                                .help("Download \(candidate.title)")
                            }
                        }
                        .id("\(offset)-\(candidate.url)")
                        .padding(.vertical, 8)
                        .padding(.horizontal, 14)
                        if offset < candidates.count - 1 {
                            Divider().padding(.leading, 62)
                        }
                    }
                }
                .contentCard(radius: 12)
                .padding(.horizontal, 28)
            }
        }
    }

    private var activeList: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: "In Progress")
                .padding(.horizontal, 28)

            ForEach(runningDownloadJobs, id: \.id) { job in
                JobProgressView(job: job)
                    .padding(12)
                    .contentCard(radius: 10)
                    .padding(.horizontal, 28)
            }

            if !active.isEmpty {
                VStack(spacing: 0) {
                    ForEach(Array(active.enumerated()), id: \.element.key) { offset, item in
                        let track = activeTracks[item.key]
                        let statusText = switch item.state {
                        case .downloadItemDownloading: String(localized: "Downloading…")
                        case .downloadItemFailed: String(localized: "Download failed")
                        default: String(localized: "Queued")
                        }
                        let detail = [track?.artist ?? "", statusText].filter { !$0.isEmpty }.joined(separator: " · ")
                        HStack(spacing: 12) {
                            Group {
                                switch item.state {
                                case .downloadItemDownloading:
                                    ProgressView().controlSize(.small)
                                case .downloadItemFailed:
                                    Image(systemName: "exclamationmark.triangle.fill")
                                        .foregroundStyle(.orange)
                                        .accessibilityLabel("Failed")
                                default:
                                    Image(systemName: "clock")
                                        .foregroundStyle(.secondary)
                                        .accessibilityLabel("Queued")
                                }
                            }
                            .frame(width: 20, height: 20)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(track?.title ?? item.key).lineLimit(1)
                                Text(detail)
                                    .font(.callout)
                                    .foregroundStyle(item.state == .downloadItemFailed ? AnyShapeStyle(.orange) : AnyShapeStyle(.secondary))
                                    .lineLimit(1)
                            }
                            Spacer(minLength: 8)
                            if item.state == .downloadItemFailed {
                                Button("Retry") { daemon.download([item.key]) }
                                    .controlSize(.small)
                                    .disabled(!daemon.connected)
                            }
                        }
                        .padding(.vertical, 8)
                        .padding(.horizontal, 14)
                        if offset < active.count - 1 {
                            Divider().padding(.leading, 46)
                        }
                    }
                }
                .contentCard(radius: 10)
                .padding(.horizontal, 28)
            }
        }
    }

    private var historyList: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(title: "History") {
                Button("Clear History") { clearing = true }
                    .buttonStyle(.link)
                    .confirmationDialog("Clear the download history?", isPresented: $clearing) {
                        Button("Clear History", role: .destructive) {
                            Task {
                                _ = await daemon.perform { try await $0.clearDownloaderHistory(.init()) }
                                await load()
                            }
                        }
                    } message: { Text("The downloaded files stay.") }
            }
            .padding(.horizontal, 28)
            LazyVStack(spacing: 0) {
                ForEach(Array(history.enumerated()), id: \.offset) { offset, entry in
                    let retrying = startingLinks.contains(entry.url)
                    let detail = (entry.hasError && !entry.error.isEmpty) ? entry.error : formatLabel(for: entry.format)
                    HStack(alignment: .center, spacing: 12) {
                        Image(systemName: entry.state == .failed ? "xmark.circle.fill" : "checkmark.circle.fill")
                            .foregroundStyle(entry.state == .failed ? AnyShapeStyle(.red) : AnyShapeStyle(.green))
                            .frame(width: 20, height: 20)
                            .accessibilityLabel(entry.state == .failed ? "Failed" : "Completed")
                        VStack(alignment: .leading, spacing: 2) {
                            Text(entry.title.isEmpty ? entry.url : entry.title).lineLimit(1)
                            if !detail.isEmpty {
                                Text(detail)
                                    .font(.callout)
                                    .foregroundStyle(entry.state == .failed ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary))
                                    .lineLimit(2)
                            }
                        }
                        Spacer(minLength: 8)
                        if entry.state == .failed, !entry.url.isEmpty {
                            if retrying {
                                ProgressView().controlSize(.small)
                            } else {
                                Button("Retry") { start(entry.url, format: entry.format) }
                                    .controlSize(.small)
                                    .disabled(!daemon.connected)
                            }
                        }
                    }
                    .padding(.vertical, 8)
                    .padding(.horizontal, 14)
                    if offset < history.count - 1 {
                        Divider().padding(.leading, 46)
                    }
                }
            }
            .contentCard(radius: 12)
            .padding(.horizontal, 28)
        }
    }

    private func formatLabel(for raw: String) -> String {
        if let option = formats.first(where: { $0.value == raw }) {
            return option.label.string
        }
        switch raw.lowercased() {
        case "best_audio": return String(localized: "Best Audio")
        default: return raw.replacingOccurrences(of: "_", with: " ").uppercased()
        }
    }

    private func start(_ link: String, format: String? = nil) {
        let trimmed = link.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !startingLinks.contains(trimmed) else { return }
        let chosenFormat = format ?? self.format
        startingLinks.insert(trimmed)
        Task {
            defer { startingLinks.remove(trimmed) }
            if await daemon.perform({ try await $0.downloadUrl(.with {
                $0.url = trimmed
                $0.format = chosenFormat
            }) }) != nil {
                if trimmed == url.trimmingCharacters(in: .whitespacesAndNewlines) { url = "" }
                daemon.raise(Notice(level: .info, text: String(localized: "Download started")))
                await load()
            }
        }
    }

    private func search() {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        searchTask?.cancel()
        searching = true
        searchTask = Task {
            let answer = await daemon.perform { try await $0.searchDownloads(.with { $0.query = trimmed }) }
            guard !Task.isCancelled else { return }
            if let answer { candidates = answer.candidates }
            searching = false
        }
    }

    private func loadFormats() async {
        guard let api = daemon.api, let answer = try? await api.getDownloadFormats(.init()) else { return }
        formats = answer.formats
        if format.isEmpty || !formats.contains(where: { $0.value == format }) {
            format = (formats.first { !$0.hasUnavailable } ?? formats.first)?.value ?? ""
        }
    }

    /// An empty `active` stops the polling, so it is kept until the finished songs are read.
    private func load() async {
        guard let api = daemon.api else { return }
        async let statuses = try? api.getDownloadStatuses(.init())
        async let downloads = try? api.getDownloads(.init())
        async let past = try? api.getDownloaderHistory(.init())
        let (statusList, downloadList, historyList) = await (statuses, downloads, past)
        guard !Task.isCancelled else { return }

        let nextItems = statusList?.items ?? active
        let nextKeys = downloadList?.keys ?? kept.map(\.key)
        if let historyList {
            history = historyList.entries.reversed()
        }
        let wanted = nextKeys + nextItems.map(\.key)
        var found = downloadList != nil
        if !wanted.isEmpty {
            let answer = try? await api.getTracksByKeys(.with { $0.keys = wanted })
            guard !Task.isCancelled else { return }
            if let answer {
                let byKey = Dictionary(answer.items.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
                activeTracks = byKey
                if downloadList != nil {
                    kept = nextKeys.compactMap { byKey[$0] }
                }
            } else {
                found = false
            }
        } else if downloadList != nil {
            kept = []
            activeTracks = [:]
        }
        if statusList != nil, found || !nextItems.isEmpty {
            active = nextItems
        }
        loaded = true
    }
}

private struct DownloaderOptionsSheet: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    @State private var fields: [FieldSpec] = []
    @State private var answers = FormAnswers()
    @State private var loaded = false
    @State private var saving = false
    @State private var error: String?

    var body: some View {
        SheetScaffold(
            title: "Downloader Options",
            error: fields.isEmpty ? nil : error,
            busy: saving,
            width: 480,
            height: 440,
            minHeight: 340
        ) {
            if !loaded && error == nil {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if fields.isEmpty, let error {
                ContentUnavailableView {
                    Label("Couldn't Load Options", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(error)
                } actions: {
                    Button("Try Again") { Task { await load() } }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if fields.isEmpty {
                ContentUnavailableView("No Options", systemImage: "slider.horizontal.3")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                GroupedSettingsForm {
                    SchemaFields(fields: fields, answers: $answers)
                }
            }
        } actions: {
            if saving { ProgressView().controlSize(.small) }
            Button("Cancel", role: .cancel) { dismiss() }
                .keyboardShortcut(.cancelAction)
                .disabled(saving)
            Button("Save", action: save)
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .disabled(!loaded || saving || answers.changes(from: fields).isEmpty)
        }
        .task { await load() }
    }

    private func load() async {
        loaded = false
        error = nil
        guard let api = daemon.api else {
            error = fluent("daemon_unreachable")
            loaded = true
            return
        }
        do {
            fields = try await api.getDownloaderSettings(.init()).fields
            answers = FormAnswers(fields)
        } catch {
            self.error = Daemon.describe(error)
        }
        loaded = true
    }

    private func save() {
        saving = true
        error = nil
        let values = answers.changes(from: fields)
        Task {
            defer { saving = false }
            guard let api = daemon.api else {
                error = fluent("daemon_unreachable")
                return
            }
            do {
                _ = try await api.setDownloaderSettings(.with { $0.values = values })
                dismiss()
            } catch {
                self.error = Daemon.describe(error)
            }
        }
    }
}
