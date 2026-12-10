import KopuzProto
import SwiftUI

struct InspectorPane: View {
    private var shell: Shell { .shared }

    var body: some View {
        @Bindable var shell = shell
        VStack(spacing: 0) {
            Picker("Pane", selection: $shell.pane) {
                ForEach(Pane.allCases.filter { $0 != .panels || !Plugins.shared.panels(for: .nowPlaying).isEmpty }) { pane in
                    Text(pane.title).tag(pane)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .controlSize(.large)
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            Group {
                switch shell.pane {
                case .queue: QueuePane()
                case .lyrics: LyricsPane()
                case .panels:
                    if let key = Daemon.shared.track?.key {
                        ScrollView {
                            VStack(alignment: .leading, spacing: 18) {
                                PluginPanels(place: .nowPlaying, target: .trackKey(key))
                            }
                            .padding(.vertical, 12)
                        }
                    } else {
                        ContentUnavailableView("Not Playing", systemImage: "puzzlepiece.extension")
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        }
    }
}

/// Now playing, then what comes next: drag to reorder, delete or the context menu to remove, and
/// the footer clears or shuffles everything after the current song.
struct QueuePane: View {
    private var daemon: Daemon { .shared }
    @State private var items: [Kopuz_V1_QueueItem] = []
    @State private var selection: Set<UInt32> = []

    private var current: UInt32? { daemon.queueIndex }

    var body: some View {
        let upcoming = items.filter { $0.index != current }
        List(selection: $selection) {
            if let track = daemon.track {
                Section {
                    QueueRow(track: track, current: true)
                        .selectionDisabled()
                } header: {
                    header("Now Playing")
                }
            }
            Section {
                if upcoming.isEmpty {
                    Text("No Songs Up Next")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .padding(.vertical, 6)
                        .selectionDisabled()
                }
                ForEach(upcoming, id: \.index) { item in
                    QueueRow(track: item.track, current: false)
                }
                .onMove { from, to in move(upcoming, from: from, to: to) }
                .onDelete { offsets in remove(offsets.map { upcoming[$0].index }) }
            } header: {
                HStack(spacing: 6) {
                    header("Playing Next")
                    Spacer()
                    if !upcoming.isEmpty {
                        Button("Clear") { daemon.editQueue(.clearUpcoming_p(.init())) }
                            .buttonStyle(.borderless)
                            .font(.callout)
                            .help("Clear Up Next")
                        Menu {
                            Button("Shuffle Up Next", systemImage: "shuffle") { daemon.editQueue(.shuffleUpcoming(.init())) }
                            if daemon.capabilities.mixRadio {
                                Button("Start a Mix from the Queue", systemImage: "dot.radiowaves.left.and.right") {
                                    daemon.play(.with { $0.mixRadio = .with { $0.keys = items.map(\.track.key) } })
                                }
                            }
                            Divider()
                            Button("Clear Up Next", systemImage: "xmark.circle", role: .destructive) { daemon.editQueue(.clearUpcoming_p(.init())) }
                        } label: {
                            Image(systemName: "ellipsis")
                                .font(.callout.weight(.medium))
                                .frame(width: 22, height: 22)
                                .contentShape(.rect)
                        }
                        .menuStyle(.borderlessButton)
                        .menuIndicator(.hidden)
                        .fixedSize()
                        .help("Queue Actions")
                    }
                }
            }
        }
        .listStyle(.inset)
        .scrollContentBackground(.hidden)
        .overlay {
            if daemon.track == nil && upcoming.isEmpty {
                ContentUnavailableView(
                    "Nothing Playing",
                    systemImage: "list.bullet",
                    description: Text("Songs you play or add to the queue show up here.")
                )
            }
        }
        .contextMenu(forSelectionType: UInt32.self) { indexes in
            menu(for: indexes)
        } primaryAction: { indexes in
            if let index = indexes.first { daemon.jump(to: index) }
        }
        .onDeleteCommand { remove(Array(selection)) }
        .task(id: "\(daemon.queueRevision)-\(daemon.queueEpoch)-\(current.map(String.init) ?? "")") {
            guard let api = daemon.api else { return }
            let start = current ?? 0
            if let window = try? await api.getQueue(.with {
                $0.offset = start
                $0.limit = 200
            }) {
                items = window.items
            }
        }
    }

    private func header(_ title: LocalizedStringKey) -> some View {
        Text(title)
            .font(.headline)
            .foregroundStyle(.primary)
            .textCase(nil)
    }

    @ViewBuilder
    private func menu(for indexes: Set<UInt32>) -> some View {
        if indexes.count == 1, let index = indexes.first, let item = items.first(where: { $0.index == index }) {
            Button("Play", systemImage: "play") { daemon.jump(to: index) }
            Button("Remove from Queue", systemImage: "minus.circle") { remove([index]) }
            Divider()
            TrackMenu(track: item.track) { daemon.jump(to: index) }
        } else if indexes.count > 1 {
            Button("Remove \(counted(indexes.count, "song")) from Queue", systemImage: "minus.circle") { remove(Array(indexes)) }
        }
    }

    private func remove(_ indexes: [UInt32]) {
        daemon.removeFromQueue(indexes)
        items.removeAll { indexes.contains($0.index) }
        selection = []
    }

    private func move(_ upcoming: [Kopuz_V1_QueueItem], from offsets: IndexSet, to destination: Int) {
        guard let first = offsets.first else { return }
        let from = upcoming[first].index
        let to: UInt32 = destination >= upcoming.count
            ? (upcoming.last?.index ?? from)
            : upcoming[destination > first ? destination - 1 : destination].index
        guard from != to else { return }
        daemon.editQueue(.move(.with {
            $0.from = from
            $0.to = to
        }))
        var reordered = upcoming
        reordered.move(fromOffsets: offsets, toOffset: destination)
        items = items.filter { $0.index == current } + reordered
    }
}

private struct QueueRow: View {
    let track: Track
    let current: Bool
    @State private var hovering = false

    var body: some View {
        HStack(spacing: 10) {
            Artwork(ref: track.hasArtwork ? track.artwork : nil)
                .cover(40, radius: 5)
            VStack(alignment: .leading, spacing: 1) {
                Text(track.title)
                    .fontWeight(current ? .semibold : .regular)
                    .lineLimit(1)
                Text(track.artist)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .help("\(track.title)\n\(track.artist)")
        }
        .padding(.vertical, 3)
        .contentShape(.rect)
        .background {
            // Bleeds into the list's row inset so it lines up with the selection highlight.
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(.quaternary.opacity(hovering ? 1 : 0))
                .padding(.horizontal, -6)
                .padding(.vertical, -2)
        }
        .onHover { hovering = $0 }
    }
}

/// Synced lyrics follow the playhead and scroll the current line to the middle; a click on a line
/// seeks there. Plain lyrics show as text.
struct LyricsPane: View {
    private var daemon: Daemon { .shared }
    var large = false
    @State private var lyrics: Kopuz_V1_Lyrics?
    @State private var loading = false

    var body: some View {
        Group {
            if let lyrics, !lyrics.synced.isEmpty {
                synced(lyrics.synced)
            } else if let lyrics, lyrics.hasPlain, !lyrics.plain.isEmpty {
                ScrollView {
                    Text(lyrics.plain)
                        .font(.system(size: large ? 26 : 17, weight: .semibold))
                        .lineSpacing(large ? 10 : 7)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, large ? 24 : 20)
                        .padding(.vertical, 28)
                }
                .scrollIndicators(.never)
            } else if loading {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ContentUnavailableView(
                    "No Lyrics",
                    systemImage: "quote.bubble",
                    description: daemon.track == nil
                        ? Text("Play a song to see its lyrics.")
                        : Text("Lyrics aren't available for this song.")
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: daemon.track?.key) {
            lyrics = nil
            guard let key = daemon.track?.key, let api = daemon.api else { return }
            loading = true
            lyrics = try? await api.getLyrics(.with { $0.key = key })
            loading = false
        }
    }

    private func synced(_ lines: [Kopuz_V1_LyricLine]) -> some View {
        SyncedLyrics(lines: lines, large: large)
    }
}

/// The lines of synced lyrics. A tiny clock view follows the playhead and only moves `active`
/// when the line changes, so the text itself is laid out once per line instead of every tick.
private struct SyncedLyrics: View {
    private var daemon: Daemon { .shared }
    let lines: [Kopuz_V1_LyricLine]
    let large: Bool
    @State private var active: Int?
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    /// How far the speakers lag the daemon's clock, as the lyrics settings say to count it.
    private var delay: TimeInterval {
        let config = Preferences.shared.config
        if config.lyricsOffsetAuto {
            return daemon.state.hasOutputLatencyMs ? Double(daemon.state.outputLatencyMs) / 1000 : 0
        }
        return Double(config.lyricsOffsetMs) / 1000
    }

    var body: some View {
        GeometryReader { geometry in
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: large ? 26 : 20) {
                        ForEach(Array(lines.enumerated()), id: \.offset) { index, line in
                            VStack(alignment: .leading, spacing: 4) {
                                Text(line.text.isEmpty ? "\u{266A}" : line.text)
                                    .font(.system(size: large ? 32 : 22, weight: .bold))
                                    .lineSpacing(2)
                                if line.hasRomanized, !line.romanized.isEmpty {
                                    Text(line.romanized)
                                        .font(large ? .title3.weight(.medium) : .callout.weight(.medium))
                                }
                            }
                            .foregroundStyle(index == active ? AnyShapeStyle(.primary) : AnyShapeStyle(.primary.opacity(0.28)))
                            .blur(radius: large && !reduceMotion ? blur(index) : 0)
                            .scaleEffect(index == active || reduceMotion ? 1 : 0.97, anchor: .leading)
                            .animation(reduceMotion ? nil : .smooth(duration: 0.35), value: active)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(.rect)
                            .onTapGesture { daemon.seek(to: Double(line.startMs) / 1000 + delay) }
                            .id(index)
                        }
                    }
                    .padding(.horizontal, large ? 24 : 20)
                    // Enough room above the first line and below the last for either to reach the middle.
                    .padding(.vertical, max(geometry.size.height / 2 - 40, 40))
                }
                .scrollIndicators(.never)
                .mask {
                    VStack(spacing: 0) {
                        LinearGradient(colors: [.black.opacity(0), .black], startPoint: .top, endPoint: .bottom)
                            .frame(height: 56)
                        Color.black
                        LinearGradient(colors: [.black, .black.opacity(0)], startPoint: .top, endPoint: .bottom)
                            .frame(height: 72)
                    }
                }
                .background {
                    TimelineView(.animation(minimumInterval: 0.2, paused: !daemon.playing)) { _ in
                        let now = UInt64(max(0, daemon.position() - delay) * 1000)
                        let line = lines.lastIndex { $0.startMs <= now }
                        Color.clear
                            .onChange(of: line, initial: true) { _, line in active = line }
                    }
                }
                .onChange(of: active, initial: true) { old, active in
                    guard let active else { return }
                    if old == nil || reduceMotion {
                        proxy.scrollTo(active, anchor: .center)
                    } else {
                        withAnimation(.smooth(duration: 0.5)) {
                            proxy.scrollTo(active, anchor: .center)
                        }
                    }
                }
            }
        }
    }

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    /// Lines further from the current one soften, the way Music's full-screen lyrics fall off.
    private func blur(_ index: Int) -> CGFloat {
        guard let active else { return 0 }
        return CGFloat(min(abs(index - active), 4)) * 0.6
    }
}
