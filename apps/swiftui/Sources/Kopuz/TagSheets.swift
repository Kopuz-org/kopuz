import KopuzProto
import SwiftUI

/// Which metadata sheet is open.
@MainActor @Observable
final class TagSheets {
    static let shared = TagSheets()

    enum Sheet: View {
        case info(Track)
        case batch([Track])

        var body: some View {
            switch self {
            case .info(let track): TrackInfoSheet(track: track)
            case .batch(let tracks): BatchMetadataEditor(tracks: tracks)
            }
        }
    }

    var sheet: Sheet?
}

extension TagSheets.Sheet: Identifiable {
    nonisolated var id: String {
        switch self {
        case .info(let track): "info|\(track.key)"
        case .batch(let tracks): "batch|\(tracks.count)|\(tracks.first?.key ?? "")|\(tracks.last?.key ?? "")"
        }
    }
}

/// The song at the top of a metadata sheet.
private struct TrackSheetHeader: View {
    let artwork: Kopuz_V1_ArtworkRef?
    let symbol: String
    let title: String
    let subtitle: String

    var body: some View {
        HStack(spacing: 12) {
            Artwork(ref: artwork, symbol: symbol, size: 48)
                .cover(48, radius: 6)
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.headline)
                    .lineLimit(1)
                if !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: 0)
        }
    }
}

