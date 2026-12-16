import KopuzProto
import SwiftUI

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
    @State private var saving = false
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
                    Text("Saving \(done + 1) of \(tracks.count)…")
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                }
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Save", action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(!canSave)
            }
        }
        .padding(20)
        .frame(minWidth: 440, idealWidth: 460)
        .onAppear { focused = true }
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
        guard canSave, let api = daemon.api else { return }
        let artist = typedArtist
        let album = typedAlbum
        let patches = tracks.compactMap { track -> Kopuz_V1_TrackMetadataPatch? in
            guard artist.map({ $0 != track.artist }) == true || album.map({ $0 != track.album }) == true else { return nil }
            return .with {
                $0.key = track.key
                if let artist { $0.artist = artist }
                if let album { $0.album = album }
            }
        }
        saving = true
        error = nil
        done = 0
        Task {
            for patch in patches {
                do {
                    _ = try await api.updateTrackMetadata(patch)
                    done += 1
                } catch {
                    self.error = String(localized: "Saved \(done) of \(patches.count) songs, then: \(Daemon.describe(error))")
                    saving = false
                    return
                }
            }
            saving = false
            daemon.raise(Notice(level: .info, text: String(localized: "Updated \(tracks.count) songs")))
            dismiss()
        }
    }
}

struct TagDraft: Equatable {
    var title: String
    var artist: String
    var album: String
    var number: String
    var disc: String
    var cover: Kopuz_V1_ArtworkChange?
    var unreadableCover = false

    init(_ track: Track) {
        title = track.title
        artist = track.credits.isEmpty ? track.artist : track.credits.map(\.name).joined(separator: ", ")
        album = track.album
        number = track.hasTrackNumber ? String(track.trackNumber) : ""
        disc = track.hasDiscNumber ? String(track.discNumber) : ""
    }

    var validNumbers: Bool {
        [number, disc].allSatisfy { $0.isEmpty || ($0.allSatisfy(\.isNumber) && UInt32($0) != nil) }
    }

    func patch(for track: Track) -> Kopuz_V1_TrackMetadataPatch? {
        let initial = TagDraft(track)
        guard self != initial, !unreadableCover, validNumbers, !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        return .with {
            $0.key = track.key
            // Omitting the artist would flatten multiple artist credits on write.
            $0.artist = artist
            if title != initial.title { $0.title = title }
            if album != initial.album { $0.album = album }
            if number != initial.number {
                if let value = UInt32(number) { $0.trackNumber = value } else { $0.clearTrackNumber_p = true }
            }
            if disc != initial.disc {
                if let value = UInt32(disc) { $0.discNumber = value } else { $0.clearDiscNumber_p = true }
            }
            if let cover { $0.cover = cover }
        }
    }
}

struct TrackInfoSheet: View {
    @Environment(\.dismiss) private var dismiss
    let track: Track
    @State private var loaded: Track?
    @State private var editing = false
    @State private var failure: String?
    @State private var attempt = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            if let loaded {
                if editing {
                    TagEditor(track: loaded) { updated in
                        self.loaded = updated
                        editing = false
                    }
                } else {
                    TrackFacts(track: loaded)
                    HStack {
                        if Daemon.shared.capabilities.editTags {
                            Button("Edit…") { editing = true }
                        }
                        Spacer()
                        Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
                    }
                }
            } else if let failure {
                Text("Couldn’t Load Song Info").font(.headline)
                Text(failure).textSelection(.enabled)
                HStack {
                    Spacer()
                    Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                    Button("Retry") { attempt += 1 }.keyboardShortcut(.defaultAction)
                }
            } else {
                ProgressView("Loading Song Info…").frame(maxWidth: .infinity)
            }
        }
        .padding(24)
        .frame(width: 520)
        .interactiveDismissDisabled(editing)
        .task(id: attempt) {
            failure = nil
            guard let api = Daemon.shared.api else { failure = "Not connected to Kopuz."; return }
            do {
                loaded = try await api.getTracksByKeys(.with { $0.keys = [track.key] }).items.first
                if loaded == nil { failure = "This song is no longer available." }
            } catch {
                failure = Daemon.describe(error)
            }
        }
    }
}

private struct TagEditor: View {
    let track: Track
    let finish: (Track) -> Void
    @State private var draft: TagDraft
    @State private var preview: NSImage?
    @State private var saving = false
    @State private var discard = false
    @State private var error: String?
    @FocusState private var focused: Bool

