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
                    Text(fluent("mac_editing_arg1_songs", ["v1": "\(tracks.count)"]))
                        .font(.headline)
                        .lineLimit(1)
                    Text(fluent("mac_writes_directly_to_the_files_no_undo"))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
            Form {
                TextField(fluent("artist") + ":", text: $artist, prompt: Text(placeholder(\.artist)))
                    .focused($focused)
                TextField(fluent("album") + ":", text: $album, prompt: Text(placeholder(\.album)))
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
                    Text(fluent("mac_saving_arg1_of_arg2", ["v1": "\(done + 1)", "v2": "\(tracks.count)"]) + "…")
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                }
                Spacer()
                Button(fluent("cancel"), role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(fluent("save"), action: save)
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
        return values.count > 1 ? fluent("mac_mixed_leave_unchanged") : fluent("metadata_batch_keep")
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
                    self.error = fluent("mac_saved_arg1_of_arg2_songs_then_arg3", ["v1": "\(done)", "v2": "\(patches.count)", "v3": "\(Daemon.describe(error))"])
                    saving = false
                    return
                }
            }
            saving = false
            daemon.raise(Notice(level: .info, text: fluent("mac_updated_arg1_songs", ["v1": "\(tracks.count)"])))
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
                            Button(fluent("edit") + "…") { editing = true }
                        }
                        Spacer()
                        Button(fluent("done_editing")) { dismiss() }.keyboardShortcut(.defaultAction)
                    }
                }
            } else if let failure {
                Text(fluent("mac_couldn_t_load_song_info")).font(.headline)
                Text(failure).textSelection(.enabled)
                HStack {
                    Spacer()
                    Button(fluent("cancel")) { dismiss() }.keyboardShortcut(.cancelAction)
                    Button(fluent("retry")) { attempt += 1 }.keyboardShortcut(.defaultAction)
                }
            } else {
                ProgressView(fluent("mac_loading_song_info") + "…").frame(maxWidth: .infinity)
            }
        }
        .padding(24)
        .frame(width: 520)
        .interactiveDismissDisabled(editing)
        .task(id: attempt) {
            failure = nil
            guard let api = Daemon.shared.api else { failure = fluent("mac_not_connected_to_kopuz"); return }
            do {
                loaded = try await api.getTracksByKeys(.with { $0.keys = [track.key] }).items.first
                if loaded == nil { failure = fluent("mac_this_song_is_no_longer_available") }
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
        Text(fluent("mac_edit_song_info")).font(.headline)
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
                .accessibilityLabel(hasCover ? Strings.label("change_photo", "Change Photo") : Strings.label("add_photo", "Add Photo"))
                .help(hasCover ? Strings.label("change_photo", "Change Photo") : Strings.label("add_photo", "Add Photo"))
                HStack {
                    Button(hasCover ? fluent("change") + "…" : fluent("add") + "…", action: choose)
                    if hasCover {
                        Button(Strings.label("remove_photo", "Remove Photo"), systemImage: "trash", role: .destructive) {
                            draft.unreadableCover = false
                            preview = nil
                            draft.cover = track.hasArtwork ? .with { $0.remove = .init() } : nil
                            error = nil
                        }
                        .labelStyle(.iconOnly)
                        .help(Strings.label("remove_photo", "Remove Photo"))
                    }
                }
                .controlSize(.small)
            }
            Form {
                TextField(fluent("title") + ":", text: $draft.title).focused($focused)
                TextField(fluent("artist") + ":", text: $draft.artist)
                TextField(fluent("album") + ":", text: $draft.album)
                HStack {
                    TextField(fluent("replay_gain_mode_track") + ":", text: $draft.number, prompt: Text(fluent("library_group_none")))
                    TextField(fluent("mac_disc") + ":", text: $draft.disc, prompt: Text(fluent("library_group_none")))
                }
            }
            .formStyle(.columns)
            .onSubmit(save)
        }
        .disabled(saving)
        if !draft.validNumbers {
            Text(fluent("mac_enter_only_digits_for_track_and")).foregroundStyle(.red)
        }
        if let error {
            HStack {
                Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
                if draft.unreadableCover {
                    Button(fluent("mac_ignore")) {
                        draft.unreadableCover = false
                        self.error = nil
                    }
                }
            }
        }
        Text(fluent("mac_saving_changes_the_tags_in_the_audio_file")).italic().foregroundStyle(.secondary)
        HStack {
            if saving { ProgressView().controlSize(.small) }
            Spacer()
            Button(fluent("cancel"), role: .cancel) {
                if draft == TagDraft(track) { finish(track) } else { discard = true }
            }
            .keyboardShortcut(.cancelAction)
            Button(fluent("save"), action: save)
                .keyboardShortcut(.defaultAction)
                .disabled(draft.patch(for: track) == nil)
        }
        .disabled(saving)
        .confirmationDialog(fluent("mac_discard_changes_question"), isPresented: $discard, titleVisibility: .visible) {
            Button(fluent("mac_discard_changes"), role: .destructive) { finish(track) }
            Button(fluent("mac_keep_editing"), role: .cancel) {}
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
                fail(fluent("mac_couldn_t_read_this_cover_choose_another_image"))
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
        guard let api = Daemon.shared.api else { fail(fluent("mac_not_connected_to_kopuz")); return }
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
        func add(_ label: String, _ value: String) {
            if !value.isEmpty { rows.append((label + ":", value)) }
        }
        add(fluent("title"), track.title)
        add(fluent("artist"), TagDraft(track).artist)
        add(fluent("album"), track.album)
        if track.hasTrackNumber { add(fluent("replay_gain_mode_track"), "\(track.trackNumber)") }
        if track.hasDiscNumber { add(fluent("mac_disc"), "\(track.discNumber)") }
        if track.durationMs > 0 { add(fluent("duration"), track.durationText) }
        if track.khz > 0 { add(Strings.label("sample_rate", "Sample Rate"), String(format: "%.1f kHz", Double(track.khz) / 1000)) }
        if track.bitDepth > 0 { add(Strings.label("bit_depth", "Bit Depth"), fluent("mac_arg1_bit", ["v1": "\(track.bitDepth)"])) }
        if track.bitrate > 0 { add(fluent("bitrate"), "\(track.bitrate) kbps") }
        if track.hasMusicbrainzReleaseID { add(Strings.label("musicbrainz_release", "MusicBrainz Release"), track.musicbrainzReleaseID) }
        if track.hasMusicbrainzRecordingID { add(Strings.label("musicbrainz_recording", "MusicBrainz Recording"), track.musicbrainzRecordingID) }
        if track.hasMusicbrainzTrackID { add(Strings.label("musicbrainz_track", "MusicBrainz Track"), track.musicbrainzTrackID) }
        return rows
    }
}
