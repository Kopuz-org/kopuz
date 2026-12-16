import KopuzProto
import SwiftUI

struct InspectorPane: View {
    private var shell: Shell { .shared }
    @Environment(\.windowIsFullScreen) private var fullScreen

    var body: some View {
        Group {
            switch shell.pane {
            case .queue: QueuePane { switcher }
            case .lyrics: LyricsPane().topBar { switcher }
            case .panels:
                Group {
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
                .topBar { switcher }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }

    private var switcher: some View {
        @Bindable var shell = shell
        return HStack {
            Picker("Pane", selection: $shell.pane) {
                ForEach(Pane.allCases.filter { $0 != .panels || !Plugins.shared.panels(for: .nowPlaying).isEmpty }) { pane in
                    Text(pane.title).tag(pane)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            Button("Close Inspector", systemImage: "xmark") { shell.inspector = false }
                .buttonStyle(.plain).labelStyle(.iconOnly)
        }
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

struct QueueContents {
    var items: [Kopuz_V1_QueueItem] = []
    var duration: UInt64 = 0

    init(_ items: [Kopuz_V1_QueueItem] = []) {
        self.items = items
        duration = items.reduce(0) { $0 + $1.track.durationMs }
    }

    mutating func move(_ from: UInt32, to: UInt32) {
        let start = Int(from), end = Int(to)
        guard items.indices.contains(start), items.indices.contains(end), start != end else { return }
        let item = items.remove(at: start)
        items.insert(item, at: end)
        for index in min(start, end)...max(start, end) { items[index].index = UInt32(index) }
    }

    mutating func remove(_ indexes: Set<UInt32>) {
        items.removeAll { indexes.contains($0.index) }
        for index in items.indices { items[index].index = UInt32(index) }
        duration = items.reduce(0) { $0 + $1.track.durationMs }
    }
}

struct QueuePane<Header: View>: View {
    @ViewBuilder var header: Header
    private var daemon: Daemon { .shared }
    @State private var contents = QueueContents()
    @State private var selection: Set<UInt32> = []
    @State private var following = true
    @State private var error: String?
    @State private var retry = 0
    @AppStorage("queue.classic") private var classic = false
    @AppStorage("queue.history") private var showsHistory = false
    private var current: UInt32? { daemon.queueIndex }
    private var items: [Kopuz_V1_QueueItem] { contents.items }
    private var radio: Bool {
        if case .radio = daemon.context?.kind { return true }
        return false
    }

    var body: some View {
        let position = Int(current ?? 0)
        let split = min(items.count, position + (current == nil ? 0 : 1))
        let upcoming = items[split...]
        let revision = "\(daemon.queueRevision)-\(daemon.queueEpoch)-\(retry)"
        ScrollViewReader { proxy in
            List(selection: $selection) {
                if classic {
                    rows(items[...])
                } else {
                    if showsHistory { rows(items.prefix(position)) }
                    if current != nil, items.indices.contains(position) {
                        Text("Now").font(.headline).selectionDisabled()
                        rows(items[position...position])
                    }
                    upcomingHeader(upcoming)
                        .listRowSeparator(.hidden).selectionDisabled()
                    if upcoming.isEmpty && !items.isEmpty {
                        Text("No Songs Up Next").foregroundStyle(.secondary).selectionDisabled()
                    }
                    rows(upcoming)
                }
            }
            .listStyle(.inset)
            .scrollContentBackground(.hidden)
            .topBar {
                VStack(spacing: 0) {
                    header
                    if !radio, !items.isEmpty {
                        HStack {
                            if let origin = Shell.shared.playingFrom {
                                Button(origin.name) { Shell.shared.open(origin.route) }
                                    .buttonStyle(.link).lineLimit(1).help("Playing from \(origin.name)")
                            }
                            Spacer(minLength: 4)
                            Button("\(split)/\(items.count) · \(Duration.seconds(Double(contents.duration) / 1000).clock)") {
                                follow(proxy)
                            }
                            .buttonStyle(.plain).monospacedDigit().help("Jump to Current Song")
                        }.font(.callout).padding(.horizontal, 12).padding(.vertical, 4)
                    }
                    if classic {
                        upcomingHeader(upcoming).padding(.horizontal, 12)
                    } else if position > 0 {
                        historyHeader(played: UInt32(position)).padding(.horizontal, 12).padding(.vertical, 4)
                    }
                }
            }
            .onScrollPhaseChange { _, phase in
                if phase == .interacting || phase == .tracking { following = false }
            }
            .overlay(alignment: .bottom) {
                if !following, current != nil {
                    Button("Follow", systemImage: "scope") { follow(proxy) }
                        .buttonStyle(.borderedProminent).padding()
                }
            }
            .overlay {
                if let error {
                    ContentUnavailableView {
                        Label("Couldn’t Load Queue", systemImage: "exclamationmark.triangle")
                    } description: { Text(error) } actions: { Button("Retry") { retry += 1 } }
                } else if daemon.queueLength == 0 && items.isEmpty {
                    ContentUnavailableView("Nothing Playing", systemImage: "list.bullet",
                                           description: Text("Songs you play or add to the queue show up here."))
                }
            }
            .contextMenu(forSelectionType: UInt32.self) { indexes in
                menu(for: indexes)
            } primaryAction: { indexes in
                if let index = indexes.first { daemon.jump(to: index) }
            }
            .onDeleteCommand { remove(Array(selection)) }
            .onKeyPress(keys: [.upArrow, .downArrow]) { key in
                guard key.modifiers.contains(.option), selection.count == 1, let index = selection.first else { return .ignored }
                let destination = Int(index) + (key.key == .upArrow ? -1 : 1)
                guard items.indices.contains(destination) else { return .handled }
                shift(index, to: UInt32(destination))
                return .handled
            }
            .dropDestination(for: SongDragPayload.self) { songs, _ in
                let keys = songs.flatMap(\.keys)
                insert(keys, at: UInt32(items.count))
                return !keys.isEmpty
            }
            .onChange(of: current) { if following { follow(proxy) } }
            .onChange(of: classic) { follow(proxy) }
            .task(id: revision) {
                await load()
                if !Task.isCancelled, following { follow(proxy) }
            }
        }
    }

    private func follow(_ proxy: ScrollViewProxy) {
        following = true
        if let current { proxy.scrollTo(current, anchor: classic ? .center : .top) }
    }

    private func load() async {
        guard let api = daemon.api else { return }
        error = nil
        do {
            var loaded: [Kopuz_V1_QueueItem] = []
            repeat {
                let offset = UInt32(loaded.count)
                let batch = try await api.getQueue(.with { $0.offset = offset; $0.limit = 500 })
                try Task.checkCancellation()
                loaded.append(contentsOf: batch.items)
                if loaded.count >= batch.total || batch.items.isEmpty { break }
            } while true
            let snapshot = QueueContents(loaded)
            selection = selection.filter { index in
                let at = Int(index)
                return loaded.indices.contains(at) && items.indices.contains(at) && loaded[at].track.key == items[at].track.key
            }
            contents = snapshot
        } catch { if !Task.isCancelled { self.error = Daemon.describe(error) } }
    }

    private func rows(_ entries: ArraySlice<Kopuz_V1_QueueItem>) -> some View {
        let covers = Preferences.shared.config.showRowImages
        let now = current
        let total = items.count
        let selected = selection
        return ForEach(entries, id: \.index) { item in
            QueueRow(track: item.track, index: item.index, count: total, current: now == item.index,
                     selected: selected.contains(item.index), covers: covers,
                     shift: { shift(item.index, to: $0) }, remove: { remove([item.index]) })
                .opacity(item.index < (now ?? 0) ? 0.6 : 1)
        }
        .onMove { from, to in
            guard let first = from.first else { return }
            let start = entries.startIndex
            let target = start + (to > first ? to - 1 : to)
            guard entries.indices.contains(target) else { return }
            shift(entries[start + first].index, to: entries[target].index)
        }
        .dropDestination(for: SongDragPayload.self) { songs, offset in
            insert(songs.flatMap(\.keys), at: UInt32(entries.startIndex + offset))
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
                Text(played.formatted())
                    .font(.system(size: 12).monospacedDigit())
                    .foregroundStyle(.secondary)
                Spacer()
                Image(systemName: "chevron.right")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .rotationEffect(.degrees(showsHistory ? 90 : 0))
            }
            .font(.system(size: 13))
            .textCase(nil)
            .frame(height: 28)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityValue(showsHistory ? "Expanded" : "Collapsed")
    }

    private func upcomingHeader(_ upcoming: ArraySlice<Kopuz_V1_QueueItem>) -> some View {
        let remaining = upcoming.count
        return HStack(spacing: 6) {
            Text(classic ? "Up Next" : "Playing Next")
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(.primary)
            if remaining > 0 {
                Text(remaining.formatted())
                    .font(.system(size: 12).monospacedDigit())
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Group {
                if daemon.track != nil, daemon.capabilities.playlists != .none {
                    Button(fluent("save_queue_as_playlist"), systemImage: "text.badge.plus") { save() }
                        .help(fluent("save_queue_as_playlist"))
                }
                Button("Shuffle Up Next", systemImage: "shuffle") { daemon.editQueue(.shuffleUpcoming(.init())) }
                    .help("Shuffle Up Next")
                    .disabled(upcoming.count < 2)
                Button("Clear Up Next", systemImage: "trash") { clear(Array(upcoming)) }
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
        .frame(height: 28)
    }

    @ViewBuilder
    private func menu(for indexes: Set<UInt32>) -> some View {
        let picked = items.filter { indexes.contains($0.index) }
        if picked.count == 1, let index = picked.first?.index, let item = picked.first {
            let last = items.map(\.index).max() ?? index
            TrackMenu(track: item.track, play: { daemon.jump(to: index) }, edits: RowEdits(
                moveUp: index > 0 ? { shift(index, to: index - 1) } : nil,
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
        guard from != to else { return }
        contents.move(from, to: to)
        selection = [to]
        daemon.editQueue(.move(.with {
            $0.from = from
            $0.to = to
        }))
    }

    private func remove(_ indexes: [UInt32]) {
        let removed = items.filter { indexes.contains($0.index) }.sorted { $0.index < $1.index }
        guard let first = removed.first else { return }
        contents.remove(Set(indexes))
        selection = []
        let what = removed.count == 1 ? first.track.title : counted(removed.count, "song")
        let undo = Notice(level: .info, text: String(localized: "Removed \(what) from Queue")) { [daemon] in
            daemon.editQueue(removed.map { item in
                .insert(.with { $0.index = item.index; $0.keys = [item.track.key] })
            })
        }
        daemon.editQueue(removed.reversed().map { item in
            .remove(.with { $0.index = item.index })
        }, success: undo)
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

    private func clear(_ upcoming: [Kopuz_V1_QueueItem]) {
        let keys = upcoming.map(\.track.key)
        contents.remove(Set(upcoming.map(\.index)))
        let undo = Notice(level: .info, text: String(localized: "Cleared Up Next")) { [daemon] in
            daemon.editQueue(.replaceUpcoming(.with { $0.keys = keys }))
        }
        daemon.editQueue(.clearUpcoming_p(.init()), success: undo)
    }

}

extension QueuePane where Header == EmptyView {
    init() { header = EmptyView() }
}

private struct QueueRow: View {
    let track: Track
    let index: UInt32
    let count: Int
    let current: Bool
    let selected: Bool
    let covers: Bool
    let shift: (UInt32) -> Void
    let remove: () -> Void
    @State private var hovering = false

    var body: some View {
        HStack(spacing: 10) {
            Group {
                if current { Image(systemName: "speaker.wave.2.fill").foregroundStyle(.tint).accessibilityLabel("Playing") }
                else { Text(String(index + 1)).font(.caption.monospacedDigit()).foregroundStyle(.secondary) }
            }.frame(minWidth: 18)
            if covers { Artwork(ref: track.hasArtwork ? track.artwork : nil).cover(36, radius: 5) }
            VStack(alignment: .leading, spacing: 1) {
                Text(track.title)
                    .font(.system(size: 13))
                    .lineLimit(1)
                Text(track.artist)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .help("\(track.title)\n\(track.artist)")
            if selected || hovering {
                HStack(spacing: 6) {
                    Button("Move Up", systemImage: "chevron.up") { if index > 0 { shift(index - 1) } }.disabled(index == 0)
                    Button("Move Down", systemImage: "chevron.down") { shift(index + 1) }.disabled(Int(index) + 1 >= count)
                    Button("Remove", systemImage: "minus.circle", action: remove)
                }.labelStyle(.iconOnly).buttonStyle(.borderless)
            } else {
                Text(track.durationText).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
            }
        }
        // The list adds about 2 points above and below, which brings the row to 44.
        .frame(height: 40)
        .contentShape(.rect)
        .background {
            // Bleeds into the list's row inset so it lines up with the selection highlight.
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(current ? Color.accentColor.opacity(0.13) : Color.primary.opacity(hovering ? 0.08 : 0))
                .padding(.horizontal, -6)
                .padding(.vertical, -2)
        }
        .scrollQuietHover($hovering)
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

    private var daemon: Daemon { .shared }
    var large = false
    @State private var lyrics: Kopuz_V1_Lyrics?
    @State private var loading = false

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
                        .padding(.vertical, 36)
                }
                .scrollIndicators(.never)
                .lyricsEdgeFade()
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
            guard let key = daemon.track?.key, let api = daemon.api else {
                lyrics = nil
                return
            }
            if let cache = Self.cache, cache.key == key {
                lyrics = cache.lyrics
                return
            }
            lyrics = nil
            loading = true
            let fetched = try? await api.getLyrics(.with { $0.key = key })
            loading = false
            guard !Task.isCancelled else { return }
            lyrics = fetched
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
        large ? 8 : 12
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
        GeometryReader { geometry in
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: large ? 30 : 22) {
                        if intro {
                            LyricLineView(
                                line: nil,
                                large: large,
                                style: style(-1),
                                seek: { daemon.seek(to: 0) }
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
                    .padding(.top, max(geometry.size.height * Self.anchor - 20, 40))
                    .padding(.bottom, max(geometry.size.height * (1 - Self.anchor), 40))
                }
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
                    TimelineView(.animation(minimumInterval: 1.0 / 30, paused: !daemon.playing || !inView)) { _ in
                        let current = line(at: daemon.position())
                        Color.clear
                            .onChange(of: current, initial: true) { _, current in active = current }
                    }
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
        .padding(.horizontal, -10)
        .contentShape(.rect(cornerRadius: 12, style: .continuous))
        .onTapGesture(perform: seek)
        .scrollQuietHover($hovering)
        .animation(.snappy(duration: 0.15), value: hovering)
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
