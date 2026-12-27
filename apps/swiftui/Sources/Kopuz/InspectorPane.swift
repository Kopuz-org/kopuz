import KopuzProto
import SwiftUI

struct InspectorPane: View {
    private var shell: Shell { .shared }
    @Environment(\.windowIsFullScreen) private var fullScreen

    var body: some View {
        let hasPanels = !Plugins.shared.panels(for: .nowPlaying).isEmpty
        let activePane = shell.pane == .panels && !hasPanels ? .queue : shell.pane
        Group {
            switch activePane {
            case .queue: QueuePane { switcher }
            case .lyrics: LyricsPane().topBar { switcher }
            case .panels:
                Group {
                    if let key = Daemon.shared.track?.key {
                        ScrollView {
                            VStack(alignment: .leading, spacing: 18) {
                                PluginPanels(place: .nowPlaying, target: .trackKey(key), compact: true)
                            }
                            .padding(.vertical, 12)
                        }
                    } else {
                        ContentUnavailableView("Not Playing", systemImage: "puzzlepiece.extension")
                    }
                }
                .topBar { switcher }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }

    private var switcher: some View {
        let hasPanels = !Plugins.shared.panels(for: .nowPlaying).isEmpty
        let selection = Binding<Pane>(
            get: { shell.pane == .panels && !hasPanels ? .queue : shell.pane },
            set: { shell.pane = $0 }
        )
        return Picker("Pane", selection: selection) {
            ForEach(Pane.allCases.filter { $0 != .panels || hasPanels }) { pane in
                Text(pane.title).tag(pane)
            }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .controlSize(.regular)
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .padding(.top, fullScreen ? 16 : 0)
        // A bar holding only the segmented control, an AppKit view, gets no scroll edge effect:
        // the system forms one only under a bar with SwiftUI text in it.
        .background { Text(verbatim: " ").accessibilityHidden(true) }
    }
}

/// The played songs behind a disclosure row, then what comes next: drag to reorder, delete or the
/// context menu to remove, and the header saves, shuffles or clears everything after the current
/// song. The pane reads a window of the queue and the footer grows it. `header` sits above the
/// History row in the same bar.
struct QueuePane<Header: View>: View {
    var floating = false
    @ViewBuilder var header: Header
    private var daemon: Daemon { .shared }
    @State private var items: [Kopuz_V1_QueueItem] = []
    @State private var selection: Set<UInt32> = []
    @State private var limit = Self.page
    @State private var followedIndex: UInt32?
    @AppStorage("queue.history") private var showsHistory = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private enum Anchor: Hashable { case now, next }

    private var current: UInt32? { daemon.queueIndex }
    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }
    /// How many played songs the pane reads back.
    private static var historyWindow: UInt32 { 100 }
    /// How many upcoming songs the pane reads at first, and how many more each Load More adds.
    private static var page: UInt32 { 200 }

    var body: some View {
        let position = current ?? 0
        let nowPlaying = current.flatMap { pos in items.first { $0.index == pos } }
        let upcoming = items.filter { current == nil ? true : $0.index > position }
        let history = current == nil ? [] : items.filter { $0.index < position }
        let remaining = current.map { daemon.queueLength > $0 + 1 ? daemon.queueLength - $0 - 1 : 0 } ?? daemon.queueLength
        let hasTopBar = Header.self != EmptyView.self || !history.isEmpty
        queue(nowPlaying: nowPlaying, upcoming: upcoming, history: history, position: position, remaining: remaining)
            .modifier(OptionalBar(edge: .top, shown: hasTopBar, floating: floating) {
                VStack(spacing: 0) {
                    header
                    if !history.isEmpty {
                        historyHeader(played: position)
                            .padding(.horizontal, 18)
                            .padding(.vertical, 4)
                    }
                }
            })
        // Rows are selected by queue index, and a queue that was replaced or edited elsewhere puts
        // other songs at those indexes.
        .onChange(of: "\(daemon.queueRevision)-\(daemon.queueEpoch)") { selection = [] }
        .task(id: "\(daemon.queueRevision)-\(daemon.queueEpoch)-\(current.map(String.init) ?? "")-\(limit)") {
            guard let api = daemon.api else { return }
            let start = current ?? 0
            let from = start > Self.historyWindow ? start - Self.historyWindow : 0
            if let window = try? await api.getQueue(.with {
                $0.offset = from
                $0.limit = limit + (start - from) + (current == nil ? 0 : 1)
            }) {
                items = window.items
            }
        }
    }

    private func queue(
        nowPlaying: Kopuz_V1_QueueItem?,
        upcoming: [Kopuz_V1_QueueItem],
        history: [Kopuz_V1_QueueItem],
        position: UInt32,
        remaining: UInt32
    ) -> some View {
        let completelyEmpty = daemon.track == nil && upcoming.isEmpty && history.isEmpty
        let anchor: Anchor = nowPlaying != nil ? .now : .next
        return ScrollViewReader { proxy in
            List(selection: $selection) {
                if showsHistory {
                    ForEach(history, id: \.index) { item in
                        QueueRow(track: item.track)
                            .opacity(0.6)
                    }
                }
                if let nowPlaying {
                    Text(fluent("queue_now"))
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(.primary)
                        .frame(minHeight: 24, alignment: .leading)
                        .listRowSeparator(.hidden)
                        .selectionDisabled()
                        .id(Anchor.now)
                    QueueRow(track: nowPlaying.track, current: true)
                        .selectionDisabled()
                        .contextMenu { TrackMenu(track: nowPlaying.track, play: nil) }
                }
                if !completelyEmpty {
                    // A row, not a section header: the list pins a header on a band of its own, which
                    // cuts the fade under the bars above it short.
                    upcomingHeader(upcoming, remaining: remaining)
                        .listRowSeparator(.hidden)
                        .selectionDisabled()
                        .id(Anchor.next)
                    Group {
                        if upcoming.isEmpty {
                            Text("No Songs Up Next")
                                .font(.system(size: 13))
                                .foregroundStyle(.secondary)
                                .padding(.vertical, 6)
                                .selectionDisabled()
                        }
                        ForEach(upcoming, id: \.index) { item in
                            QueueRow(track: item.track)
                        }
                        .onMove { from, to in move(upcoming, from: from, to: to) }
                        .onDelete { offsets in remove(offsets.map { upcoming[$0].index }) }
                        .dropDestination(for: String.self) { keys, offset in
                            insert(keys, at: offset < upcoming.count ? upcoming[offset].index : (upcoming.last?.index ?? position) + 1)
                        }
                    }
                }
            }
            .listStyle(.inset)
            .scrollContentBackground(.hidden)
            .onAppear {
                if !items.isEmpty {
                    followedIndex = current
                    scroll(proxy, to: anchor, placement: .top, animated: false)
                }
            }
            .onChange(of: "\(current.map(String.init) ?? "")-\(items.first?.index ?? 0)-\(items.count)") { _, _ in
                guard !items.isEmpty else {
                    followedIndex = nil
                    return
                }
                guard current == nil || nowPlaying != nil else { return }
                let initial = followedIndex == nil
                if initial || followedIndex != current {
                    followedIndex = current
                    scroll(proxy, to: anchor, placement: .top, animated: !initial)
                }
            }
            .onChange(of: showsHistory) { _, expanded in
                guard !items.isEmpty else { return }
                // Opening History reveals the most recently played songs right above Now Playing
                // instead of jumping back to the oldest song at the top of the list.
                scroll(proxy, to: anchor, placement: expanded ? .center : .top, animated: true)
            }
            // The queue arrives into a new list: AppKit re-enters its own row layout, with a
            // warning, when a list on screen takes in this many rows at once.
            .id(items.isEmpty)
            .modifier(OptionalBar(edge: .bottom, shown: remaining > upcoming.count, floating: floating) {
                footer(shown: upcoming.count, of: remaining)
            })
            .overlay {
                if completelyEmpty {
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
            .dropDestination(for: String.self) { keys, _ in
                insert(keys, at: (upcoming.last?.index ?? position) + 1)
                return !keys.isEmpty
            }
        }
    }

    private func scroll(_ proxy: ScrollViewProxy, to target: Anchor, placement: UnitPoint, animated: Bool) {
        DispatchQueue.main.async {
            if animated && !reduceMotion {
                withAnimation(.smooth(duration: 0.25)) {
                    proxy.scrollTo(target, anchor: placement)
                }
            } else {
                proxy.scrollTo(target, anchor: placement)
            }
        }
    }

    private func historyHeader(played: UInt32) -> some View {
        Button {
            withAnimation(.snappy(duration: 0.2)) { showsHistory.toggle() }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: "clock")
                    .foregroundStyle(.secondary)
                Text(fluent("queue_history"))
                    .foregroundStyle(.primary)
                    .lineLimit(1)
                Text(played.formatted())
                    .font(.system(size: 12).monospacedDigit())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
                Spacer(minLength: 4)
                Image(systemName: "chevron.right")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .rotationEffect(.degrees(showsHistory ? 90 : 0))
            }
            .font(.system(size: 13))
            .textCase(nil)
            .frame(minHeight: 28)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityValue(showsHistory ? "Expanded" : "Collapsed")
    }

    private func upcomingHeader(_ upcoming: [Kopuz_V1_QueueItem], remaining: UInt32) -> some View {
        HStack(spacing: 6) {
            Text("Playing Next")
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(.primary)
                .lineLimit(1)
            if remaining > 0 {
                Text(remaining.formatted())
                    .font(.system(size: 12).monospacedDigit())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
            }
            Spacer(minLength: 4)
            Group {
                if daemon.track != nil, daemon.capabilities.playlists != .none {
                    Button(fluent("save_queue_as_playlist"), systemImage: "text.badge.plus") { save() }
                        .help(fluent("save_queue_as_playlist"))
                }
                Button("Shuffle Up Next", systemImage: "shuffle") { daemon.editQueue(.shuffleUpcoming(.init())) }
                    .help("Shuffle Up Next")
                    .disabled(upcoming.count < 2)
                Button("Clear Up Next", systemImage: "trash") { clear() }
                    .help("Clear Up Next")
                    .disabled(upcoming.isEmpty)
                if daemon.capabilities.mixRadio, !items.isEmpty {
                    Menu {
                        Button("Start a Mix from the Queue", systemImage: "dot.radiowaves.left.and.right") {
                            daemon.play(.with { $0.mixRadio = .with { $0.keys = items.map(\.track.key) } })
                        }
                    } label: {
                        Image(systemName: "ellipsis")
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .help("Queue Actions")
                }
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
            .font(.system(size: 12, weight: .medium))
            .foregroundStyle(.secondary)
        }
        .textCase(nil)
        .frame(minHeight: 28)
    }

    private func footer(shown: Int, of total: UInt32) -> some View {
        HStack {
            Text("Showing \(shown.formatted()) of \(total.formatted())")
                .font(.system(size: 12).monospacedDigit())
                .foregroundStyle(.secondary)
                .lineLimit(1)
            Spacer(minLength: 8)
            Button("Load More") { limit += Self.page }
                .buttonStyle(.borderless)
                .font(.system(size: 12, weight: .medium))
                .lineLimit(1)
        }
        .padding(.horizontal, 18)
        .frame(height: 36)
    }

    @ViewBuilder
    private func menu(for indexes: Set<UInt32>) -> some View {
        let picked = items.filter { indexes.contains($0.index) }
        if picked.count == 1, let index = picked.first?.index, let item = picked.first {
            let last = items.map(\.index).max() ?? index
            TrackMenu(track: item.track, play: { daemon.jump(to: index) }, edits: RowEdits(
                moveUp: index > 0 && index != current.map({ $0 + 1 }) ? { shift(index, to: index - 1) } : nil,
                moveDown: index < last ? { shift(index, to: index + 1) } : nil,
                remove: { remove([index]) },
                removeTitle: "Remove from Queue"
            ))
        } else if !picked.isEmpty {
            TrackMenu(tracks: picked.map(\.track), edits: RowEdits(
                remove: { remove(picked.map(\.index)) },
                removeTitle: "Remove from Queue"
            ))
        }
    }

    private func shift(_ from: UInt32, to: UInt32) {
        daemon.editQueue(.move(.with {
            $0.from = from
            $0.to = to
        }))
    }

    private func remove(_ indexes: [UInt32]) {
        let removed = items.filter { indexes.contains($0.index) }.sorted { $0.index < $1.index }
        daemon.removeFromQueue(indexes)
        items.removeAll { indexes.contains($0.index) }
        selection = []
        guard let first = removed.first else { return }
        let what = removed.count == 1 ? first.track.title : counted(removed.count, "song")
        daemon.raise(Notice(level: .info, text: String(localized: "Removed \(what) from Queue")) { [daemon] in
            // Lowest index first, so each song lands back where it was.
            daemon.editQueue(removed.map { item in
                .insert(.with {
                    $0.index = item.index
                    $0.keys = [item.track.key]
                })
            })
        })
    }

    /// Songs dragged in land at `index`, or simply play when there is no queue to put them in.
    private func insert(_ keys: [String], at index: UInt32) {
        guard !keys.isEmpty else { return }
        if daemon.track == nil {
            daemon.play(.with { $0.tracks = .with { $0.keys = keys } })
        } else {
            daemon.editQueue(.insert(.with {
                $0.index = index
                $0.keys = keys
            }))
        }
    }

    /// The whole queue, played songs included, as the songs of a new playlist.
    private func save() {
        Task {
            guard let queue = await daemon.perform({ try await $0.getQueueSnapshot(.init()) }) else { return }
            let order = queue.shuffleOrder.count == queue.items.count ? queue.shuffleOrder.map(Int.init) : Array(queue.items.indices)
            // Play order maps back to listing order, so the playlist reads as the queue was built.
            var tracks = queue.items
            for (at, row) in order.enumerated() where tracks.indices.contains(row) { tracks[row] = queue.items[at] }
            Shell.shared.prompt = .newPlaylist(tracks)
        }
    }

    /// Undo needs every song that goes, and the pane may have loaded only the first of them.
    private func clear() {
        Task {
            guard let queue = await daemon.perform({ try await $0.getQueueSnapshot(.init()) }) else { return }
            let keys = queue.items.dropFirst(queue.hasPosition ? Int(queue.position) + 1 : 0).map(\.key)
            guard await daemon.perform({ try await $0.editQueue(.with { $0.clearUpcoming_p = .init() }) }) != nil else { return }
            daemon.raise(Notice(level: .info, text: String(localized: "Cleared Up Next")) { [daemon] in
                daemon.editQueue(.replaceUpcoming(.with { $0.keys = keys }))
            })
        }
    }

    private func move(_ upcoming: [Kopuz_V1_QueueItem], from offsets: IndexSet, to destination: Int) {
        guard let base = upcoming.first?.index else { return }
        let moves = Daemon.queueMoves(offsets, to: destination, base: base)
        guard !moves.isEmpty else { return }
        daemon.editQueue(moves.map { .move($0) })
        var reordered = upcoming
        reordered.move(fromOffsets: offsets, toOffset: destination)
        items = items.filter { $0.index <= (current ?? 0) && current != nil } + reordered
    }
}

extension QueuePane where Header == EmptyView {
    init(floating: Bool = false) {
        self.floating = floating
        header = EmptyView()
    }
}

private struct OptionalBar<Bar: View>: ViewModifier {
    let edge: VerticalEdge
    let shown: Bool
    let floating: Bool
    @ViewBuilder var bar: () -> Bar

    @ViewBuilder
    func body(content: Content) -> some View {
        if !shown {
            content
        } else if floating {
            if #available(macOS 26.0, *) {
                content.safeAreaBar(edge: edge, spacing: 0, content: bar)
            } else {
                content.safeAreaInset(edge: edge, spacing: 0, content: bar)
            }
        } else if edge == .top {
            content.topBar(bar)
        } else {
            content.bottomBar(bar)
        }
    }
}

private struct QueueRow: View {
    let track: Track
    var current = false
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    var body: some View {
        HStack(spacing: 10) {
            Artwork(ref: track.hasArtwork ? track.artwork : nil)
                .overlay {
                    if current {
                        Color.black.opacity(0.35)
                        Image(systemName: "waveform")
                            .font(.system(size: 13, weight: .semibold))
                            .symbolEffect(.variableColor.iterative.dimInactiveLayers.nonReversing, isActive: Daemon.shared.playing && !reduceMotion)
                            .foregroundStyle(.white)
                    }
                }
                .cover(36, radius: 5)
            VStack(alignment: .leading, spacing: 1) {
                Text(track.title)
                    .font(.system(size: 13, weight: current ? .semibold : .regular))
                    .foregroundStyle(current ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
                    .lineLimit(1)
                Text(track.artist)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .help("\(track.title)\n\(track.artist)")
            Text(track.durationText)
                .font(.system(size: 12).monospacedDigit())
                .foregroundStyle(.secondary)
        }
        // The list adds about 2 points above and below, which brings the row to 44.
        .frame(height: 40)
        .contentShape(.rect)
        .background {
            // Bleeds into the list's row inset so it lines up with the selection highlight.
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(.quaternary.opacity(hovering ? 1 : 0))
                .padding(.horizontal, -6)
                .padding(.vertical, -2)
        }
        .scrollQuietHover($hovering)
        .onDisappear { hovering = false }
        .listRowSeparator(.hidden)
    }
}

/// Lyrics the way Music sets them: large bold lines, the current one bright and every other one
/// dimmed and softened. Synced lyrics follow the playhead and a click on a line seeks there;
/// plain lyrics read as one block of the same type.
struct LyricsPane: View {
    static func transitionDuration(for index: Int, in lines: [Kopuz_V1_LyricLine]) -> TimeInterval {
        guard lines.indices.contains(index + 1) else { return 0.35 }
        let start = index < 0 ? 0 : Double(lines[index].startMs)
        let gap = Double(lines[index + 1].startMs) - start
        return min(0.35, max(0, gap / 2000))
    }

    /// Seconds until the first line after `time` starts, or nil past the last one.
    static func wait(at time: TimeInterval, in lines: [Kopuz_V1_LyricLine], speed: Double) -> TimeInterval? {
        let now = UInt64(max(0, time) * 1000)
        guard let next = lines.first(where: { $0.startMs > now }) else { return nil }
        return max(0.002, (Double(next.startMs) / 1000 - time) / speed)
    }

    private var daemon: Daemon { .shared }
    var large = false
    @State private var lyrics: Kopuz_V1_Lyrics?
    @State private var loading = false
    @State private var failed = false
    @State private var attempt = 0

    private struct Load: Hashable {
        let key: String?
        let connected: Bool
        let attempt: Int
    }

    /// The last song's lyrics, so a pane that opens shows them on its first frame and travels in
    /// with Now Playing or the inspector instead of popping in after the fetch.
    @MainActor private static var cache: (key: String, lyrics: Kopuz_V1_Lyrics?)?

    init(large: Bool = false) {
        self.large = large
        if let cache = Self.cache, cache.key == Daemon.shared.track?.key {
            _lyrics = State(initialValue: cache.lyrics)
        }
    }

    var body: some View {
        Group {
            if let lyrics, !lyrics.synced.isEmpty {
                SyncedLyrics(lines: lyrics.synced, large: large)
                    .id(daemon.track?.key)
            } else if let lyrics, lyrics.hasPlain, !lyrics.plain.isEmpty {
                ScrollView {
                    Text(lyrics.plain)
                        .font(LyricsType.font(large: large))
                        .lineSpacing(large ? 12 : 8)
                        .foregroundStyle(.primary.opacity(0.92))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, LyricsType.inset(large: large))
                        .padding(.top, 64)
                        .padding(.bottom, 88)
                }
                .scrollIndicators(.never)
                .lyricsEdgeFade()
            } else if loading {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if failed {
                ContentUnavailableView {
                    Label("No Lyrics", systemImage: "quote.bubble")
                } description: {
                    Text("Lyrics couldn’t be loaded.")
                } actions: {
                    Button("Try Again") { attempt += 1 }
                }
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
        .task(id: Load(key: daemon.track?.key, connected: daemon.connected, attempt: attempt)) {
            failed = false
            guard let key = daemon.track?.key, let api = daemon.api else {
                loading = false
                lyrics = nil
                return
            }
            if let cache = Self.cache, cache.key == key {
                loading = false
                lyrics = cache.lyrics
                return
            }
            lyrics = nil
            loading = true
            let fetched = try? await api.getLyrics(.with { $0.key = key })
            guard !Task.isCancelled else { return }
            loading = false
            lyrics = fetched
            failed = fetched == nil
            if fetched != nil { Self.cache = (key, fetched) }
        }
    }
}

/// Large lyrics live in Now Playing; the others in the inspector, whose content stays alive
/// while it is closed and so has to stop following the playhead on its own.
@MainActor
private func lyricsInView(large: Bool) -> Bool {
    let shell = Shell.shared
    return large ? shell.onScreen : shell.inspector && shell.barInView
}

private enum LyricsType {
    static func font(large: Bool) -> Font {
        .system(size: large ? 34 : 22, weight: .bold)
    }

    static func inset(large: Bool) -> CGFloat {
        large ? 14 : 12
    }
}

private extension View {
    /// Lines fade out at the top and bottom of the column rather than cut off at its edges.
    func lyricsEdgeFade() -> some View {
        mask {
            VStack(spacing: 0) {
                LinearGradient(colors: [.black.opacity(0), .black], startPoint: .top, endPoint: .bottom)
                    .frame(height: 64)
                Color.black
                LinearGradient(colors: [.black, .black.opacity(0)], startPoint: .top, endPoint: .bottom)
                    .frame(height: 88)
            }
        }
    }
}

/// Moves `active` to the line at the playhead, waking only when the next line starts.
private struct LineClock: View {
    private struct Run: Equatable {
        let anchor: Kopuz_V1_PositionAnchor
        let speed: Double
        let delay: TimeInterval
        let running: Bool
    }

    private var daemon: Daemon { .shared }
    let lines: [Kopuz_V1_LyricLine]
    let delay: TimeInterval
    let inView: Bool
    let line: (TimeInterval) -> Int?
    @Binding var active: Int?

    var body: some View {
        let run = Run(anchor: daemon.anchor, speed: daemon.speed, delay: delay, running: daemon.advancing && inView)
        Color.clear.task(id: run) {
            while !Task.isCancelled {
                let position = daemon.position()
                let current = line(position)
                if current != active { active = current }
                guard run.running,
                      let wait = LyricsPane.wait(at: position - delay, in: lines, speed: run.speed) else { return }
                try? await Task.sleep(for: .seconds(wait), tolerance: .milliseconds(5))
            }
        }
    }
}

/// The lines of synced lyrics. A tiny clock view follows the playhead and only moves `active`
/// when the line changes, so the lines are laid out once per line change instead of every tick.
/// While the pointer is over the lyrics or they are being scrolled, every line is sharp so it
/// can be read and clicked, and the column stops following the playhead until a moment after.
private struct SyncedLyrics: View {
    private var daemon: Daemon { .shared }
    let lines: [Kopuz_V1_LyricLine]
    let large: Bool
    @State private var active: Int?
    /// Off until the column has scrolled to the current line, so it is never seen getting there.
    @State private var placed = false
    @State private var detached = false
    @State private var hovering = false
    @State private var scrolling = false
    /// Stays on a moment after the pointer leaves or the scroll settles, so the blur does not
    /// snap back while the eye is still on a line.
    @State private var browsing = false
    @State private var height: CGFloat = 0
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    /// How far the speakers lag the daemon's clock, as the lyrics settings say to count it.
    private var delay: TimeInterval {
        let config = Preferences.shared.config
        if config.lyricsOffsetAuto {
            return daemon.state.hasOutputLatencyMs ? Double(daemon.state.outputLatencyMs) / 1000 : 0
        }
        return Double(config.lyricsOffsetMs) / 1000
    }

    private var inView: Bool { lyricsInView(large: large) }

    /// The song opens on a gap long enough to show the waiting dots above the first line.
    private var intro: Bool { (lines.first?.startMs ?? 0) >= 3000 }

    init(lines: [Kopuz_V1_LyricLine], large: Bool) {
        self.lines = lines
        self.large = large
        _active = State(initialValue: line(at: Daemon.shared.position()))
    }

    private func line(at position: TimeInterval) -> Int? {
        let now = UInt64(max(0, position - delay) * 1000)
        return lines.lastIndex { $0.startMs <= now } ?? (intro ? -1 : nil)
    }

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: large ? 30 : 22) {
                    if intro {
                        LyricLineView(
                            line: nil,
                            large: large,
                            style: style(-1),
                            seek: {
                                guard daemon.track?.seekable != false else { return }
                                daemon.seek(to: 0)
                            }
                        )
                        .id(-1)
                    }
                    ForEach(lines.indices, id: \.self) { index in
                        LyricLineView(
                            line: lines[index],
                            large: large,
                            style: style(index),
                            delay: delay,
                            seek: {
                                guard daemon.track?.seekable != false else { return }
                                daemon.seek(to: Double(lines[index].startMs) / 1000 + delay)
                            }
                        )
                        .id(index)
                    }
                }
                .padding(.horizontal, LyricsType.inset(large: large))
                // Room above the first line and below the last for either to reach the anchor.
                .padding(.top, max(height * Self.anchor - 20, 40))
                .padding(.bottom, max(height * (1 - Self.anchor), 40))
            }
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
            .scrollIndicators(.never)
            .lyricsEdgeFade()
            .opacity(placed ? 1 : 0)
            .onAppear {
                follow(proxy, animated: false)
                // The scroll lands on the next pass; the lines fade in with the opening
                // Now Playing or inspector once they sit where they belong.
                DispatchQueue.main.async {
                    withAnimation(NowPlayingView.motion(reduced: reduceMotion)) { placed = true }
                }
            }
            .onHover { inside in
                hovering = inside
                if inside { browsing = true }
            }
            .onScrollPhaseChange { _, phase in
                scrolling = phase == .tracking || phase == .interacting || phase == .decelerating
                if scrolling {
                    browsing = true
                    detached = true
                }
            }
            .task(id: hovering || scrolling) {
                guard !hovering, !scrolling, browsing else { return }
                try? await Task.sleep(for: .seconds(0.6))
                guard !Task.isCancelled else { return }
                browsing = false
                guard detached else { return }
                detached = false
                follow(proxy, animated: true)
            }
            .background {
                LineClock(lines: lines, delay: delay, inView: inView, line: line(at:), active: $active)
            }
            .onChange(of: active) { old, new in
                guard !detached else { return }
                // A line or two glides; a longer way (a seek, or a pane coming back after the
                // song moved on while it was hidden) lands at once.
                let near = old.flatMap { old in new.map { abs($0 - old) <= 2 } } ?? false
                follow(proxy, animated: near && inView)
            }
        }
    }

    /// The active line sits about a third of the way down, as in Music.
    private static let anchor: CGFloat = 0.34

    private func follow(_ proxy: ScrollViewProxy, animated: Bool) {
        guard let active else { return }
        let target = UnitPoint(x: 0, y: Self.anchor)
        if !animated || reduceMotion {
            proxy.scrollTo(active, anchor: target)
        } else {
            withAnimation(.smooth(duration: LyricsPane.transitionDuration(for: active, in: lines))) {
                proxy.scrollTo(active, anchor: target)
            }
        }
    }

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    /// Opacity and blur for the line at `index`: sharp and bright when current, otherwise dimmed
    /// and blurred about a point per line of distance, passed lines dimmer than coming ones.
    private func style(_ index: Int) -> LyricLineView.Style {
        guard let active else {
            return .init(current: false, browsing: browsing, opacity: 0.42, blur: 0)
        }
        if index == active { return .init(current: true, browsing: browsing, opacity: 1, blur: 0) }
        let distance = abs(index - active)
        let passed = index < active
        let opacity = browsing ? (passed ? 0.5 : 0.6) : (passed ? 0.22 : max(0.42 - Double(distance - 1) * 0.04, 0.24))
        let config = Preferences.shared.config
        let strength = CGFloat(config.lyricsDepthBlurStrength) / 100
        let blur = browsing || reduceMotion || !config.lyricsDepthBlur ? 0
            : min(CGFloat(distance), large ? 7 : 5) * (large ? 1 : 0.8) * strength
        return .init(current: false, browsing: browsing, opacity: opacity, blur: blur)
    }
}

/// When a word or syllable of the current line is sung, in milliseconds.
struct SungSpan: TextAttribute, Equatable {
    let start: Double
    let end: Double
}

extension Kopuz_V1_LyricLine {
    /// Each chunk with the stretch it is sung over. The wire carries only starts, so a chunk
    /// lasts until the next one; the last runs to the line's end, and a held note or a pause
    /// before the next word is capped so the fill does not crawl.
    var sungSpans: [(text: String, span: SungSpan)] {
        chunks.indices.map { index in
            let start = Double(chunks[index].startMs)
            let next = index + 1 < chunks.count ? Double(chunks[index + 1].startMs)
                : hasEndMs ? Double(endMs) : start + 600
            return (chunks[index].text, SungSpan(start: start, end: min(max(next, start + 80), start + 2000)))
        }
    }

    /// The line's words, each tagged for `SungFill`.
    var sungText: Text {
        sungSpans.reduce(Text(verbatim: "")) { text, word in
            Text("\(text)\(Text(verbatim: word.text).customAttribute(word.span))")
        }
    }
}

/// Draws a line with the words not yet sung dimmed and the one being sung filling from its
/// leading edge, the fill's front feathered so it glides instead of stepping word by word.
struct SungFill: TextRenderer {
    /// The playhead in milliseconds, or nil to draw the line plain.
    var time: Double?
    var rightToLeft = false
    var opacity: Double = 1

    var animatableData: Double {
        get { opacity }
        set { opacity = newValue }
    }

    static let unsung = 0.38
    private static let feather: CGFloat = 10

    static func progress(_ span: SungSpan, at time: Double) -> Double {
        min(max((time - span.start) / (span.end - span.start), 0), 1)
    }

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        var bright = context
        bright.opacity *= opacity
        // The next line is already dim. Multiplying its fading opacity by the
        // unsung opacity makes it blink darker just as the first word starts.
        var dim = context
        dim.opacity *= Self.unsung
        for line in layout {
            for run in line {
                guard let time, let span = run[SungSpan.self] else {
                    bright.draw(run)
                    continue
                }
                let progress = Self.progress(span, at: time)
                if progress >= 1 {
                    bright.draw(run)
                    continue
                }
                dim.draw(run)
                guard progress > 0 else { continue }
                let bounds = run.typographicBounds.rect.insetBy(dx: -2, dy: -6)
                let front = rightToLeft ? bounds.maxX - bounds.width * progress : bounds.minX + bounds.width * progress
                let side: CGFloat = rightToLeft ? -1 : 1
                var lit = bright
                lit.clipToLayer { layer in
                    layer.fill(
                        Path(bounds),
                        with: .linearGradient(
                            Gradient(colors: [.white, .white.opacity(0)]),
                            startPoint: CGPoint(x: front - side * Self.feather / 2, y: 0),
                            endPoint: CGPoint(x: front + side * Self.feather / 2, y: 0)
                        )
                    )
                }
                lit.draw(run)
            }
        }
    }
}

private struct LyricLineView: View {
    struct Style: Equatable {
        var current: Bool
        var browsing: Bool
        var opacity: Double
        var blur: CGFloat
    }

    /// The line, or nil for the gap before the first one.
    let line: Kopuz_V1_LyricLine?
    let large: Bool
    let style: Style
    var delay: TimeInterval = 0
    let seek: () -> Void
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @Environment(\.layoutDirection) private var layoutDirection

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let line, !line.text.trimmingCharacters(in: .whitespaces).isEmpty {
                Group {
                    if Preferences.shared.config.preferWordSyncedLyrics, !line.chunks.isEmpty {
                        // One view whether the line is current or not, so becoming current
                        // animates instead of swapping the text. Every frame while it is sung.
                        let sung = style.current
                        let text = line.sungText
                        TimelineView(.animation(paused: !sung || !Daemon.shared.playing || !lyricsInView(large: large))) { _ in
                            text.textRenderer(SungFill(
                                time: sung ? max(0, Daemon.shared.position() - delay) * 1000 : nil,
                                rightToLeft: layoutDirection == .rightToLeft,
                                opacity: style.opacity
                            ))
                        }
                    } else {
                        Text(line.text).foregroundStyle(.primary.opacity(style.opacity))
                    }
                }
                .font(LyricsType.font(large: large))
                .lineSpacing(large ? 4 : 2)
                if line.hasRomanized, !line.romanized.isEmpty {
                    Text(line.romanized)
                        .foregroundStyle(.primary.opacity(style.opacity))
                        .font(large ? .title3.weight(.semibold) : .callout.weight(.semibold))
                }
            } else {
                PulsingDots(large: large, active: style.current)
                    .foregroundStyle(.primary.opacity(style.opacity))
            }
        }
        .blur(radius: style.blur)
        // Inside the line-change animation so that, when both change at once, browsing's
        // timing wins: sharpening for reading has to start the moment the pointer arrives.
        .animation(reduceMotion ? nil : style.browsing ? .easeOut(duration: 0.15) : .easeInOut(duration: 0.3), value: style.browsing)
        .animation(reduceMotion ? nil : .easeOut(duration: style.current ? 0.2 : 0.3), value: style)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background {
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(.primary.opacity(hovering ? 0.08 : 0))
        }
        .contentShape(.rect(cornerRadius: 12, style: .continuous))
        .padding(.horizontal, -10)
        .onTapGesture(perform: seek)
        .scrollQuietHover($hovering)
        .onDisappear { hovering = false }
        .animation(reduceMotion ? nil : .snappy(duration: 0.15), value: hovering)
    }

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }
}

/// Three dots that breathe while an instrumental gap plays, still when it is not the current one.
private struct PulsingDots: View {
    let large: Bool
    let active: Bool
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    var body: some View {
        let size: CGFloat = large ? 12 : 9
        TimelineView(.animation(minimumInterval: 1.0 / 30, paused: !pulsing)) { context in
            let t = context.date.timeIntervalSinceReferenceDate
            HStack(spacing: size * 0.7) {
                ForEach(0..<3) { index in
                    let phase = pulsing ? (sin(t * 3.2 - Double(index) * 0.7) + 1) / 2 : 1
                    Circle()
                        .frame(width: size, height: size)
                        .opacity(0.45 + phase * 0.55)
                        .scaleEffect(0.8 + phase * 0.25)
                }
            }
        }
        .frame(height: large ? 40 : 28, alignment: .leading)
        .accessibilityLabel("Instrumental")
    }

    private var pulsing: Bool {
        active && lyricsInView(large: large) && !(Preferences.shared.config.reduceAnimations || accessibilityReduceMotion)
    }
}