/// A single song's tags, written back to the file through the daemon.
struct MetadataEditor: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    let track: Track
    @State private var title = ""
    @State private var artist = ""
    @State private var album = ""
    @State private var number = ""
    @State private var disc = ""
    @State private var saving = false
    @State private var saveTask: Task<Void, Never>?
    @State private var error: String?
    @FocusState private var focused: Bool

    var body: some View {
        SheetScaffold(
            title: "Edit Info",
            error: error,
            busy: saving,
            width: 460,
            height: 396
        ) {
            VStack(alignment: .leading, spacing: 14) {
                TrackSheetHeader(
                    artwork: track.hasArtwork ? track.artwork : nil,
                    symbol: "music.note",
                    title: track.title,
                    subtitle: track.album.isEmpty ? track.artist : "\(track.artist) · \(track.album)"
                )
                Divider()
                Form {
                    TextField("Title:", text: $title)
                        .focused($focused)
                    TextField("Artist:", text: $artist)
                    TextField("Album:", text: $album)
                    LabeledContent("Track:") {
                        TextField("Track", text: $number, prompt: Text("None"))
                            .labelsHidden()
                            .frame(width: 96)
                    }
                    LabeledContent("Disc:") {
                        TextField("Disc", text: $disc, prompt: Text("None"))
                            .labelsHidden()
                            .frame(width: 96)
                    }
                }
                .formStyle(.columns)
                .onSubmit(save)
                if let validationMessage {
                    Label(validationMessage, systemImage: "info.circle")
                        .font(.caption)
                        .foregroundStyle(.orange)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(18)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        } actions: {
            if saving {
                ProgressView().controlSize(.small)
            }
            Button("Cancel", role: .cancel) {
                saveTask?.cancel()
                dismiss()
            }
            .keyboardShortcut(.cancelAction)
            Button("Save", action: save)
                .keyboardShortcut(.defaultAction)
                .disabled(!canSave)
        }
        .onAppear {
            title = track.title
            artist = track.artist
            album = track.album
            number = track.hasTrackNumber ? "\(track.trackNumber)" : ""
            disc = track.hasDiscNumber ? "\(track.discNumber)" : ""
            focused = true
        }
        .onDisappear { saveTask?.cancel() }
    }

    private var trimmedTitle: String { title.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var trimmedArtist: String { artist.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var trimmedAlbum: String { album.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var trimmedNumber: String { number.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var trimmedDisc: String { disc.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var parsedNumber: UInt32? {
        guard !trimmedNumber.isEmpty, let value = UInt32(trimmedNumber), value > 0 else { return nil }
        return value
    }

    private var parsedDisc: UInt32? {
        guard !trimmedDisc.isEmpty, let value = UInt32(trimmedDisc), value > 0 else { return nil }
        return value
    }

    private var numberValid: Bool { trimmedNumber.isEmpty || parsedNumber != nil }
    private var discValid: Bool { trimmedDisc.isEmpty || parsedDisc != nil }

    private var validationMessage: String? {
        if trimmedTitle.isEmpty {
            return String(localized: "Title cannot be empty.")
        }
        if !numberValid || !discValid {
            return String(localized: "Track and disc numbers must be positive whole numbers.")
        }
        return nil
    }

    private var hasChanges: Bool {
        if trimmedTitle != track.title { return true }
        if trimmedArtist != track.artist { return true }
        if trimmedAlbum != track.album { return true }
        let oldTrack: UInt32? = track.hasTrackNumber ? track.trackNumber : nil
        let oldDisc: UInt32? = track.hasDiscNumber ? track.discNumber : nil
        return parsedNumber != oldTrack || parsedDisc != oldDisc
    }

    private var canSave: Bool {
        !saving && validationMessage == nil && hasChanges
    }

    /// Writes in a task of its own, so closing the sheet does not drop the call: the daemon writes the
    /// file first, and the library would keep the old tags.
    private func save() {
        guard canSave else { return }
        guard let api = daemon.api else {
            error = fluent("daemon_unreachable")
            return
        }
        let patch = Kopuz_V1_TrackMetadataPatch.with {
            $0.key = track.key
            if trimmedTitle != track.title { $0.title = trimmedTitle }
            if trimmedArtist != track.artist {
                $0.artist = trimmedArtist
                $0.replaceArtist = true
            }
            if trimmedAlbum != track.album { $0.album = trimmedAlbum }
            if let value = parsedNumber {
                if !track.hasTrackNumber || value != track.trackNumber { $0.trackNumber = value }
            } else if track.hasTrackNumber {
                $0.clearTrackNumber_p = true
            }
            if let value = parsedDisc {
                if !track.hasDiscNumber || value != track.discNumber { $0.discNumber = value }
            } else if track.hasDiscNumber {
                $0.clearDiscNumber_p = true
            }
        }
        saving = true
        error = nil
        saveTask = Task {
            defer { saving = false }
            do {
                guard !Task.isCancelled else { return }
                _ = try await Task { try await api.updateTrackMetadata(patch) }.value
                guard !Task.isCancelled else { return }
                dismiss()
            } catch {
                if !Task.isCancelled { self.error = Daemon.describe(error) }
            }
        }
    }
}

/// Artist and album for several songs at once. Only checked fields change, and an empty one is cleared.
struct BatchMetadataEditor: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    let tracks: [Track]
    @State private var editArtist = false
    @State private var editAlbum = false
    @State private var artist = ""
    @State private var album = ""
    @State private var initialized = false
    @State private var done = 0
    @State private var total = 0
    /// The tags written so far, by song, as `tracks` keeps the ones the sheet opened with.
    @State private var written: [String: (artist: String, album: String)] = [:]
    @State private var saving = false
    @State private var saveTask: Task<Void, Never>?
    @State private var error: String?
    @FocusState private var focused: Bool

    var body: some View {
        SheetScaffold(
            title: "Edit Multiple Songs",
            error: error,
            busy: saving,
            width: 460,
            height: 304
        ) {
            VStack(alignment: .leading, spacing: 14) {
                TrackSheetHeader(
                    artwork: tracks.first(where: \.hasArtwork)?.artwork,
                    symbol: "music.note.list",
                    title: String(localized: "Editing \(counted(tracks.count, "song"))"),
                    subtitle: String(localized: "Checked fields update every selected song.")
                )
                Divider()
                Form {
                    LabeledContent("Artist:") {
                        HStack(spacing: 8) {
                            Toggle("Update Artist", isOn: $editArtist)
                                .toggleStyle(.checkbox)
                                .labelsHidden()
                            TextField("Artist", text: $artist, prompt: Text(placeholder(\.artist)))
                                .labelsHidden()
                                .focused($focused)
                                .onChange(of: artist) { _, value in
                                    if initialized, !value.isEmpty { editArtist = true }
                                }
                        }
                    }
                    LabeledContent("Album:") {
                        HStack(spacing: 8) {
                            Toggle("Update Album", isOn: $editAlbum)
                                .toggleStyle(.checkbox)
                                .labelsHidden()
                            TextField("Album", text: $album, prompt: Text(placeholder(\.album)))
                                .labelsHidden()
                                .onChange(of: album) { _, value in
                                    if initialized, !value.isEmpty { editAlbum = true }
                                }
                        }
                    }
                }
                .formStyle(.columns)
                .onSubmit(save)
                Text("Leave a checked field blank to clear that tag.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            .padding(18)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        } actions: {
            if saving {
                ProgressView()
                    .controlSize(.small)
                Text("Saving \(min(done + 1, max(total, 1))) of \(max(total, 1))…")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
            Button("Cancel", role: .cancel) {
                cancelAndDismiss()
            }
            .keyboardShortcut(.cancelAction)
            Button("Save", action: save)
                .keyboardShortcut(.defaultAction)
                .disabled(!canSave)
        }
        .onAppear {
            if let shared = sharedValue(\.artist) { artist = shared }
            if let shared = sharedValue(\.album) { album = shared }
            initialized = true
            focused = true
        }
        .onDisappear { saveTask?.cancel() }
    }

    private func sharedValue(_ field: KeyPath<Track, String>) -> String? {
        let values = Set(tracks.map { $0[keyPath: field] })
        guard values.count == 1, let value = values.first, !value.isEmpty else { return nil }
        return value
    }

    private func placeholder(_ field: KeyPath<Track, String>) -> String {
        let values = Set(tracks.map { $0[keyPath: field] })
        if values.count > 1 { return String(localized: "Mixed") }
        return String(localized: "None")
    }

    private var nextArtist: String? { editArtist ? artist.trimmingCharacters(in: .whitespacesAndNewlines) : nil }
    private var nextAlbum: String? { editAlbum ? album.trimmingCharacters(in: .whitespacesAndNewlines) : nil }

    /// What still has to be written, leaving out songs an earlier try already gave these tags. A
    /// cleared tag goes with every patch: the daemon fills in one that is left out.
    private var patches: [Kopuz_V1_TrackMetadataPatch] {
        tracks.compactMap { track in
            let held = written[track.key] ?? (track.artist, track.album)
            let artistChanged = nextArtist.map { $0 != held.artist } ?? false
            let albumChanged = nextAlbum.map { $0 != held.album } ?? false
            guard artistChanged || albumChanged else { return nil }
            return .with {
                $0.key = track.key
                if let nextArtist, artistChanged || nextArtist.isEmpty {
                    $0.artist = nextArtist
                    $0.replaceArtist = true
                }
                if let nextAlbum, albumChanged || nextAlbum.isEmpty {
                    $0.album = nextAlbum
                }
            }
        }
    }

    private var canSave: Bool {
        !saving && (editArtist || editAlbum) && !patches.isEmpty
    }

    private func cancelAndDismiss() {
        let wasSaving = saving
        let savedSoFar = done
        saveTask?.cancel()
        if wasSaving, savedSoFar > 0 {
            daemon.raise(Notice(
                level: .warning,
                text: String(localized: "Saved \(counted(savedSoFar, "song")) before cancelling")
            ))
        }
        dismiss()
    }

    private func save() {
        guard canSave else { return }
        guard let api = daemon.api else {
            error = fluent("daemon_unreachable")
            return
        }
        let patches = patches
        guard !patches.isEmpty else {
            dismiss()
            return
        }
        saving = true
        error = nil
        let earlier = Set(written.keys).subtracting(patches.map(\.key)).count
        done = earlier
        total = earlier + patches.count
        saveTask = Task {
            defer { saving = false }
            for patch in patches {
                if Task.isCancelled { return }
                do {
                    // Its own task, so Cancel stops after this song: the daemon writes the file first
                    // and a dropped call would leave the library showing the old tags.
                    _ = try await Task { try await api.updateTrackMetadata(patch) }.value
                    if let track = tracks.first(where: { $0.key == patch.key }) {
                        let held = written[patch.key] ?? (track.artist, track.album)
                        written[patch.key] = (
                            patch.replaceArtist ? patch.artist : held.artist,
                            patch.hasAlbum ? patch.album : held.album
                        )
                    }
                    done += 1
                } catch {
                    if Task.isCancelled { return }
                    self.error = String(localized: "Saved \(done) of \(total) songs, then: \(Daemon.describe(error))")
                    return
                }
            }
            daemon.raise(Notice(level: .info, text: String(localized: "Updated \(counted(written.count, "song"))")))
            dismiss()
        }
    }
}

/// A song's tags and audio details, for a source that cannot change them.
struct TrackInfoSheet: View {
    @Environment(\.dismiss) private var dismiss
    let track: Track
    @State private var showIdentifiers = false

    var body: some View {
        SheetScaffold(
            title: "Song Info",
            width: 460,
            height: 420
        ) {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    TrackSheetHeader(
                        artwork: track.hasArtwork ? track.artwork : nil,
                        symbol: "music.note",
                        title: track.title,
                        subtitle: track.album.isEmpty ? track.artist : "\(track.artist) · \(track.album)"
                    )
                    Divider()
                    Form {
                        ForEach(facts, id: \.0) { label, value in
                            LabeledContent(label) {
                                Text(value)
                                    .textSelection(.enabled)
                                    .multilineTextAlignment(.leading)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }
                    }
                    .formStyle(.columns)
                    if !identifiers.isEmpty {
                        DisclosureGroup(isExpanded: $showIdentifiers) {
                            Form {
                                ForEach(identifiers, id: \.0) { label, value in
                                    LabeledContent(label) {
                                        Text(value)
                                            .font(.caption.monospaced())
                                            .foregroundStyle(.secondary)
                                            .textSelection(.enabled)
                                            .multilineTextAlignment(.leading)
                                            .frame(maxWidth: .infinity, alignment: .leading)
                                            .fixedSize(horizontal: false, vertical: true)
                                    }
                                }
                            }
                            .formStyle(.columns)
                            .padding(.top, 6)
                        } label: {
                            Text("Identifiers")
                                .font(.callout.weight(.medium))
                        }
                    }
                }
                .padding(18)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        } actions: {
            Button("Done") { dismiss() }
                .keyboardShortcut(.defaultAction)
        }
        .onExitCommand { dismiss() }
    }

    private var facts: [(String, String)] {
        var rows: [(String, String)] = []
        func add(_ label: String.LocalizationValue, _ value: String) {
            if !value.isEmpty { rows.append((String(localized: label) + ":", value)) }
        }
        add("Title", track.title)
        add("Artist", track.artist)
        add("Album", track.album)
        if track.hasTrackNumber { add("Track", "\(track.trackNumber)") }
        if track.hasDiscNumber { add("Disc", "\(track.discNumber)") }
        if track.durationMs > 0 { add("Duration", track.durationText) }
        if track.khz > 0 { add("Sample Rate", String(format: "%.1f kHz", Double(track.khz) / 1000)) }
        if track.bitDepth > 0 { add("Bit Depth", "\(track.bitDepth)-bit") }
        if track.bitrate > 0 { add("Bitrate", "\(track.bitrate) kbps") }
        return rows
    }

    private var identifiers: [(String, String)] {
        var rows: [(String, String)] = []
        if track.hasMusicbrainzReleaseID, !track.musicbrainzReleaseID.isEmpty {
            rows.append(("MusicBrainz Release:", track.musicbrainzReleaseID))
        }
        if track.hasMusicbrainzRecordingID, !track.musicbrainzRecordingID.isEmpty {
            rows.append(("MusicBrainz Recording:", track.musicbrainzRecordingID))
        }
        if track.hasMusicbrainzTrackID, !track.musicbrainzTrackID.isEmpty {
            rows.append(("MusicBrainz Track:", track.musicbrainzTrackID))
        }
        return rows
    }
}
