import KopuzProto
import SwiftUI

struct InspectorPane: View {
    private var shell: Shell { .shared }
    var body: some View {
        let pane = shell.pane
        // Replacing the inspector's root also replaces the toolbar's segmented control mid-slide.
        ZStack {
            QueuePane()
                .opacity(pane == .queue ? 1 : 0)
                .allowsHitTesting(pane == .queue)
                .accessibilityHidden(pane != .queue)
            LyricsPane().playingPaneEdges()
                .opacity(pane == .lyrics ? 1 : 0)
                .allowsHitTesting(pane == .lyrics)
                .accessibilityHidden(pane != .lyrics)
            if case .plugin(let id) = pane {
                if let key = Daemon.shared.track?.key {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 18) {
                            PluginPanels(place: .nowPlaying, target: .trackKey(key), selected: id)
                        }
                        .padding(.vertical, 12)
                    }
                    .playingPaneEdges()
                } else {
                    ContentUnavailableView(fluent("mac_not_playing"), systemImage: "puzzlepiece.extension")
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }
}

struct InspectorSwitcher: View {
    var body: some View {
        @Bindable var shell = Shell.shared
        let panes = Pane.available
        let picker = Picker(fluent("mac_pane"), selection: $shell.pane) {
            ForEach(panes) { pane in
                Text(pane.title).tag(pane)
            }
        }
        .labelsHidden()
        .tint(nil)
        if panes.count > 2 {
            // AppKit would move the entire segmented control into toolbar overflow.
            picker.pickerStyle(.menu).frame(maxWidth: 140)
        } else {
            picker.pickerStyle(.segmented)
        }
    }
}

struct QueueContents {
    var items: [Kopuz_V1_QueueItem] = []
    var duration: UInt64 = 0

    init(_ items: [Kopuz_V1_QueueItem] = []) {
        self.items = items
        duration = items.reduce(0) { $0 + $1.track.durationMs }
    }

    static func read(_ api: KopuzClient) async throws -> [Kopuz_V1_QueueItem] {
        var loaded: [Kopuz_V1_QueueItem] = []
        repeat {
            let offset = UInt32(loaded.count)
            let batch = try await api.getQueue(.with { $0.offset = offset; $0.limit = 500 })
            try Task.checkCancellation()
            loaded.append(contentsOf: batch.items)
            if loaded.count >= batch.total || batch.items.isEmpty { break }
        } while true
        return loaded
    }

    mutating func move(_ from: UInt32, to: UInt32) {
        let start = Int(from), end = Int(to)
        guard items.indices.contains(start), items.indices.contains(end), start != end else { return }
        let item = items.remove(at: start)
        items.insert(item, at: end)
        for index in min(start, end)...max(start, end) { items[index].index = UInt32(index) }
    }

    /// Where Option-Up or Option-Down moves the row at `index`, when it has a neighbour there.
    func nudged(_ index: UInt32, up: Bool) -> UInt32? {
        let destination = Int(index) + (up ? -1 : 1)
        return items.indices.contains(destination) ? UInt32(destination) : nil
    }

    mutating func remove(_ indexes: Set<UInt32>) {
        items.removeAll { indexes.contains($0.index) }
        for index in items.indices { items[index].index = UInt32(index) }
        duration = items.reduce(0) { $0 + $1.track.durationMs }
    }
}

struct QueueFollow {
    private(set) var enabled = true
    private var visible: UInt32?

    mutating func visibility(_ shown: Bool, of index: UInt32, current: UInt32?) {
        guard current == index else { return }
        if shown {
            visible = index
        } else if visible == index {
            suspend()
        }
    }

    mutating func suspend() {
        enabled = false
    }

