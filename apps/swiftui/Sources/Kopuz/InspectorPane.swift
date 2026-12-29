import AppKit
import GRPCCore
import KopuzProto
import SwiftUI

struct InspectorPane: View {
    private var shell: Shell { .shared }
    private var hub: Hub { .shared }
    @Environment(\.windowIsFullScreen) private var fullScreen
    @State private var switcherWidth: CGFloat = 266

    private enum SwitcherMode { case regular, small, icons }

    var body: some View {
        Group {
            if shell.inspector {
                let hasJam = hub.signedIn || hub.room != nil
                let hasPanels = !Plugins.shared.panels(for: .nowPlaying).isEmpty
                let activePane: Pane = switch shell.pane {
                case .jam where !hasJam: .queue
                case .panels where !hasPanels: .queue
                case let pane: pane
                }
                switch activePane {
                case .queue: QueuePane { switcher(hasJam: hasJam, hasPanels: hasPanels) }
                case .lyrics: LyricsPane().topBar { switcher(hasJam: hasJam, hasPanels: hasPanels) }
                case .jam: JamPane().topBar { switcher(hasJam: hasJam, hasPanels: hasPanels) }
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
                    .topBar { switcher(hasJam: hasJam, hasPanels: hasPanels) }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }

    private func switcher(hasJam: Bool, hasPanels: Bool) -> some View {
        let selection = Binding<Pane>(
            get: {
                switch shell.pane {
                case .jam where !hasJam: .queue
                case .panels where !hasPanels: .queue
                case let pane: pane
                }
            },
            set: { shell.pane = $0 }
        )
        let panes = Pane.allCases.filter { ($0 != .jam || hasJam) && ($0 != .panels || hasPanels) }
        let mode = switcherMode(for: panes, width: switcherWidth)
        return Group {
            if mode == .icons {
                Picker("Pane", selection: selection) {
                    ForEach(panes) { pane in
                        Image(systemName: pane.symbol)
                            .accessibilityLabel(pane.title)
                            .help(pane.title)
                            .tag(pane)
                    }
                }
            } else {
                Picker("Pane", selection: selection) {
                    ForEach(panes) { pane in
                        Text(pane.title).tag(pane)
                    }
                }
            }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .controlSize(mode == .small ? .small : .regular)
        .frame(maxWidth: .infinity)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { switcherWidth = $0 }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .padding(.top, fullScreen ? 16 : 0)
        // A bar holding only the segmented control, an AppKit view, gets no scroll edge effect:
        // the system forms one only under a bar with SwiftUI text in it.
        .background { Text(verbatim: " ").accessibilityHidden(true) }
    }

    private static func maxLabelWidth(_ panes: [Pane], font: NSFont) -> CGFloat {
        panes.map { ($0.title as NSString).size(withAttributes: [.font: font]).width }.max() ?? 0
    }

    private func switcherMode(for panes: [Pane], width: CGFloat) -> SwitcherMode {
        guard width > 0, !panes.isEmpty else { return .regular }
        let perSegment = width / CGFloat(panes.count)
        let regularMax = Self.maxLabelWidth(panes, font: .systemFont(ofSize: NSFont.systemFontSize))
        if regularMax + 20 <= perSegment { return .regular }
        let smallMax = Self.maxLabelWidth(panes, font: .systemFont(ofSize: NSFont.smallSystemFontSize))
        if smallMax + 16 <= perSegment { return .small }
        return .icons
    }
}

private struct QueueSlices {
    var nowPlaying: Kopuz_V1_QueueItem?
    var upcoming: [Kopuz_V1_QueueItem] = []
    var history: [Kopuz_V1_QueueItem] = []
    var position: UInt32 = 0
    var remaining: UInt32 = 0

    mutating func rebuild(items: [Kopuz_V1_QueueItem], current: UInt32?, queueLength: UInt32) {
        let pos = current ?? 0
        position = pos
        if let current {
            var foundNow: Kopuz_V1_QueueItem?
            var nextItems: [Kopuz_V1_QueueItem] = []
            var pastItems: [Kopuz_V1_QueueItem] = []
            nextItems.reserveCapacity(items.count)
            for item in items {
                if item.index == current {
                    foundNow = item
                } else if item.index > current {
                    nextItems.append(item)
                } else {
                    pastItems.append(item)
                }
            }
            nowPlaying = foundNow
            upcoming = nextItems
            history = pastItems
            remaining = queueLength > current + 1 ? queueLength - current - 1 : 0
        } else {
            nowPlaying = nil
            upcoming = items
            history = []
            remaining = queueLength
        }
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
    @State private var slices = QueueSlices()
    /// Where the playing song sits in `items` and the queue's length, while `items` are ahead of
    /// the daemon after removing songs.
    @State private var ahead: (current: UInt32?, length: UInt32)?
    @State private var selection: Set<UInt32> = []
    @State private var limit = Self.page
    @State private var historyLimit = Self.historyWindow
    /// The history limit `items` were read with.
    @State private var loadedHistoryLimit = Self.historyWindow
    @State private var scrolling: Task<Void, Never>?
    @State private var loadError: String?
    @State private var loadAttempt = 0
    @AppStorage("queue.history") private var showsHistory = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private enum Anchor: Hashable { case now, next }

    /// The song the rows are built around and where they start. Read from the rows, not the player,
    /// as the list can only scroll to a row it has.
    private struct Follow: Equatable {
        let now: UInt32?
        let first: UInt32?
        let historyLimit: UInt32
    }

    private struct LoadKey: Equatable {
        let revision: UInt64
        let epoch: Int
        let current: UInt32?
        let limit: UInt32
        let historyLimit: UInt32
        let attempt: Int
    }

    private var current: UInt32? { daemon.queueIndex }
    private var shownCurrent: UInt32? { ahead.map(\.current) ?? current }
    private var shownLength: UInt32 { ahead?.length ?? daemon.queueLength }
    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }
    private static var historyWindow: UInt32 { 100 }
    /// How many upcoming songs the pane reads at first, and how many more each Load More adds.
    private static var page: UInt32 { 200 }

    /// The top bar is always there, if empty: one that joins once the history loads rebuilds the
    /// list, which then opens at its top instead of at the playing song.
    var body: some View {
        queue(slices: slices)
            .modifier(OptionalBar(edge: .top, shown: true, floating: floating) {
                VStack(spacing: 0) {
                    header
                    if !slices.history.isEmpty {
                        historyHeader(played: slices.position)
                            .padding(.horizontal, 18)
                            .padding(.vertical, 4)
                    }
                }
            })
            // Rows are selected by queue index, and a queue that was replaced or edited elsewhere puts
            // other songs at those indexes.
            .onChange(of: "\(daemon.queueRevision)-\(daemon.queueEpoch)") {
                selection = []
                if daemon.queueLength <= Self.page {
                    limit = Self.page
                    historyLimit = Self.historyWindow
                }
            }
            .onChange(of: daemon.queueEpoch) {
                limit = Self.page
                historyLimit = Self.historyWindow
            }
            .onChange(of: daemon.queueLength) {
                rebuildSlices()
            }
            .onChange(of: current) {
                rebuildSlices()
            }
            .task(id: LoadKey(
                revision: daemon.queueRevision,
                epoch: daemon.queueEpoch,
                current: current,
                limit: limit,
                historyLimit: historyLimit,
                attempt: loadAttempt
            )) {
                guard let api = daemon.api else { return }
                let start = current ?? 0
                let from = start > historyLimit ? start - historyLimit : 0
                do {
                    let window = try await api.getQueue(.with {
                        $0.offset = from
                        $0.limit = limit + (start - from) + (current == nil ? 0 : 1)
                    })
                    guard !Task.isCancelled else { return }
                    loadError = nil
                    items = window.items
                    ahead = nil
                    loadedHistoryLimit = historyLimit
                    rebuildSlices()
                } catch {
                    if !Task.isCancelled, !Daemon.cancelled(error) {
                        loadError = Daemon.describe(error)
                    }
                }
            }
    }

    private func rebuildSlices() {
        slices.rebuild(items: items, current: shownCurrent, queueLength: shownLength)
    }

    private func queue(slices: QueueSlices) -> some View {
        let nowPlaying = slices.nowPlaying
        let upcoming = slices.upcoming
        let history = slices.history
        let position = slices.position
        let remaining = slices.remaining
        let completelyEmpty = daemon.track == nil && upcoming.isEmpty && history.isEmpty && loadError == nil
        let anchor: Anchor = nowPlaying != nil ? .now : .next
        let placement: UnitPoint = showsHistory ? .center : .top
        return ScrollViewReader { proxy in
            List(selection: $selection) {
                if showsHistory {
                    if history.count < Int(position) {
                        HStack {
                            Text("Showing latest \(history.count.formatted()) of \(position.formatted())")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.secondary)
                            Spacer(minLength: 8)
                            Button("Load Earlier") { historyLimit += Self.historyWindow }
                                .buttonStyle(.borderless)
                                .font(.caption.weight(.medium))
                        }
                        .listRowSeparator(.hidden)
                        .selectionDisabled()
                    }
                    ForEach(history, id: \.index) { item in
                        QueueRow(track: item.track, dimmed: true)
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
                if !completelyEmpty, !(items.isEmpty && loadError != nil) {
                    // A row, not a section header: the list pins a header on a band of its own, which
                    // cuts the fade under the bars above it short.
                    upcomingHeader(upcoming, remaining: remaining)
                        .padding(.top, nowPlaying != nil ? 8 : 0)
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
                            let target: UInt32 = if offset < upcoming.count {
                                upcoming[offset].index
                            } else if remaining > upcoming.count {
                                daemon.queueLength
                            } else {
                                (upcoming.last?.index ?? position) + 1
                            }
                            insert(keys, at: target)
                        }
                    }
                }
            }
            .listStyle(.inset)
            .scrollContentBackground(.hidden)
            .contentMargins(.bottom, remaining > upcoming.count || (loadError != nil && !items.isEmpty) ? 0 : 12, for: .scrollContent)
            .onAppear {
                if !items.isEmpty {
                    scroll(proxy, to: anchor, placement: placement, animated: false)
                }
            }
            .onChange(of: Follow(now: nowPlaying?.index, first: items.first?.index, historyLimit: loadedHistoryLimit)) { old, new in
                guard !items.isEmpty, current == nil || nowPlaying != nil else { return }
                let skipped = old.now != new.now
                let shifted = showsHistory && old.first != new.first && old.historyLimit == new.historyLimit
                guard skipped || shifted else { return }
                scroll(proxy, to: anchor, placement: placement, animated: skipped && old.now != nil)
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
            .modifier(OptionalBar(edge: .bottom, shown: remaining > upcoming.count || (loadError != nil && !items.isEmpty), floating: floating) {
                VStack(spacing: 0) {
                    if let loadError, !items.isEmpty {
                        HStack(spacing: 8) {
                            Label(loadError, systemImage: "exclamationmark.triangle.fill")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                            Spacer(minLength: 4)
                            Button("Retry") { loadAttempt += 1 }
                                .buttonStyle(.borderless)
                                .font(.caption.weight(.medium))
                        }
                        .padding(.horizontal, 18)
                        .padding(.vertical, 6)
                    }
                    if remaining > upcoming.count {
                        footer(shown: upcoming.count, of: remaining)
                    }
                }
            })
            .overlay {
                if items.isEmpty, let loadError {
                    ContentUnavailableView {
                        Label("Couldn’t Load Queue", systemImage: "exclamationmark.triangle")
                    } description: {
                        Text(loadError)
                    } actions: {
                        Button("Try Again") { loadAttempt += 1 }
                    }
                } else if completelyEmpty {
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
                let valid = sanitizeDroppedKeys(keys)
                guard !valid.isEmpty else { return false }
                let target = remaining > upcoming.count ? daemon.queueLength : (upcoming.last?.index ?? position) + 1
                insert(valid, at: target)
                return true
            }
        }
    }

    /// Scrolls again once the rows settle: a skip moves many rows between History and Playing Next,
    /// and a scroll made meanwhile can end short of the song.
    private func scroll(_ proxy: ScrollViewProxy, to target: Anchor, placement: UnitPoint, animated: Bool) {
        scrolling?.cancel()
        scrolling = Task {
            await Task.yield()
            guard !Task.isCancelled else { return }
            withAnimation(animated && !reduceMotion ? .smooth(duration: 0.25) : nil) {
                proxy.scrollTo(target, anchor: placement)
            }
            try? await Task.sleep(for: .milliseconds(300))
            guard !Task.isCancelled else { return }
            proxy.scrollTo(target, anchor: placement)
        }
    }

    private func historyHeader(played: UInt32) -> some View {
        Button {
            withAnimation(reduceMotion ? nil : .snappy(duration: 0.2)) { showsHistory.toggle() }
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
        HStack(spacing: 4) {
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
            HStack(spacing: 2) {
                if daemon.capabilities.mixRadio, !items.isEmpty {
                    queueActionButton(
                        "Start a Mix from the Queue",
                        symbol: "dot.radiowaves.left.and.right"
                    ) {
                        daemon.play(.with { $0.mixRadio = .with { $0.keys = items.map(\.track.key) } })
                    }
                }
                if daemon.track != nil, daemon.capabilities.playlists != .none {
                    queueActionButton(fluent("save_queue_as_playlist"), symbol: "text.badge.plus", action: save)
                }
                let autoplay = Preferences.shared.config.autoplayRadio
                queueActionButton(fluent("autoplay_radio"), symbol: "infinity", lit: autoplay) {
                    Preferences.shared.binding(\.autoplayRadio) { .autoplayRadio($0) }.wrappedValue = !autoplay
                }
                .disabled(Preferences.shared.lock(.autoplayRadio) != nil)
                .accessibilityValue(autoplay ? "On" : "Off")
                queueActionButton("Shuffle Up Next", symbol: "shuffle") {
                    daemon.editQueue(.shuffleUpcoming(.init()))
                }
                .disabled(upcoming.count < 2)
                queueActionButton("Clear Up Next", symbol: "trash", action: clear)
                    .disabled(upcoming.isEmpty)
            }
            .font(.system(size: 11.5, weight: .medium))
        }
        .textCase(nil)
        .frame(minHeight: 28)
    }

    private func queueActionButton(_ title: String, symbol: String, lit: Bool = false, action: @escaping () -> Void) -> some View {
        Button(title, systemImage: symbol, action: action)
            .buttonStyle(CircleGlyphButtonStyle(size: 22, lit: lit ? .accent : nil))
            .accessibilityLabel(title)
            .help(title)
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
            let current = shownCurrent
            let canMoveUp = index > 0 && index != current && index != current.map { $0 + 1 }
            let canMoveDown = index < last && index != current && index + 1 != current
            TrackMenu(track: item.track, play: { daemon.jump(to: index) }, edits: RowEdits(
                moveUp: canMoveUp ? { shift(index, to: index - 1) } : nil,
                moveDown: canMoveDown ? { shift(index, to: index + 1) } : nil,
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

    /// Renumbers the rows that stay, so another edit before the queue reloads finds the right ones.
    private func remove(_ indexes: [UInt32]) {
        let removedSet = Set(indexes)
        let removed = items.filter { removedSet.contains($0.index) }.sorted { $0.index < $1.index }
        guard !removed.isEmpty else { return }
        daemon.removeFromQueue(indexes)
        let sortedRemoved = removedSet.sorted()
        items = items.compactMap { item in
            guard !removedSet.contains(item.index) else { return nil }
            let shifted = UInt32(sortedRemoved.prefix { $0 < item.index }.count)
            var updated = item
            updated.index = item.index - shifted
            return updated
        }
        ahead = (
            shownCurrent.map { pos in pos - UInt32(sortedRemoved.prefix { $0 < pos }.count) },
            shownLength - min(shownLength, UInt32(removed.count))
        )
        rebuildSlices()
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

    private func sanitizeDroppedKeys(_ keys: [String]) -> [String] {
        keys.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty && !$0.contains("\n") && !$0.contains("\r") }
    }

    /// Songs dragged in land at `index`, or simply play when there is no queue to put them in.
    private func insert(_ keys: [String], at index: UInt32) {
        let valid = sanitizeDroppedKeys(keys)
        guard !valid.isEmpty else { return }
        if daemon.track == nil {
            daemon.play(.with { $0.tracks = .with { $0.keys = valid } })
        } else {
            daemon.editQueue(.insert(.with {
                $0.index = index
                $0.keys = valid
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

    /// Renumbers the rows, so another drag before the queue reloads finds the right ones.
    private func move(_ upcoming: [Kopuz_V1_QueueItem], from offsets: IndexSet, to destination: Int) {
        guard let base = upcoming.first?.index else { return }
        let moves = Daemon.queueMoves(offsets, to: destination, base: base)
        guard !moves.isEmpty else { return }
        daemon.editQueue(moves.map { .move($0) })
        var reordered = upcoming
        reordered.move(fromOffsets: offsets, toOffset: destination)
        for offset in reordered.indices {
            reordered[offset].index = base + UInt32(offset)
        }
        items = items.filter { item in shownCurrent.map { item.index <= $0 } ?? false } + reordered
        rebuildSlices()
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
                content.safeAreaInset(edge: edge, spacing: 0) {
                    bar().background(.ultraThinMaterial)
                }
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
    var dimmed = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @Environment(\.backgroundProminence) private var prominence

    private var reduceMotion: Bool { Preferences.shared.config.reduceAnimations || accessibilityReduceMotion }

    var body: some View {
        HStack(spacing: 10) {
            Artwork(ref: track.hasArtwork ? track.artwork : nil, size: 36)
                .cover(36, radius: 5)
                .overlay {
                    if current {
                        ZStack {
                            Color.black.opacity(0.35)
                            PlayingBars(animating: Daemon.shared.playing && !reduceMotion, size: 14)
                        }
                        .clipShape(.rect(cornerRadius: 5, style: .continuous))
                    }
                }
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
            Text(track.durationText)
                .font(.system(size: 12).monospacedDigit())
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)
        }
        // The list adds about 2 points above and below, which brings the row to 44.
        .frame(height: 40)
        .opacity(dimmed && prominence != .increased ? 0.62 : 1)
        .contentShape(.rect)
        .listRowSeparator(.hidden)
    }
}

/// Lyrics the way Music sets them: large bold lines, the current one bright and every other one
/// dimmed. Synced lyrics follow the playhead and clicking a line seeks there;
/// plain lyrics read as one block of the same type.
struct LyricsPane: View {
    static func transitionDuration(for index: Int, in lines: [Kopuz_V1_LyricLine]) -> TimeInterval {
        guard lines.indices.contains(index + 1) else { return 0.35 }
        let start = index < 0 ? 0 : Double(lines[index].startMs)
        let gap = Double(lines[index + 1].startMs) - start
        return min(0.35, max(0, gap / 2000))
    }

    /// Seconds until the first line after `time` starts, or nil past the last one.
    nonisolated static func wait(at time: TimeInterval, in lines: [Kopuz_V1_LyricLine], speed: Double) -> TimeInterval? {
        let now = UInt64(max(0, time) * 1000)
        guard let next = lines.first(where: { $0.startMs > now }) else { return nil }
        return max(0.002, (Double(next.startMs) / 1000 - time) / speed)
    }

    private var daemon: Daemon { .shared }
    var large = false
    @State private var lyrics: Kopuz_V1_Lyrics?
    @State private var loading = false
    /// The read itself failed. A song without lyrics, or a radio stream, is an empty answer instead.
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
                    PlainLyrics(lyrics: lyrics, large: large)
                        .foregroundStyle(.primary.opacity(0.92))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, LyricsType.inset(large: large))
                        .padding(.top, large ? 56 : 20)
                        .padding(.bottom, large ? 76 : 44)
                }
                .scrollIndicators(.never)
                .lyricsEdgeFade(large: large)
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
            var fetched: Kopuz_V1_Lyrics?
            do {
                fetched = try await api.getLyrics(.with { $0.key = key })
            } catch let error as RPCError where error.code == .notFound || error.code == .invalidArgument {
                fetched = Kopuz_V1_Lyrics()
            } catch {}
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

/// Plain lyrics as one block, or line by line when some have a reading to show under them.
private struct PlainLyrics: View {
    let lyrics: Kopuz_V1_Lyrics
    let large: Bool

    var body: some View {
        if lyrics.plainRomanized.contains(where: { !$0.isEmpty }) {
            let readings = lyrics.plainRomanized
            VStack(alignment: .leading, spacing: large ? 12 : 8) {
                ForEach(Array(lyrics.plain.components(separatedBy: "\n").enumerated()), id: \.offset) { index, line in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(verbatim: line.isEmpty ? " " : line)
                            .font(LyricsType.font(large: large))
                        if readings.indices.contains(index), !readings[index].isEmpty {
                            Text(verbatim: readings[index])
                                .font(LyricsType.reading(large: large))
                                .opacity(0.72)
                        }
                    }
                }
            }
        } else {
            Text(lyrics.plain)
                .font(LyricsType.font(large: large))
                .lineSpacing(large ? 12 : 8)
        }
    }
}

private enum LyricsType {
    static func font(large: Bool, backing: Bool = false) -> Font {
        .system(size: (large ? 34 : 22) * (backing ? 0.7 : 1), weight: .bold)
    }

    static func reading(large: Bool) -> Font {
        large ? .title3.weight(.semibold) : .callout.weight(.semibold)
    }

    static func inset(large: Bool) -> CGFloat {
        large ? 14 : 12
    }
}

private extension View {
    /// Lines fade out at the top and bottom of the column rather than cut off at its edges.
    func lyricsEdgeFade(large: Bool) -> some View {
        mask {
            VStack(spacing: 0) {
                LinearGradient(colors: [.black.opacity(0), .black], startPoint: .top, endPoint: .bottom)
                    .frame(height: large ? 56 : 28)
                Color.black
                LinearGradient(colors: [.black, .black.opacity(0)], startPoint: .top, endPoint: .bottom)
                    .frame(height: large ? 76 : 44)
            }
        }
    }
}

/// Which lines sound when: the main line everything follows, and the backing vocals sung over it.
struct LyricCues: Equatable {
    let lines: [Kopuz_V1_LyricLine]
    /// The lines that can be the main one: all but the backing vocals, unless there is nothing else.
    private let main: [Int]
    private let backing: [(index: Int, end: UInt64)]

    init(_ lines: [Kopuz_V1_LyricLine]) {
        self.lines = lines
        let main = lines.indices.filter { !lines[$0].background }
        self.main = main.isEmpty ? Array(lines.indices) : main
        backing = main.isEmpty ? [] : lines.indices.filter { lines[$0].background }.map { index in
            let line = lines[index]
            let next = main.first { lines[$0].startMs > line.startMs }.map { lines[$0].startMs }
            return (index, line.hasEndMs ? line.endMs : next ?? .max)
        }
    }

    static func == (lhs: Self, rhs: Self) -> Bool { lhs.lines == rhs.lines }

    func active(at ms: UInt64) -> Int? { main.last { lines[$0].startMs <= ms } }

    func backing(at ms: UInt64) -> Set<Int> {
        Set(backing.lazy.filter { lines[$0.index].startMs <= ms && ms < $0.end }.map(\.index))
    }

    /// Seconds until a line starts or a backing vocal ends, or nil when nothing more changes.
    func wait(at time: TimeInterval, speed: Double) -> TimeInterval? {
        let start = LyricsPane.wait(at: time, in: lines, speed: speed)
        let now = UInt64(max(0, time) * 1000)
        let end = backing.filter { lines[$0.index].startMs <= now && $0.end > now && $0.end != .max }.map(\.end).min()
            .map { max(0.002, (Double($0) / 1000 - time) / speed) }
        return [start, end].compactMap(\.self).min()
    }
}

/// Moves `active` and `backing` to the lines at the playhead, waking only when one changes.
private struct LineClock: View {
    private struct Run: Equatable {
        let anchor: Kopuz_V1_PositionAnchor
        let speed: Double
        let delay: TimeInterval
        let running: Bool
    }

    private var daemon: Daemon { .shared }
    let cues: LyricCues
    let delay: TimeInterval
    let inView: Bool
    let line: (TimeInterval) -> Int?
    @Binding var active: Int?
    @Binding var backing: Set<Int>

    var body: some View {
        let run = Run(anchor: daemon.anchor, speed: daemon.speed, delay: delay, running: daemon.advancing && inView)
        Color.clear.task(id: run) {
            while !Task.isCancelled {
                let position = daemon.position()
                let current = line(position)
                if current != active { active = current }
                let sung = cues.backing(at: UInt64(max(0, position - delay) * 1000))
                if sung != backing { backing = sung }
                guard run.running,
                      let wait = cues.wait(at: position - delay, speed: run.speed) else { return }
                try? await Task.sleep(for: .seconds(wait), tolerance: .milliseconds(5))
            }
        }
    }
}

private struct CachedLyricLine {
    let line: Kopuz_V1_LyricLine
    let sungText: Text?

    init(_ line: Kopuz_V1_LyricLine) {
        self.line = line
        self.sungText = line.chunks.isEmpty ? nil : line.sungText
    }
}

/// Lyrics that follow the song. Lines are dimmed rather than blurred, as blurring each one is slow.
private struct SyncedLyrics: View {
    private var daemon: Daemon { .shared }
    let lines: [Kopuz_V1_LyricLine]
    let cues: LyricCues
    let cachedLines: [CachedLyricLine]
    let large: Bool
    @State private var active: Int?
    @State private var backing: Set<Int> = []
    /// Off until the column has measured its real height and scrolled to the current line.
    @State private var placed = false
    @State private var detached = false
    @State private var scrolling = false
    @State private var browsing = false
    @State private var detachGeneration = 0
    @State private var height: CGFloat = 0
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    /// How late lines light up: the output's latency, or the offset set by hand.
    private var displayDelay: TimeInterval {
        let config = Preferences.shared.config
        if config.lyricsOffsetAuto {
            return Double(daemon.outputLatencyMs) / 1000
        }
        return Double(config.lyricsOffsetMs) / 1000
    }

    /// Only the offset set by hand: seeking doesn't depend on the output's latency.
    private var seekOffset: TimeInterval {
        let config = Preferences.shared.config
        return config.lyricsOffsetAuto ? 0 : Double(config.lyricsOffsetMs) / 1000
    }

    private var inView: Bool { lyricsInView(large: large) }

    /// The song opens on a gap long enough to show the waiting dots above the first line.
    private var intro: Bool { (lines.first?.startMs ?? 0) >= 3000 }

    init(lines: [Kopuz_V1_LyricLine], large: Bool) {
        self.lines = lines
        let cues = LyricCues(lines)
        self.cues = cues
        self.cachedLines = lines.map(CachedLyricLine.init)
        self.large = large
        let config = Preferences.shared.config
        let initialDelay = config.lyricsOffsetAuto
            ? Double(Daemon.shared.outputLatencyMs) / 1000
            : Double(config.lyricsOffsetMs) / 1000
        let now = UInt64(max(0, Daemon.shared.position() - initialDelay) * 1000)
        let hasIntro = (lines.first?.startMs ?? 0) >= 3000
        _active = State(initialValue: cues.active(at: now) ?? (hasIntro ? -1 : nil))
    }

    private func line(at position: TimeInterval) -> Int? {
        let now = UInt64(max(0, position - displayDelay) * 1000)
        return cues.active(at: now) ?? (intro ? -1 : nil)
    }

    var body: some View {
        let seekable = daemon.track?.seekable != false
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: large ? 30 : 22) {
                    if intro {
                        LyricLineView(
                            line: nil,
                            sungText: nil,
                            large: large,
                            style: style(-1),
                            seekable: seekable,
                            seek: {
                                guard seekable else { return }
                                detached = false
                                browsing = false
                                daemon.seek(to: 0)
                                follow(proxy, animated: true)
                            }
                        )
                        .id(-1)
                    }
                    ForEach(cachedLines.indices, id: \.self) { index in
                        let entry = cachedLines[index]
                        LyricLineView(
                            line: entry.line,
                            sungText: entry.sungText,
                            large: large,
                            style: style(index),
                            delay: displayDelay,
                            seekable: seekable,
                            seek: {
                                guard seekable else { return }
                                detached = false
                                browsing = false
                                active = cues.active(at: entry.line.startMs)
                                daemon.seek(to: max(0, Double(entry.line.startMs) / 1000 + seekOffset))
                                follow(proxy, animated: true)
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
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { newHeight in
                let firstMeasure = height == 0 && newHeight > 0
                if abs(newHeight - height) > 1 {
                    height = newHeight
                }
                if firstMeasure {
                    DispatchQueue.main.async {
                        follow(proxy, animated: false)
                        withAnimation(NowPlayingView.motion(reduced: reduceMotion)) { placed = true }
                    }
                }
            }
            .scrollIndicators(.never)
            .lyricsEdgeFade(large: large)
            .opacity(placed ? 1 : 0)
            .onAppear {
                if height > 0 {
                    follow(proxy, animated: false)
                    DispatchQueue.main.async {
                        withAnimation(NowPlayingView.motion(reduced: reduceMotion)) { placed = true }
                    }
                }
            }
            .onScrollPhaseChange { _, phase in
                let nowScrolling = phase == .tracking || phase == .interacting || phase == .decelerating
                if nowScrolling {
                    scrolling = true
                    browsing = true
                    detached = true
                } else if scrolling {
                    scrolling = false
                    detachGeneration += 1
                }
            }
            .task(id: detachGeneration) {
                guard detached, !scrolling else { return }
                try? await Task.sleep(for: .seconds(3.5))
                guard !Task.isCancelled, !scrolling, detached else { return }
                detached = false
                browsing = false
                follow(proxy, animated: true)
            }
            .background {
                LineClock(cues: cues, delay: displayDelay, inView: inView, line: line(at:), active: $active, backing: $backing)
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

    private func style(_ index: Int) -> LyricLineView.Style {
        if index == active {
            return .init(current: true, opacity: 1, scale: 1)
        }
        if backing.contains(index) {
            return .init(current: true, opacity: 0.8, scale: 1)
        }
        guard let active else {
            return .init(current: false, opacity: 0.48, scale: 0.98)
        }
        let distance = abs(index - active)
        let passed = index < active
        let opacity: Double = if browsing {
            passed ? 0.6 : 0.7
        } else {
            passed ? 0.38 : max(0.5 - Double(distance - 1) * 0.03, 0.38)
        }
        let scale: CGFloat = browsing ? 0.99 : 0.97
        return .init(current: false, opacity: opacity, scale: scale)
    }
}

/// When a word or syllable of the current line is sung, in milliseconds.
struct SungSpan: TextAttribute, Hashable {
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

/// Dims the words not yet sung and fills the current one from its leading edge.
struct SungFill: TextRenderer {
    /// The playhead in milliseconds, or nil to draw the line plain.
    var time: Double?
    var rightToLeft = false
    var opacity: Double = 1

    var animatableData: Double {
        get { opacity }
        set { opacity = newValue }
    }

    static let unsung = 0.42
    private static let transitionHalf: CGFloat = 3

    static func progress(_ span: SungSpan, at time: Double) -> Double {
        min(max((time - span.start) / (span.end - span.start), 0), 1)
    }

    /// A chunk can wrap or change font midway, so it fills over the summed width of its pieces.
    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        var bright = context
        bright.opacity *= opacity
        var dim = context
        dim.opacity *= Self.unsung
        var mid = context
        mid.opacity *= (opacity + Self.unsung) * 0.5

        var spanWidths: [SungSpan: CGFloat] = [:]
        if let time {
            for line in layout {
                for run in line {
                    guard let span = run[SungSpan.self] else { continue }
                    let progress = Self.progress(span, at: time)
                    if progress > 0 && progress < 1 {
                        spanWidths[span, default: 0] += run.typographicBounds.rect.width
                    }
                }
            }
        }

        var spanConsumed: [SungSpan: CGFloat] = [:]
        for line in layout {
            var runs = Array(line)
            if rightToLeft { runs.reverse() }
            for run in runs {
                guard let time, let span = run[SungSpan.self] else {
                    bright.draw(run)
                    continue
                }
                let spanProgress = Self.progress(span, at: time)
                if spanProgress >= 1 {
                    bright.draw(run)
                    continue
                }
                if spanProgress <= 0 {
                    dim.draw(run)
                    continue
                }
                let rawRect = run.typographicBounds.rect
                let totalWidth = spanWidths[span] ?? rawRect.width
                let consumed = spanConsumed[span, default: 0]
                spanConsumed[span] = consumed + rawRect.width

                let progress: Double
                if totalWidth > 0, rawRect.width > 0 {
                    let sweep = totalWidth * spanProgress
                    progress = min(max((sweep - consumed) / rawRect.width, 0), 1)
                } else {
                    progress = spanProgress
                }
                if progress >= 1 {
                    bright.draw(run)
                    continue
                }
                if progress <= 0 {
                    dim.draw(run)
                    continue
                }

                let bounds = rawRect.insetBy(dx: -2, dy: -6)
                let front = rightToLeft
                    ? rawRect.maxX - rawRect.width * progress
                    : rawRect.minX + rawRect.width * progress
                let half = Self.transitionHalf
                let low = max(bounds.minX, front - half)
                let high = min(bounds.maxX, front + half)

                if rightToLeft {
                    if high < bounds.maxX {
                        var lit = bright
                        lit.clip(to: Path(CGRect(x: high, y: bounds.minY, width: bounds.maxX - high, height: bounds.height)))
                        lit.draw(run)
                    }
                    if high > low {
                        var edge = mid
                        edge.clip(to: Path(CGRect(x: low, y: bounds.minY, width: high - low, height: bounds.height)))
                        edge.draw(run)
                    }
                    if low > bounds.minX {
                        var rest = dim
                        rest.clip(to: Path(CGRect(x: bounds.minX, y: bounds.minY, width: low - bounds.minX, height: bounds.height)))
                        rest.draw(run)
                    }
                } else {
                    if low > bounds.minX {
                        var lit = bright
                        lit.clip(to: Path(CGRect(x: bounds.minX, y: bounds.minY, width: low - bounds.minX, height: bounds.height)))
                        lit.draw(run)
                    }
                    if high > low {
                        var edge = mid
                        edge.clip(to: Path(CGRect(x: low, y: bounds.minY, width: high - low, height: bounds.height)))
                        edge.draw(run)
                    }
                    if high < bounds.maxX {
                        var rest = dim
                        rest.clip(to: Path(CGRect(x: high, y: bounds.minY, width: bounds.maxX - high, height: bounds.height)))
                        rest.draw(run)
                    }
                }
            }
        }
    }
}

/// The line being sung. It has its own hosting view, so its ticks don't lay out the window.
private struct IsolatedSungLine: View {
    let sungText: Text
    let large: Bool
    let delay: TimeInterval
    let opacity: Double
    let rightToLeft: Bool
    let colorScheme: ColorScheme
    var backing = false
    var opposite = false

    var body: some View {
        TimelineView(.animation(paused: !Daemon.shared.advancing || !lyricsInView(large: large))) { _ in
            sungText
                .textRenderer(SungFill(
                    time: max(0, Daemon.shared.position() - delay) * 1000,
                    rightToLeft: rightToLeft,
                    opacity: opacity
                ))
                .font(LyricsType.font(large: large, backing: backing))
                .lineSpacing(large ? 4 : 2)
                .multilineTextAlignment(opposite ? .trailing : .leading)
                .foregroundStyle(.primary)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: opposite ? .topTrailing : .topLeading)
        }
        .environment(\.colorScheme, colorScheme)
        .environment(\.layoutDirection, rightToLeft ? .rightToLeft : .leftToRight)
    }
}

private struct LyricLineButtonStyle: ButtonStyle {
    let seekable: Bool
    @State private var hovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background {
                if seekable && (configuration.isPressed || hovering) {
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .fill(.primary.opacity(configuration.isPressed ? 0.12 : 0.06))
                }
            }
            .contentShape(.rect(cornerRadius: 12, style: .continuous))
            .onHover { hovering = $0 }
            .animation(reduceMotion ? nil : .easeOut(duration: 0.12), value: hovering)
            .animation(reduceMotion ? nil : .easeOut(duration: 0.08), value: configuration.isPressed)
    }
}

private struct LyricLineView: View {
    struct Style: Equatable {
        var current: Bool
        var opacity: Double
        var scale: CGFloat
    }

    /// The line, or nil for the gap before the first one.
    let line: Kopuz_V1_LyricLine?
    let sungText: Text?
    let large: Bool
    let style: Style
    var delay: TimeInterval = 0
    var seekable = true
    let seek: () -> Void
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @Environment(\.layoutDirection) private var layoutDirection
    @Environment(\.colorScheme) private var colorScheme

    /// Sized by `sungText` itself, so the hosted line wraps the same way.
    var body: some View {
        let trimmedText = line?.text.trimmingCharacters(in: .whitespaces) ?? ""
        let backing = line?.background == true
        let opposite = line?.oppositeTurn == true
        let corner: Alignment = opposite ? .topTrailing : .topLeading
        Button(action: seek) {
            VStack(alignment: opposite ? .trailing : .leading, spacing: 4) {
                if let line, !trimmedText.isEmpty {
                    Group {
                        if Preferences.shared.config.preferWordSyncedLyrics, let sungText, style.current {
                            sungText
                                .font(LyricsType.font(large: large, backing: backing))
                                .lineSpacing(large ? 4 : 2)
                                .multilineTextAlignment(opposite ? .trailing : .leading)
                                .frame(maxWidth: .infinity, alignment: corner)
                                .fixedSize(horizontal: false, vertical: true)
                                .hidden()
                                .overlay(alignment: corner) {
                                    IsolatedHost {
                                        IsolatedSungLine(
                                            sungText: sungText,
                                            large: large,
                                            delay: delay,
                                            opacity: style.opacity,
                                            rightToLeft: layoutDirection == .rightToLeft,
                                            colorScheme: colorScheme,
                                            backing: backing,
                                            opposite: opposite
                                        )
                                    }
                                }
                        } else {
                            Text(line.text)
                                .font(LyricsType.font(large: large, backing: backing))
                                .lineSpacing(large ? 4 : 2)
                                .multilineTextAlignment(opposite ? .trailing : .leading)
                                .foregroundStyle(.primary.opacity(style.opacity))
                        }
                    }
                    if line.hasRomanized, !line.romanized.isEmpty {
                        Text(line.romanized)
                            .foregroundStyle(.primary.opacity(style.opacity * 0.72))
                            .font(LyricsType.reading(large: large))
                            .multilineTextAlignment(opposite ? .trailing : .leading)
                    }
                } else {
                    PulsingDots(large: large, active: style.current, opacity: style.opacity)
                }
            }
            .scaleEffect(reduceMotion ? 1 : style.scale, anchor: opposite ? .trailing : .leading)
            .animation(reduceMotion ? nil : .easeOut(duration: style.current ? 0.2 : 0.25), value: style)
            .frame(maxWidth: .infinity, alignment: opposite ? .trailing : .leading)
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
        }
        .buttonStyle(LyricLineButtonStyle(seekable: seekable))
        .padding(.horizontal, -10)
        .accessibilityAddTraits(style.current ? .isSelected : [])
        .accessibilityHint("Seek to line")
        .contextMenu {
            if !trimmedText.isEmpty {
                Button("Copy Line", systemImage: "doc.on.doc") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(trimmedText, forType: .string)
                }
            }
        }
    }

    private var reduceMotion: Bool {
        Preferences.shared.config.reduceAnimations || accessibilityReduceMotion
    }
}

/// Three dots that breathe during an instrumental gap, in a hosting view of their own like the line.
private struct PulsingDots: View {
    let large: Bool
    let active: Bool
    let opacity: Double
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        let size: CGFloat = large ? 12 : 9
        let width = size * 3 + size * 0.7 * 2 + 8
        let height: CGFloat = large ? 40 : 28
        Group {
            if pulsing {
                Color.clear
                    .frame(width: width, height: height)
                    .overlay(alignment: .leading) {
                        IsolatedHost {
                            PulsingDotsBody(
                                size: size,
                                large: large,
                                opacity: opacity,
                                colorScheme: colorScheme
                            )
                        }
                    }
            } else {
                HStack(spacing: size * 0.7) {
                    ForEach(0..<3, id: \.self) { _ in
                        Circle().frame(width: size, height: size)
                    }
                }
                .foregroundStyle(.primary.opacity(opacity))
                .frame(height: height, alignment: .leading)
            }
        }
        .accessibilityLabel("Instrumental")
    }

    private var pulsing: Bool {
        active && lyricsInView(large: large) && !(Preferences.shared.config.reduceAnimations || accessibilityReduceMotion)
    }
}

private struct PulsingDotsBody: View {
    let size: CGFloat
    let large: Bool
    let opacity: Double
    let colorScheme: ColorScheme

    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 30, paused: !Daemon.shared.advancing || !lyricsInView(large: large))) { context in
            let t = context.date.timeIntervalSinceReferenceDate
            HStack(spacing: size * 0.7) {
                ForEach(0..<3, id: \.self) { index in
                    let phase = (sin(t * 3.2 - Double(index) * 0.7) + 1) / 2
                    Circle()
                        .frame(width: size, height: size)
                        .opacity(0.45 + phase * 0.55)
                        .scaleEffect(0.8 + phase * 0.25)
                }
            }
            .foregroundStyle(.primary.opacity(opacity))
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        }
        .environment(\.colorScheme, colorScheme)
    }
}
