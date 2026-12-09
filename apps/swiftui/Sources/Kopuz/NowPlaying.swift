import KopuzProto
import SwiftUI

/// The playing song filling the window: large artwork over its own colors, transport under it,
/// and the lyrics or queue beside it.
struct NowPlayingView: View {
    private var daemon: Daemon { .shared }
    private var shell: Shell { .shared }
    @State private var side: Pane? = .lyrics

    var body: some View {
        let track = daemon.track
        let artwork = track?.hasArtwork == true ? track?.artwork : nil
        Group {
            HStack(spacing: 56) {
                VStack(spacing: 24) {
                    Artwork(ref: artwork, hq: true)
                        .aspectRatio(1, contentMode: .fit)
                        .clipShape(.rect(cornerRadius: 14, style: .continuous))
                        .shadow(color: .black.opacity(0.4), radius: 30, y: 16)
                        .scaleEffect(daemon.playing ? 1 : 0.92)
                        .animation(.spring(duration: 0.5, bounce: 0.25), value: daemon.playing)
                        .frame(maxWidth: 460, maxHeight: 460)
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(alignment: .firstTextBaseline) {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(track?.title ?? String(localized: "Not Playing"))
                                    .font(.title2.bold())
                                    .lineLimit(1)
                                if let track {
                                    Button(track.artist) {
                                        shell.fullPlayer = false
                                        shell.openArtist(of: track)
                                    }
                                    .buttonStyle(.plain)
                                    .font(.title3)
                                    .foregroundStyle(.white.opacity(0.7))
                                    .lineLimit(1)
                                }
                            }
                            Spacer()
                            if let track {
                                FavoriteButton(key: track.key)
                                    .font(.title3)
                            }
                        }
                        LargeSeekBar()
                            .padding(.top, 8)
                        LargeTransport()
                            .padding(.top, 4)
                    }
                    .frame(maxWidth: 460)
                }
                .frame(maxWidth: .infinity)
                if let side {
                    Group {
                        switch side {
                        case .lyrics: LyricsPane(large: true)
                        case .queue: QueuePane()
                        case .panels: panels(track)
                        }
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .transition(.move(edge: .trailing).combined(with: .opacity))
                }
            }
            .padding(.horizontal, 48)
            .padding(.top, 60)
            .padding(.bottom, 40)
            .foregroundStyle(.white)
            .environment(\.colorScheme, .dark)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background {
            GeometryReader { proxy in
                Artwork(ref: artwork, hq: true)
                    .scaledToFill()
                    .frame(width: proxy.size.width, height: proxy.size.height)
                    .blur(radius: 90, opaque: true)
                    .saturation(1.4)
                    .overlay(.black.opacity(0.45))
                    .clipped()
            }
            .accessibilityHidden(true)
        }
        .overlay(alignment: .topTrailing) {
            NowPlayingControls(side: $side)
                .padding(.top, 14)
                .padding(.trailing, 18)
        }
        .animation(.smooth, value: side)
    }

    @ViewBuilder
    private func panels(_ track: Track?) -> some View {
        if let track {
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    PluginPanels(place: .nowPlaying, target: .trackKey(track.key))
                }
                .padding(.vertical, 20)
            }
        } else {
            ContentUnavailableView("Not Playing", systemImage: "puzzlepiece.extension")
        }
    }
}

/// Glass toggles for what sits beside the artwork, and the close button. Tapping the lit one
/// again leaves the artwork alone.
private struct NowPlayingControls: View {
    private var shell: Shell { .shared }
    @Binding var side: Pane?