    mutating func resume() {
        enabled = true
    }
}

struct QueuePane: View {
    var bottom: CGFloat = 0
    private var daemon: Daemon { .shared }
    @State private var contents = QueueContents()
    @State private var selection: Set<UInt32> = []
    @State private var tracking = QueueFollow()
    private var following: Bool { tracking.enabled }
    @State private var error: String?
    @State private var retry = 0
    @WindowSetting("queue.classic") private var classic = false
    private var shell: Shell { .shared }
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
                    if shell.showsQueueHistory { rows(items.prefix(position)) }
                    if current != nil, items.indices.contains(position) {
                        Text(fluent("mac_now")).font(.headline).listRowSeparator(.hidden).selectionDisabled().id("now")
                        rows(items[position...position])
                    }
                    upcomingHeader(upcoming)
                        .listRowSeparator(.hidden).selectionDisabled()
                    if upcoming.isEmpty && !items.isEmpty {
                        Text(fluent("mac_no_songs_up_next")).foregroundStyle(.secondary).selectionDisabled()
                    }
                    rows(upcoming)
                }
            }
            .listStyle(.inset)
            .scrollContentBackground(.hidden)
            .playingPaneEdges(bottom: bottom) {
                VStack(alignment: .leading, spacing: 4) {
                    if !radio, !items.isEmpty, let origin = Shell.shared.playingFrom {
                        Button(origin.name) { Shell.shared.open(origin.route) }
                            .buttonStyle(.link).lineLimit(1).help(fluent("mac_playing_from_arg1", ["v1": origin.name]))
                    }
                    if !items.isEmpty {
                        let hasHistory = !classic && position > 0
                        ZStack(alignment: .trailing) {
                            if hasHistory { historyHeader(played: UInt32(position)) }
                            if !radio || !following {
                                Button {
                                    follow(proxy)
                                } label: {
                                    if !following { Label(fluent("catalog_follow"), systemImage: "scope") }
                                    else { Text("\(split)/\(items.count) · \(Duration.seconds(Double(contents.duration) / 1000).clock)") }
                                }
                                .buttonStyle(.borderless)
                                .monospacedDigit()
                                .lineLimit(1)
                                .padding(.leading, hasHistory ? 118 : 0)
                                .padding(.trailing, hasHistory ? 24 : 0)
                                .help(Strings.label("jump_to_current_song", "Jump to Current Song"))
                            }
                        }
                        .frame(maxWidth: .infinity, minHeight: 28, alignment: .trailing)
                        if classic { upcomingHeader(upcoming) }
                    }
                }
                .font(.callout)
                .padding(.horizontal, 16)
                .padding(.top, 6)
            }
            .onScrollPhaseChange { _, phase in
                if phase == .interacting || phase == .tracking { tracking.suspend() }
            }
            .overlay {
                if let error {
                    ContentUnavailableView {
                        Label(fluent("mac_couldn_t_load_queue"), systemImage: "exclamationmark.triangle")
                    } description: { Text(error) } actions: { Button(fluent("retry")) { retry += 1 } }
                } else if daemon.queueLength == 0 && items.isEmpty {
                    ContentUnavailableView(Strings.label("nothing_playing", "Nothing Playing"), systemImage: "list.bullet",
                                           description: Text(fluent("mac_songs_you_play_or_add_to_the_queue_show_up_here")))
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
                if let destination = contents.nudged(index, up: key.key == .upArrow) { shift(index, to: destination) }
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
        tracking.resume()
        guard let current else { return }
        if classic { proxy.scrollTo(current, anchor: .center) }
        else { proxy.scrollTo("now", anchor: .top) }
    }

    private func load() async {
        guard let api = daemon.api else { return }
        error = nil
        do {
            let loaded = try await QueueContents.read(api)
            let snapshot = QueueContents(loaded)
            selection = selection.filter { index in
                let at = Int(index)
                return loaded.indices.contains(at) && items.indices.contains(at) && loaded[at].track.key == items[at].track.key
            }
            contents = snapshot
        } catch { if !Task.isCancelled { self.error = Daemon.describe(error) } }
    }

    private func rows(_ entries: ArraySlice<Kopuz_V1_QueueItem>) -> some View {
        let covers = Preferences.shared.window.showRowImages
        let now = current
        let total = items.count
        let selected = selection
        return ForEach(entries, id: \.index) { item in
            QueueRow(track: item.track, index: item.index, count: total, current: now == item.index,
                     selected: selected.contains(item.index), covers: covers, numbered: classic || !covers,
                     shift: { shift(item.index, to: $0) }, remove: { remove([item.index]) })
                .opacity(item.index < (now ?? 0) ? 0.6 : 1)
                .background {
                    // Keyboard and accessibility scrolling can skip the interaction phase.
                    if now == item.index {
                        Color.clear
                            .onAppear { tracking.visibility(true, of: item.index, current: current) }
                            .onDisappear {
                                guard bottom > 0 || (shell.inspector && shell.pane == .queue && shell.barInView) else { return }
                                tracking.visibility(false, of: item.index, current: current)
                            }
                    }
                }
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
            withAppAnimation(.snappy(duration: 0.2)) { shell.showsQueueHistory.toggle() }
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
                    .rotationEffect(.degrees(shell.showsQueueHistory ? 90 : 0))
            }
            .font(.system(size: 13))
            .textCase(nil)
            .frame(height: 28)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityValue(shell.showsQueueHistory ? fluent("mac_expanded") : fluent("mac_collapsed"))
    }

    private func upcomingHeader(_ upcoming: ArraySlice<Kopuz_V1_QueueItem>) -> some View {
        let remaining = upcoming.count
        return HStack(spacing: 6) {
            Text(classic ? fluent("up_next") : fluent("mac_playing_next"))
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
                Button(fluent("mac_shuffle_up_next"), systemImage: "shuffle") { daemon.editQueue(.shuffleUpcoming(.init())) }
                    .help(fluent("mac_shuffle_up_next"))
                    .disabled(upcoming.count < 2)
                Button(fluent("mac_clear_up_next"), systemImage: "trash") { clear(Array(upcoming)) }
                    .help(fluent("mac_clear_up_next"))
                    .disabled(upcoming.isEmpty)
                if daemon.capabilities.mixRadio, !items.isEmpty {
                    Menu {
                        Button(fluent("mac_start_a_mix_from_the_queue"), systemImage: "dot.radiowaves.left.and.right") {
                            daemon.play(.with { $0.mixRadio = .with { $0.keys = items.map(\.track.key) } })
                        }
                    } label: {
                        Image(systemName: "ellipsis")
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .help(fluent("mac_queue_actions"))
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
                removeTitle: fluent("remove_from_queue")
            ))
        } else if !picked.isEmpty {
            TrackMenu(tracks: picked.map(\.track), edits: RowEdits(
                remove: { remove(picked.map(\.index)) },
                removeTitle: fluent("remove_from_queue")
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
        let what = removed.count == 1 ? first.track.title : counted(removed.count, .song)
        let undo = Notice(level: .info, text: fluent("mac_removed_arg1_from_queue", ["v1": "\(what)"])) { [daemon] in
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
        let undo = Notice(level: .info, text: fluent("mac_cleared_up_next")) { [daemon] in
            daemon.editQueue(.replaceUpcoming(.with { $0.keys = keys }))
        }
        daemon.editQueue(.clearUpcoming_p(.init()), success: undo)
    }

}

private struct QueueRow: View {
    let track: Track
    let index: UInt32
    let count: Int
    let current: Bool
    let selected: Bool
    let covers: Bool
    let numbered: Bool
    let shift: (UInt32) -> Void
    let remove: () -> Void
    @State private var hovering = false

    var body: some View {
        HStack(spacing: 10) {
            if numbered {
                Group {
                    if current { Image(systemName: "speaker.wave.2.fill").foregroundStyle(.tint).accessibilityLabel(fluent("mac_playing")) }
                    else { Text(String(index + 1)).font(.caption.monospacedDigit()).foregroundStyle(.secondary) }
                }.frame(minWidth: 18)
            }
            if covers {
                Artwork(ref: track.hasArtwork ? track.artwork : nil).cover(36, radius: 5)
                    .overlay {
                        if !numbered && current {
                            RoundedRectangle(cornerRadius: 5).fill(.black.opacity(0.35))
                            Image(systemName: "speaker.wave.2.fill").foregroundStyle(.white).accessibilityLabel(fluent("mac_playing"))
                        }
                    }
            }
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
                    Button(Strings.label("move_up", "Move Up"), systemImage: "chevron.up") { if index > 0 { shift(index - 1) } }.disabled(index == 0)
                    Button(Strings.label("move_down", "Move Down"), systemImage: "chevron.down") { shift(index + 1) }.disabled(Int(index) + 1 >= count)
                    Button(fluent("remove"), systemImage: "minus.circle", action: remove)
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

extension Kopuz_V1_Lyrics {
    var plainLines: [(text: String, reading: String)] {
        plain.components(separatedBy: "\n").enumerated().map { index, text in
            (text, plainRomanized.indices.contains(index) ? plainRomanized[index] : "")
        }
    }

    /// The wire references singers by index. Insert pauses only between complete
    /// vocal groups and translate the backing lines' parent indices with them.
    mutating func insertInterludes() {
        var lines: [Kopuz_V1_LyricLine] = []
        var positions: [UInt32] = []
        var end: UInt64 = 0
        for line in synced {
            if !line.background, line.startMs >= end, line.startMs - end >= 5000 {
                lines.append(.with { $0.startMs = end; $0.endMs = line.startMs })
            }
            positions.append(UInt32(lines.count))
            lines.append(line)
            let estimate = line.hasEndMs ? line.endMs : line.chunks.last.map { $0.startMs &+ 600 } ?? (line.startMs &+ 7000)
            end = max(line.background ? end : line.startMs, estimate)
        }
        for index in lines.indices where lines[index].hasParentLineIndex {
            let parent = Int(lines[index].parentLineIndex)
            if positions.indices.contains(parent) { lines[index].parentLineIndex = positions[parent] }
        }
        synced = lines
    }
}

struct LyricsRequest: Equatable {
    let key: String
    let epoch: Int
    let local: Bool
    let words: Bool
    let romanized: Bool

    @MainActor static var current: Self? {
        let daemon = Daemon.shared
        guard daemon.connected, let key = daemon.track?.key else { return nil }
        let config = Preferences.shared.config
        return Self(key: key, epoch: daemon.queueEpoch, local: config.preferLocalLyrics,
                    words: config.preferWordSyncedLyrics, romanized: config.romanizeLyrics)
    }
}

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
    @WindowSetting("lyrics.size") private var percent = 100.0
    @State private var failure: String?
    @State private var retry = 0
    @State private var loading = false

    /// The last song's lyrics, so a pane that opens shows them on its first frame and travels in
    /// with Now Playing or the inspector instead of popping in after the fetch.
    @MainActor private static var cache: (request: LyricsRequest, lyrics: Kopuz_V1_Lyrics)?

    init(large: Bool = false) {
        self.large = large
        if let cache = Self.cache, cache.request == LyricsRequest.current {
            _lyrics = State(initialValue: cache.lyrics)
        }
    }

    var body: some View {
        let request = LyricsRequest.current
        let active = large || (lyrics != nil && Self.cache?.request == request)
            || Shell.shared.showsInspectorLyrics
        let scale = CGFloat(min(300, max(80, percent))) / 100
        Group {
            if !active && Shell.shared.pane != .lyrics {
                // Even at zero opacity, the empty state measures each layout it might use.
                Color.clear
            } else if let lyrics, !lyrics.synced.isEmpty {
                SyncedLyrics(lines: lyrics.synced, large: large, scale: scale, words: request?.words == true)
                    .id(daemon.track?.key)
            } else if let lyrics, lyrics.hasPlain, !lyrics.plain.isEmpty {
                ScrollView {
                    let lines = lyrics.plainLines
                    VStack(alignment: .leading, spacing: large ? 12 : 8) {
                        ForEach(lines.indices, id: \.self) { index in
                            let line = lines[index]
                            VStack(alignment: .leading, spacing: 3) {
                                Text(line.text)
                                    .font(LyricsType.font(large: large, scale: scale))
                                if !line.reading.isEmpty {
                                    Text(line.reading)
                                        .font(LyricsType.font(large: large, scale: scale * 0.6))
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, LyricsType.inset(large: large))
                    .padding(.vertical, 36)
                }
            } else if let failure {
                ContentUnavailableView {
                    Label(fluent("mac_couldn_t_load_lyrics"), systemImage: "exclamationmark.triangle")
                } description: { Text(failure) } actions: { Button(fluent("retry")) { retry += 1 } }
            } else if loading {
                ProgressView(fluent("mac_loading_lyrics") + "…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ContentUnavailableView(
                    fluent("mac_no_lyrics"),
                    systemImage: "quote.bubble",
                    description: daemon.track == nil
                        ? Text(fluent("mac_play_a_song_to_see_its_lyrics"))
                        : Text(fluent("mac_lyrics_aren_t_available_for_this_song"))
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: Lookup(request: request, retry: retry, active: active)) {
            guard active else { lyrics = nil; failure = nil; return }
            if !large, Self.cache?.request != request {
                // Leave the selection animation's first frame free of lyric layout.
                await Task.yield()
                guard !Task.isCancelled else { return }
            }
            await load(request)
        }
    }

    private struct Lookup: Equatable {
        let request: LyricsRequest?
        let retry: Int
        let active: Bool
    }

    private func load(_ request: LyricsRequest?) async {
        failure = nil
        loading = false
        guard let request, let api = daemon.api else { lyrics = nil; return }
        if let cache = Self.cache, cache.request == request {
            lyrics = cache.lyrics
            return
        }
        lyrics = nil
        loading = true
        do {
            var fetched = try await api.getLyrics(.with { $0.key = request.key })
            guard !Task.isCancelled, request == LyricsRequest.current else { return }
            fetched.insertInterludes()
            lyrics = fetched
            Self.cache = (request, fetched)
        } catch {
            guard !Task.isCancelled, request == LyricsRequest.current else { return }
            failure = Daemon.describe(error)
        }
        loading = false
    }
}

/// Large lyrics live in Now Playing; the others in the inspector, whose content stays alive
/// while it is closed and so has to stop following the playhead on its own.
@MainActor
private func lyricsInView(large: Bool) -> Bool {
    let shell = Shell.shared
    return large ? shell.onScreen : shell.showsInspectorLyrics && shell.barInView
}

private enum LyricsType {
    static func font(large: Bool, scale: CGFloat) -> Font {
        .system(size: (large ? 34 : 22) * scale, weight: .bold)
    }

    static func inset(large: Bool) -> CGFloat {
        large ? 8 : 12
    }
}

extension View {
    @ViewBuilder private func withoutEdgeMaterial() -> some View {
        if #available(macOS 26, *) { scrollEdgeEffectHidden(for: .vertical) }
        else { self }
    }

    // A List's scroll edge draws a rectangular material and a divider on the cover wash.
    // Fade only the scroll content so the pinned controls stay directly on the artwork.
    func playingPaneEdges<Header: View>(bottom: CGFloat = 0, fade: CGFloat = 36, topInset: CGFloat? = nil, @ViewBuilder header: () -> Header = { EmptyView() }) -> some View {
        VStack(spacing: 0) {
            header()
            self
                .safeAreaPadding(.top, topInset ?? fade * 5 / 6)
                .safeAreaPadding(.bottom, bottom + fade * 5 / 6)
                .contentMargins(.trailing, 6, for: .scrollIndicators)
                .withoutEdgeMaterial()
                .mask {
                    VStack(spacing: 0) {
                        LinearGradient(colors: [.clear, .black.opacity(0.28), .black],
                                       startPoint: .top, endPoint: .bottom)
                            .frame(height: fade)
                        Color.black
                        LinearGradient(colors: [.black, .black.opacity(0.28), .clear],
                                       startPoint: .top, endPoint: .bottom)
                            .frame(height: bottom + fade)
                    }
                }
        }
    }
}

/// While the pointer is over the lyrics or they are being scrolled, every line is sharp so it
/// can be read and clicked, and the column stops following the playhead until a moment after.
private struct SyncedLyrics: View {
    private var daemon: Daemon { .shared }
    let lines: [Kopuz_V1_LyricLine]
    let large: Bool
    let scale: CGFloat
    let words: Bool
    @Environment(\.artworkAccent) private var accent
    @State private var active: Int?
    /// Off until the column has scrolled to the current line, so it is never seen getting there.
    @State private var placed = false
    @State private var activeVisible = true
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

    init(lines: [Kopuz_V1_LyricLine], large: Bool, scale: CGFloat, words: Bool) {
        self.lines = lines
        self.large = large
        self.scale = scale
        self.words = words
        _active = State(initialValue: line(at: Daemon.shared.position()))
    }

    private func line(at position: TimeInterval) -> Int? {
        let now = UInt64(max(0, position - delay) * 1000)
        return lines.lastIndex { !$0.background && $0.startMs <= now }
    }

    var body: some View {
        GeometryReader { geometry in
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: large ? 30 : 22) {
                        ForEach(lines.indices, id: \.self) { index in
                            LyricLineView(
                                line: lines[index],
                                large: large,
                                scale: scale,
                                words: words,
                                accent: accent ?? .primary,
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
                    .scrollTargetLayout()
                    .padding(.horizontal, LyricsType.inset(large: large))
                    .padding(.top, max(geometry.size.height * Self.anchor - 20, 40))
                    // Leave room to center the last lyric only while following playback.
                    .padding(.bottom, activeVisible && !detached ? geometry.size.height * (1 - Self.anchor) : 12)
                }
                .onScrollTargetVisibilityChange(idType: Int.self, threshold: 0.1) { visible in
                    activeVisible = active.map { visible.contains($0) } ?? true
                }
                .opacity(placed ? 1 : 0)
                .onAppear {
                    follow(proxy, animated: false)
                    // The scroll lands on the next pass; the lines fade in with the opening
                    // Now Playing or inspector once they sit where they belong.
                    DispatchQueue.main.async {
                        withAppAnimation(NowPlayingView.motion(reduced: reduceMotion)) { placed = true }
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
            withAppAnimation(.smooth(duration: LyricsPane.transitionDuration(for: active, in: lines))) {
                proxy.scrollTo(active, anchor: target)
            }
        }
    }

    private var reduceMotion: Bool {
        Preferences.shared.window.reduceAnimations || accessibilityReduceMotion
    }

    /// Opacity and blur for the line at `index`: sharp and bright when current, otherwise dimmed
    /// and blurred about a point per line of distance, passed lines dimmer than coming ones.
    private func style(_ index: Int) -> LyricLineView.Style {
        // Keyboard and accessibility scrolling can move the text without a gesture phase.
        let browsing = self.browsing || !activeVisible
        guard let active else {
            return .init(current: false, browsing: browsing, opacity: 0.42, blur: 0)
        }
        let line = lines[index]
        if index == active || (line.background && line.hasParentLineIndex && line.parentLineIndex == active) {
            return .init(current: true, browsing: browsing, opacity: 1, blur: 0)
        }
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

    let line: Kopuz_V1_LyricLine
    let large: Bool
    let scale: CGFloat
    let words: Bool
    let accent: Color
    let style: Style
    var delay: TimeInterval = 0
    let seek: () -> Void
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @Environment(\.layoutDirection) private var layoutDirection

    var body: some View {
        let size = line.background ? scale * 0.75 : scale
        VStack(alignment: line.oppositeTurn ? .trailing : .leading, spacing: 4) {
            if !line.text.trimmingCharacters(in: .whitespaces).isEmpty {
                Group {
                    if words, !line.chunks.isEmpty {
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
                            .foregroundStyle(sung ? accent : .primary)
                        }
                    } else {
                        Text(line.text).foregroundStyle(.primary.opacity(style.opacity))
                    }
                }
                .font(LyricsType.font(large: large, scale: size))
                .lineSpacing(large ? 4 : 2)
                if line.hasRomanized, !line.romanized.isEmpty {
                    Text(line.romanized)
                        .foregroundStyle(.primary.opacity(style.opacity))
                        .font(LyricsType.font(large: large, scale: size * 0.6))
                }
            } else {
                HStack {
                    Image(systemName: "music.note")
                    if line.hasEndMs, line.endMs > line.startMs {
                        let running = style.current && Daemon.shared.playing && lyricsInView(large: large)
                        TimelineView(.animation(minimumInterval: 0.1, paused: !running)) { _ in
                            let elapsed = style.current ? (Daemon.shared.position() - delay) * 1000 - Double(line.startMs) : 0
                            let length = Double(line.endMs - line.startMs)
                            ProgressView(value: min(1, max(0, elapsed / length)))
                                .progressViewStyle(.linear).frame(width: large ? 150 : 96)
                        }
                    }
                }
                .opacity(style.opacity)
                .accessibilityElement(children: .combine)
                .accessibilityLabel(fluent("instrumental_break"))
            }
        }
        .opacity(line.background ? 0.7 : 1)
        .italic(line.oppositeTurn)
        .multilineTextAlignment(line.oppositeTurn ? .trailing : .leading)
        .blur(radius: style.blur)
        // Inside the line-change animation so that, when both change at once, browsing's
        // timing wins: sharpening for reading has to start the moment the pointer arrives.
        .appAnimation(reduceMotion ? nil : style.browsing ? .easeOut(duration: 0.15) : .easeInOut(duration: 0.3), value: style.browsing)
        .appAnimation(reduceMotion ? nil : .easeOut(duration: style.current ? 0.2 : 0.3), value: style)
        .frame(maxWidth: .infinity, alignment: line.oppositeTurn ? .trailing : .leading)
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
        .appAnimation(.snappy(duration: 0.15), value: hovering)
    }

    private var reduceMotion: Bool {
        Preferences.shared.window.reduceAnimations || accessibilityReduceMotion
    }
}
