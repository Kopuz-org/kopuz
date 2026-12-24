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
        guard !keys.isEmpty, let folder = chooseFolders(multiple: false).first else { return }
        Task {
            _ = await perform { try await $0.ripAudio(.with {
                $0.keys = keys
                $0.outputDir = folder
            }) }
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
    @State private var active: [Kopuz_V1_DownloadItemStatus] = []
    @State private var activeTracks: [String: Track] = [:]
    @State private var kept: [Track] = []
    @State private var history: [Kopuz_V1_DownloadHistoryEntry] = []
    @State private var options = false
    @State private var clearing = false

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
                    fetch
                }
                if let candidates { results(candidates) }
                if !active.isEmpty { activeList }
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
            ToolbarItem {
                Button("Options", systemImage: "slider.horizontal.3") { options = true }
                    .help("Downloader options")
            }
        }
        .sheet(isPresented: $options) { DownloaderOptionsSheet() }
        .task(id: daemon.connected) { await loadFormats() }
        .task(id: "\(daemon.jobs.values.map { "\($0.id):\($0.phase)" }.sorted().joined(separator: ","))-\(daemon.generation(.tracks))") {
            await load()
        }
        .task(id: pending) {
            while !Task.isCancelled && pending {
                try? await Task.sleep(for: .seconds(2))
                guard !Task.isCancelled else { return }
                await load()
            }
        }
        .onDisappear { searchTask?.cancel() }
    }

    /// A failed song stays in the list until the next download, so it alone is nothing to wait for.
    private var pending: Bool { active.contains { $0.state != .downloadItemFailed } }

    private var fetch: some View {
        Group {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    TextField("Link", text: $url, prompt: Text("Paste a link to a song, video or playlist"))
                        .textFieldStyle(.roundedBorder)
                        .onSubmit { start(url) }
                    if !formats.isEmpty {
                        Picker("Format", selection: $format) {
                            ForEach(formats, id: \.value) { option in
                                Text(option.hasUnavailable ? "\(option.label.string) (\(option.unavailable.string))" : option.label.string)
                                    .tag(option.value)
                                    .disabled(option.hasUnavailable)
                            }
                        }
                        .labelsHidden()
                        .fixedSize()
                    }
                    Button("Download") { start(url) }
                        .disabled(url.trimmingCharacters(in: .whitespaces).isEmpty)
                }
                HStack {
                    TextField("Search", text: $query, prompt: Text("Or search for something to download"))
                        .textFieldStyle(.roundedBorder)
                        .onSubmit(search)
                    if searching { ProgressView().controlSize(.small) }
                    Button("Search", action: search)
                        .disabled(query.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
            .padding(14)
        }
        .glassPanel(radius: 14)
        .padding(.horizontal, 28)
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
            ForEach(Array(candidates.enumerated()), id: \.offset) { _, candidate in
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
                        let subtitle = [candidate.artist, candidate.album].filter { !$0.isEmpty }.joined(separator: " · ")
                        if !subtitle.isEmpty {
                            Text(subtitle)
                                .font(.callout)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                    Spacer()
                    if candidate.durationSecs > 0 {
                        Text(Duration.seconds(Int64(candidate.durationSecs)).clock)
                            .font(.callout.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                    Button { start(candidate.url) } label: {
                        Image(systemName: "arrow.down.circle")
                            .font(.title3)
                            .frame(width: 28, height: 28)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Download")
                    .help("Download")
                }
                .padding(.vertical, 6)
                .padding(.horizontal, 28)
            }
        }
    }

    private var activeList: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeading(title: "In Progress")
                .padding(.horizontal, 28)
            ForEach(active, id: \.key) { item in
                HStack(spacing: 12) {
                    switch item.state {
                    case .downloadItemDownloading: ProgressView().controlSize(.small)
                    case .downloadItemFailed: Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                    default: Image(systemName: "clock").foregroundStyle(.secondary)
                    }
                    let track = activeTracks[item.key]
                    VStack(alignment: .leading, spacing: 2) {
                        Text(track?.title ?? item.key).lineLimit(1)
                        if let track {
                            Text(track.artist).font(.callout).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                }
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
        guard !link.isEmpty else { return }
        let format = format ?? self.format
        Task {
            if await daemon.perform({ try await $0.downloadUrl(.with {
                $0.url = link
                $0.format = format
            }) }) != nil {
                if link == url { url = "" }
                daemon.raise(Notice(level: .info, text: String(localized: "Download started")))
                await load()
            }
        }
    }

    private func search() {
        let query = query.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return }
        searchTask?.cancel()
        searching = true
        searchTask = Task {
            let answer = await daemon.perform { try await $0.searchDownloads(.with { $0.query = query }) }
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

    private func load() async {
        guard let api = daemon.api else { return }
        async let statuses = api.getDownloadStatuses(.init())
        async let downloads = api.getDownloads(.init())
        async let past = api.getDownloaderHistory(.init())
        // A read that failed or was overtaken keeps what is shown: an empty page would read as lost downloads.
        guard let (items, keys, entries) = try? await (statuses.items, downloads.keys, past.entries) else { return }
        let wanted = keys + items.map(\.key)
        var found: [Track] = []
        if !wanted.isEmpty {
            guard let answer = try? await api.getTracksByKeys(.with { $0.keys = wanted }) else { return }
            found = answer.items
        }
        guard !Task.isCancelled else { return }
        active = items
        history = entries.reversed()
        let byKey = Dictionary(found.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
        activeTracks = byKey
        kept = keys.compactMap { byKey[$0] }
    }
}

private struct DownloaderOptionsSheet: View {
    @State private var error: String?
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    @State private var fields: [FieldSpec] = []
    @State private var answers = FormAnswers()
    @State private var loaded = false
    @State private var saving = false

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Downloader Options").font(.headline)
                Spacer()
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 14)
            Divider()
            Group {
                if !loaded && error == nil {
                    ProgressView()
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if fields.isEmpty && error == nil {
                    ContentUnavailableView("No Options", systemImage: "slider.horizontal.3")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    GroupedSettingsForm {
                        if let error {
                            Label(error, systemImage: "exclamationmark.triangle.fill")
                                .foregroundStyle(.red)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        SchemaFields(fields: fields, answers: $answers)
                            .disabled(saving)
                    }
                }
            }
            .frame(minHeight: 320, idealHeight: 420, maxHeight: 560)
            Divider()
            HStack {
                if saving { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                    .disabled(saving)
                Button("Save", action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!loaded || saving || answers.changes(from: fields).isEmpty)
            }
            .padding(16)
        }
        .frame(width: 480)
        .interactiveDismissDisabled(saving)
        .task {
            guard let api = daemon.api else {
                error = fluent("daemon_unreachable")
                loaded = true
                return
            }
            do {
                fields = try await api.getDownloaderSettings(.init()).fields
                answers = FormAnswers(fields)
            } catch { self.error = Daemon.describe(error) }
            loaded = true
        }
    }

    private func save() {
        saving = true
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
            } catch { self.error = Daemon.describe(error) }
        }
    }
}
