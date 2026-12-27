import KopuzProto
import SwiftUI

/// The tag sheets a song menu opens besides the single-song editor: one editor for several
/// songs, and a read-only view where the source cannot write tags.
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
        case .batch(let tracks): "batch|\(tracks.map(\.key).joined(separator: "|"))"
        }
    }
}

/// Artist and album for several songs at once. A field left blank leaves that tag alone on every
/// song; one with text sets it on all of them.
struct BatchMetadataEditor: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    let tracks: [Track]
    @State private var artist = ""
    @State private var album = ""
    @State private var done = 0
    @State private var total = 0
    @State private var saving = false
    @State private var saveTask: Task<Void, Never>?
    @State private var error: String?
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 12) {
                Artwork(ref: tracks.first(where: \.hasArtwork)?.artwork, symbol: "music.note.list")
                    .cover(56, radius: 6)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Editing \(tracks.count) songs")
                        .font(.headline)
                        .lineLimit(1)
                    Text("Writes directly to the files. No undo.")
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            Form {
                TextField("Artist:", text: $artist, prompt: Text(placeholder(\.artist)))
                    .focused($focused)
                TextField("Album:", text: $album, prompt: Text(placeholder(\.album)))
            }
            .formStyle(.columns)
            .onSubmit(save)
            .disabled(saving)
            if let error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                if saving {
                    ProgressView()
                        .controlSize(.small)
                    Text("Saving \(min(done + 1, max(total, 1))) of \(max(total, 1))…")
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                }
                Spacer()
                Button("Cancel", role: .cancel) {
                    saveTask?.cancel()
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)
                Button("Save", action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!canSave)
            }
        }
        .padding(20)
        .frame(minWidth: 440, idealWidth: 460)
        .interactiveDismissDisabled(saving)
        .onAppear { focused = true }
        .onDisappear { saveTask?.cancel() }
    }

    /// The value every song shares, or a note that they differ; either way a blank field keeps it.
    private func placeholder(_ field: KeyPath<Track, String>) -> String {
        let values = Set(tracks.map { $0[keyPath: field] })
        if values.count == 1, let value = values.first, !value.isEmpty { return value }
        return values.count > 1 ? String(localized: "Mixed, leave unchanged") : String(localized: "Leave unchanged")
    }

    private var typedArtist: String? { typed(artist) }
    private var typedAlbum: String? { typed(album) }

    private func typed(_ text: String) -> String? {
        let value = text.trimmingCharacters(in: .whitespaces)
        return value.isEmpty ? nil : value
    }

    private var canSave: Bool {
        !saving && (typedArtist != nil || typedAlbum != nil)
    }

    private func save() {
        guard canSave else { return }
        guard let api = daemon.api else {
            error = fluent("daemon_unreachable")
            return
        }
        let artist = typedArtist
        let album = typedAlbum
        let patches = tracks.compactMap { track -> Kopuz_V1_TrackMetadataPatch? in
            guard artist.map({ $0 != track.artist }) == true || album.map({ $0 != track.album }) == true else { return nil }
            return .with {
                $0.key = track.key
                if let artist {
                    $0.artist = artist
                    $0.replaceArtist = true
                }
                if let album { $0.album = album }
            }
        }
        guard !patches.isEmpty else {
            dismiss()
            return
        }
        saving = true
        error = nil
        done = 0
        total = patches.count
        saveTask = Task {
            defer { saving = false }
            for patch in patches {
                if Task.isCancelled { return }
                do {
                    // Its own task, so Cancel stops after this song: the daemon writes the file first
                    // and a dropped call would leave the library showing the old tags.
                    _ = try await Task { try await api.updateTrackMetadata(patch) }.value
                    done += 1
                } catch {
                    if Task.isCancelled { return }
                    self.error = String(localized: "Saved \(done) of \(patches.count) songs, then: \(Daemon.describe(error))")
                    return
                }
            }
            daemon.raise(Notice(level: .info, text: String(localized: "Updated \(counted(patches.count, "song"))")))
            dismiss()
        }
    }
}

/// A song's tags and audio details, for a source that cannot change them.
struct TrackInfoSheet: View {
    @Environment(\.dismiss) private var dismiss
    let track: Track

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 12) {
                Artwork(ref: track.hasArtwork ? track.artwork : nil)
                    .cover(56, radius: 6)
                VStack(alignment: .leading, spacing: 2) {
                    Text(track.title)
                        .font(.headline)
                        .lineLimit(1)
                    Text(track.album.isEmpty ? track.artist : "\(track.artist) · \(track.album)")
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            Form {
                ForEach(facts, id: \.0) { label, value in
                    LabeledContent(label) {
                        Text(value)
                            .textSelection(.enabled)
                            .multilineTextAlignment(.trailing)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
            .formStyle(.columns)
            HStack {
                Spacer()
                Button("Done") { dismiss() }
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 460)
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
        if track.hasMusicbrainzReleaseID { add("MusicBrainz Release", track.musicbrainzReleaseID) }
        if track.hasMusicbrainzRecordingID { add("MusicBrainz Recording", track.musicbrainzRecordingID) }
        if track.hasMusicbrainzTrackID { add("MusicBrainz Track", track.musicbrainzTrackID) }
        return rows
    }
}