    init(track: Track, finish: @escaping (Track) -> Void) {
        self.track = track
        self.finish = finish
        _draft = State(initialValue: TagDraft(track))
    }

    private var hasCover: Bool { preview != nil || (draft.cover == nil && track.hasArtwork) }

    var body: some View {
        Text("Edit Song Info").font(.headline)
        HStack(alignment: .top, spacing: 20) {
            VStack {
                Button(action: choose) {
                    Group {
                        if let preview { Image(nsImage: preview).resizable().scaledToFill() }
                        else { Artwork(ref: hasCover ? track.artwork : nil) }
                    }
                    .cover(104)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(hasCover ? "Change Photo" : "Add Photo")
                .help(hasCover ? "Change Photo" : "Add Photo")
                HStack {
                    Button(hasCover ? "Change…" : "Add…", action: choose)
                    if hasCover {
                        Button("Remove Photo", systemImage: "trash", role: .destructive) {
                            draft.unreadableCover = false
                            preview = nil
                            draft.cover = track.hasArtwork ? .with { $0.remove = .init() } : nil
                            error = nil
                        }
                        .labelStyle(.iconOnly)
                        .help("Remove Photo")
                    }
                }
                .controlSize(.small)
            }
            Form {
                TextField("Title:", text: $draft.title).focused($focused)
                TextField("Artist:", text: $draft.artist)
                TextField("Album:", text: $draft.album)
                HStack {
                    TextField("Track:", text: $draft.number, prompt: Text("None"))
                    TextField("Disc:", text: $draft.disc, prompt: Text("None"))
                }
            }
            .formStyle(.columns)
            .onSubmit(save)
        }
        .disabled(saving)
        if !draft.validNumbers {
            Text("Enter only digits for track and disc, or leave them blank to clear them.").foregroundStyle(.red)
        }
        if let error {
            HStack {
                Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
                if draft.unreadableCover {
                    Button("Ignore") {
                        draft.unreadableCover = false
                        self.error = nil
                    }
                }
            }
        }
        Text("Saving changes the tags in the audio file.").italic().foregroundStyle(.secondary)
        HStack {
            if saving { ProgressView().controlSize(.small) }
            Spacer()
            Button("Cancel", role: .cancel) {
                if draft == TagDraft(track) { finish(track) } else { discard = true }
            }
            .keyboardShortcut(.cancelAction)
            Button("Save", action: save)
                .keyboardShortcut(.defaultAction)
                .disabled(draft.patch(for: track) == nil)
        }
        .disabled(saving)
        .confirmationDialog("Discard changes?", isPresented: $discard, titleVisibility: .visible) {
            Button("Discard Changes", role: .destructive) { finish(track) }
            Button("Keep Editing", role: .cancel) {}
        }
        .onAppear { focused = true }
    }

    private func choose() {
        guard let url = ArtworkActions.pick() else { return }
        saving = true
        Task {
            defer { saving = false }
            let data = await Task.detached { try? Data(contentsOf: url) }.value
            guard let data, let image = NSImage(data: data), image.isValid else {
                draft.unreadableCover = true
                fail("Couldn’t read this cover. Choose another image.")
                return
            }
            draft.unreadableCover = false
            preview = image
            draft.cover = .with { $0.set = data }
            error = nil
        }
    }

    private func fail(_ message: String) {
        error = message
        Daemon.shared.raise(.init(level: .error, text: message))
    }

    private func save() {
        guard !saving, let patch = draft.patch(for: track) else { return }
        guard let api = Daemon.shared.api else { fail("Not connected to Kopuz."); return }
        saving = true
        Task {
            defer { saving = false }
            do { finish(try await api.updateTrackMetadata(patch)) }
            catch { fail(Daemon.describe(error)) }
        }
    }
}

private struct TrackFacts: View {
    let track: Track

    var body: some View {
        HStack(spacing: 18) {
            Artwork(ref: track.hasArtwork ? track.artwork : nil).cover(112)
            Form {
                ForEach(facts, id: \.0) { label, value in
                    LabeledContent(label) {
                        Text(value).textSelection(.enabled).lineLimit(1).truncationMode(.middle).help(value)
                    }
                }
            }
            .formStyle(.columns)
        }
    }

    private var facts: [(String, String)] {
        var rows: [(String, String)] = []
        func add(_ label: String.LocalizationValue, _ value: String) {
            if !value.isEmpty { rows.append((String(localized: label) + ":", value)) }
        }
        add("Title", track.title)
        add("Artist", TagDraft(track).artist)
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
