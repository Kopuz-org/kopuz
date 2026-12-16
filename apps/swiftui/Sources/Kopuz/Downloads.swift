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
    @FocusState private var linkFocused: Bool
    @State private var url = ""
    @State private var format = ""
    @State private var formats: [Kopuz_V1_ChoiceOption] = []
    @State private var query = ""
    @State private var candidates: [Kopuz_V1_DownloadCandidate]?
    @State private var searching = false
    @State private var active: [Kopuz_V1_DownloadItemStatus] = []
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
        .sheet(isPresented: $options) { ServiceOptionsSheet(kind: .downloader) }
        .task(id: daemon.connected) { await loadFormats() }
        .task(id: "\(daemon.jobs.count)-\(daemon.generation(.tracks))") { await load() }
    }

    private var fetch: some View {
        Group {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    TextField("Link", text: $url, prompt: Text("Paste a link to a song, video or playlist"))
                        .textFieldStyle(.roundedBorder)
                        .focused($linkFocused)
                        .task(id: Shell.shared.focusDownloadURL) {
                            if Shell.shared.focusDownloadURL {
                                linkFocused = true
                                Shell.shared.focusDownloadURL = false
                            }
                        }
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
                    Button("Download", systemImage: "arrow.down.circle") { start(candidate.url) }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.borderless)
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
        guard !link.isEmpty else { return }
        let format = format ?? self.format
        Task {
            if await daemon.perform({ try await $0.downloadUrl(.with {
                $0.url = link
                $0.format = format
            }) }) != nil {
                if link == url { url = "" }
                daemon.raise(Notice(level: .info, text: String(localized: "Download started")))
            }
        }
    }

    private func search() {
        let query = query.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return }
        searching = true
        Task {
            candidates = await daemon.perform { try await $0.searchDownloads(.with { $0.query = query }) }?.candidates
            searching = false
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
        async let statuses = api.getDownloadStatuses(.init())
        async let downloads = api.getDownloads(.init())
        async let past = api.getDownloaderHistory(.init())
        active = (try? await statuses.items) ?? []
        history = (try? await past.entries)?.reversed() ?? []
        let keys = (try? await downloads.keys) ?? []
        let wanted = keys + active.map(\.key)
        let found = wanted.isEmpty ? [] : ((try? await api.getTracksByKeys(.with { $0.keys = wanted }))?.items ?? [])
        let byKey = Dictionary(found.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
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