    var body: some View {
        let panes: [Pane] = [.lyrics, .queue] + (Plugins.shared.panels(for: .nowPlaying).isEmpty ? [] : [.panels])
        Group {
            if #available(macOS 26.0, *) {
                GlassEffectContainer(spacing: 10) {
                    HStack(spacing: 10) {
                        HStack(spacing: 2) {
                            ForEach(panes) { pane in
                                toggle(pane)
                                    .buttonStyle(.plain)
                                    .frame(width: 38, height: 38)
                                    .background {
                                        if side == pane {
                                            Circle().fill(.white.opacity(0.22))
                                        }
                                    }
                                    .contentShape(.circle)
                            }
                        }
                        .padding(3)
                        .glassEffect(.regular.interactive(), in: .capsule)
                        close
                            .buttonStyle(.plain)
                            .frame(width: 44, height: 44)
                            .contentShape(.circle)
                            .glassEffect(.regular.interactive(), in: .circle)
                    }
                }
            } else {
                HStack(spacing: 10) {
                    HStack(spacing: 2) {
                        ForEach(panes) { pane in
                            toggle(pane)
                                .buttonStyle(.plain)
                                .frame(width: 38, height: 38)
                                .background {
                                    if side == pane { Circle().fill(.white.opacity(0.22)) }
                                }
                                .contentShape(.circle)
                        }
                    }
                    .padding(3)
                    .background(.ultraThinMaterial, in: .capsule)
                    close
                        .buttonStyle(.plain)
                        .frame(width: 44, height: 44)
                        .background(.ultraThinMaterial, in: .circle)
                }
            }
        }
        .labelStyle(.iconOnly)
        .font(.system(size: 15, weight: .semibold))
        .foregroundStyle(.white)
        .environment(\.colorScheme, .dark)
        .animation(.snappy(duration: 0.2), value: side)
    }

    private func toggle(_ pane: Pane) -> some View {
        Button(pane.title, systemImage: pane == .lyrics ? "quote.bubble.fill" : pane.symbol) {
            side = side == pane ? nil : pane
        }
        .help(side == pane ? "Hide \(Text(pane.title))" : "Show \(Text(pane.title))")
        .accessibilityAddTraits(side == pane ? .isSelected : [])
    }

    private var close: some View {
        Button("Close", systemImage: "chevron.down") { shell.fullPlayer = false }
            .keyboardShortcut(.cancelAction)
            .help("Close Now Playing")
    }
}

private struct LargeSeekBar: View {
    private var daemon: Daemon { .shared }
    @State private var scrub: Double?

    var body: some View {
        TimelineView(.periodic(from: .now, by: 0.25)) { _ in
            let duration = daemon.duration
            let position = scrub ?? daemon.position()
            VStack(spacing: 4) {
                Scrubber(
                    label: "Position",
                    value: duration > 0 ? position / duration : 0,
                    change: { scrub = $0 * duration },
                    commit: {
                        daemon.seek(to: $0 * duration)
                        scrub = nil
                    }
                )
                .disabled(duration <= 0 || daemon.track?.seekable == false)
                HStack {
                    Text(Duration.seconds(position).clock)
                    Spacer()
                    Text("-" + Duration.seconds(max(0, duration - position)).clock)
                }
                .font(.caption.monospacedDigit())
                .foregroundStyle(.white.opacity(0.6))
            }
        }
    }
}

private struct LargeTransport: View {
    private var daemon: Daemon { .shared }

    var body: some View {
        HStack {
            Button("Shuffle", systemImage: "shuffle") { daemon.toggleShuffle() }
                .foregroundStyle(daemon.shuffle ? AnyShapeStyle(.tint) : AnyShapeStyle(.white.opacity(0.7)))
            Spacer()
            Button("Previous", systemImage: "backward.fill") { daemon.previous() }
                .font(.system(size: 28))
            Spacer()
            Button(daemon.playing ? "Pause" : "Play", systemImage: daemon.playing ? "pause.fill" : "play.fill") { daemon.toggle() }
                .font(.system(size: 42))
                .contentTransition(.symbolEffect(.replace))
                .frame(width: 56)
            Spacer()
            Button("Next", systemImage: "forward.fill") { daemon.next() }
                .font(.system(size: 28))
            Spacer()
            Button("Repeat", systemImage: daemon.loop == .track ? "repeat.1" : "repeat") { daemon.cycleLoop() }
                .foregroundStyle(daemon.loop == .queue || daemon.loop == .track ? AnyShapeStyle(.tint) : AnyShapeStyle(.white.opacity(0.7)))
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.plain)
        .font(.title3)
        .disabled(daemon.track == nil)
    }
}

/// Asks for a playlist's name, to create one (with songs, from a menu) or rename one.
struct PlaylistNamePrompt: View {
    private var daemon: Daemon { .shared }
    @Environment(\.dismiss) private var dismiss
    let prompt: Prompt
    @State private var name = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(title)
                .font(.headline)
            TextField("Name", text: $name, prompt: Text("Playlist name"))
                .textFieldStyle(.roundedBorder)
                .onSubmit(submit)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(isNew ? "Create" : "Rename", action: submit)
                    .keyboardShortcut(.defaultAction)
                    .disabled(trimmed.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 340)
        .onAppear {
            if case .rename(let playlist) = prompt { name = playlist.name }
        }
    }

    private var isNew: Bool {
        if case .newPlaylist = prompt { return true }
        return false
    }

    private var title: LocalizedStringKey {
        switch prompt {
        case .newPlaylist(let tracks) where !tracks.isEmpty: "New Playlist with \(counted(tracks.count, "song"))"
        case .newPlaylist: "New Playlist"
        case .rename: "Rename Playlist"
        }
    }

    private var trimmed: String { name.trimmingCharacters(in: .whitespaces) }

    private func submit() {
        guard !trimmed.isEmpty else { return }
        switch prompt {
        case .newPlaylist(let tracks): daemon.createPlaylist(trimmed, with: tracks)
        case .rename(let playlist): daemon.rename(playlist, to: trimmed)
        }
        dismiss()
    }
}

/// A song's tags, written back to the file through the daemon.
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
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 14) {
                Artwork(ref: track.hasArtwork ? track.artwork : nil)
                    .cover(64, radius: 8)
                VStack(alignment: .leading) {
                    Text(track.title).font(.headline)
                    Text(track.artist).foregroundStyle(.secondary)
                }
            }
            Form {
                TextField("Title", text: $title)
                TextField("Artist", text: $artist)
                TextField("Album", text: $album)
                TextField("Track", text: $number, prompt: Text("None"))
                TextField("Disc", text: $disc, prompt: Text("None"))
            }
            if let error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                    .font(.callout)
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button("Save", action: save)
                    .keyboardShortcut(.defaultAction)
                    .disabled(saving || title.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 420)
        .onAppear {
            title = track.title
            artist = track.artist
            album = track.album
            number = track.hasTrackNumber ? "\(track.trackNumber)" : ""
            disc = track.hasDiscNumber ? "\(track.discNumber)" : ""
        }
    }

    private func save() {
        saving = true
        let patch = Kopuz_V1_TrackMetadataPatch.with {
            $0.key = track.key
            if title != track.title { $0.title = title }
            if artist != track.artist { $0.artist = artist }
            if album != track.album { $0.album = album }
            if let value = UInt32(number) { $0.trackNumber = value } else if number.isEmpty, track.hasTrackNumber { $0.clearTrackNumber_p = true }
            if let value = UInt32(disc) { $0.discNumber = value } else if disc.isEmpty, track.hasDiscNumber { $0.clearDiscNumber_p = true }
        }
        Task {
            do {
                guard let api = daemon.api else { return }
                _ = try await api.updateTrackMetadata(patch)
                dismiss()
            } catch {
                self.error = Daemon.describe(error)
            }
            saving = false
        }
    }
}

/// The daemon's latest notice as a capsule over the player bar.
struct NoticeToast: View {
    let notice: Notice

    var body: some View {
        Label(notice.text, systemImage: symbol)
            .font(.callout.weight(.medium))
            .lineLimit(2)
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .glassPanel(radius: 20)
            .frame(maxWidth: 520)
            .accessibilityAddTraits(.updatesFrequently)
    }

    private var symbol: String {
        switch notice.level {
        case .error: "exclamationmark.octagon.fill"
        case .warning: "exclamationmark.triangle.fill"
        default: "info.circle.fill"
        }
    }
}
