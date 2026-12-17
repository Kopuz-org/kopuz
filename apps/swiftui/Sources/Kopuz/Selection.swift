import KopuzProto
import SwiftUI
import UniformTypeIdentifiers

enum TrackShortcut: Equatable {
    case selectAll, clear, play, playNext, enqueue, favorite, delete

    init?(_ key: KeyEquivalent, modifiers: EventModifiers) {
        let flags = modifiers.intersection([.command, .control, .shift, .option])
        switch (key, flags) {
        case ("a", .command), ("a", .control): self = .selectAll
        case (.escape, []): self = .clear
        case (.return, []): self = .play
        case (.return, .shift): self = .playNext
        case (.return, .command), (.return, .control): self = .enqueue
        case ("d", .command), ("d", .control): self = .favorite
        case (.delete, []), (.deleteForward, []): self = .delete
        default: return nil
        }
    }
}

/// Positions distinguish repeated occurrences of a song in one playlist.
struct RowSelection: Equatable {
    private(set) var picked = IndexSet()
    private var anchor: Int?
    private var base = IndexSet()
    var cursor: Int?

    func movableRow(by step: Int, count: Int) -> Int? {
        guard picked.count <= 1, let row = picked.first ?? cursor, (0..<count).contains(row),
              (0..<count).contains(row + step) else { return nil }
        return row
    }

    mutating func clear() {
        picked = []
        anchor = nil
        base = []
    }

    mutating func selectAll(_ count: Int) {
        clear()
        picked = IndexSet(integersIn: 0..<count)
        cursor = cursor ?? picked.first
    }

    mutating func pick(_ index: Int, extending: Bool) {
        cursor = index
        if extending, let anchor, !picked.isEmpty {
            picked = base
            picked.insert(integersIn: min(anchor, index)...max(anchor, index))
        } else {
            if picked.contains(index) { picked.remove(index) } else { picked.insert(index) }
            anchor = index
            base = picked
        }
    }

    /// A click on a row or tile. Command or Shift, or any click while something is picked, picks;
    /// a plain click only moves the cursor and answers true, for the caller to open or play.
    mutating func click(_ index: Int, command: Bool, shift: Bool) -> Bool {
        guard !command, !shift, picked.isEmpty else {
            pick(index, extending: shift)
            return false
        }
        cursor = index
        return true
    }

    /// What the keys act on: the picked rows, else the cursor row.
    var targets: IndexSet {
        picked.isEmpty ? cursor.map { IndexSet(integer: $0) } ?? [] : picked
    }

    /// A key pressed in a list of `count` rows. `reorderable` lets Option and an arrow move the
    /// cursor row; `deletes` says whether Delete has anything to do on this list.
    mutating func key(_ key: KeyEquivalent, modifiers: EventModifiers, count: Int,
                      reorderable: Bool, deletes: Bool) -> TrackKeyCommand? {
        guard count > 0 else { return nil }
        if key == .upArrow || key == .downArrow {
            guard modifiers.intersection([.command, .control]).isEmpty else { return nil }
            let step = key == .downArrow ? 1 : -1
            if modifiers.contains(.option) {
                guard reorderable, let row = movableRow(by: step, count: count) else { return nil }
                clear()
                cursor = row + step
                return .reorder(from: row, to: row + step)
            }
            let target = cursor.map { min(max($0 + step, 0), count - 1) } ?? (step < 0 ? count - 1 : 0)
            if modifiers.contains(.shift) {
                if picked.isEmpty { pick(cursor ?? target, extending: false) }
                pick(target, extending: true)
            }
            cursor = target
            return .moved(target)
        }
        guard let shortcut = TrackShortcut(key, modifiers: modifiers) else { return nil }
        let rows = targets
        switch shortcut {
        case .selectAll:
            selectAll(count)
            return .selected
        case .clear:
            guard !picked.isEmpty else { return nil }
            clear()
            return .selected
        case .play:
            guard let cursor, cursor < count else { return nil }
            guard picked.isEmpty else {
                pick(cursor, extending: false)
                return .selected
            }
            return .play(cursor)
        case .playNext, .enqueue, .favorite, .delete:
            guard !rows.isEmpty, shortcut != .delete || deletes else { return nil }
            clear()
            switch shortcut {
            case .playNext: return .playNext(rows)
            case .enqueue: return .enqueue(rows)
            case .favorite: return .favorite(rows)
            default: return .delete(rows)
            }
        }
    }

    mutating func reconcile<ID: Hashable>(old: [ID], new: [ID]) {
        guard old != new else { return }
        let all = !old.isEmpty && picked.count == old.count
        var occurrences: [ID: Int] = [:]
        var keep: [ID: Set<Int>] = [:]
        for (index, id) in old.enumerated() {
            if picked.contains(index) { keep[id, default: []].insert(occurrences[id, default: 0]) }
            occurrences[id, default: 0] += 1
        }
        clear()
        if let cursor, !new.indices.contains(cursor) { self.cursor = nil }
        if all { selectAll(new.count); return }
        occurrences.removeAll(keepingCapacity: true)
        for (index, id) in new.enumerated() {
            if keep[id]?.contains(occurrences[id, default: 0]) == true { picked.insert(index) }
            occurrences[id, default: 0] += 1
        }
    }
}

enum TrackKeyCommand: Equatable {
    /// The cursor moved to this row; scroll it into view.
    case moved(Int)
    /// The selection changed in place.
    case selected
    case reorder(from: Int, to: Int)
    case play(Int)
    case playNext(IndexSet), enqueue(IndexSet), favorite(IndexSet), delete(IndexSet)
}

struct SongDragPayload: Codable, Transferable {
    let keys: [String]
    var playlistID: String?
    var row: Int?

    static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: UTType(exportedAs: "org.kopuz.songs"))
            .visibility(.ownProcess)
    }
}

struct SelectionBar<More: View>: View {
    let count: Int
    var delete: (() -> Void)?
    let clear: () -> Void
    let resolve: () async throws -> [Track]
    @ViewBuilder var more: More
    @State private var busy = false
    @State private var id = UUID()

    var body: some View {
        HStack(spacing: 12) {
            Text(fluent("mac_arg1_selected", ["v1": "\(count)"])).monospacedDigit().lineLimit(1)
            ViewThatFits(in: .horizontal) {
                actions.fixedSize()
                actions.labelStyle(.iconOnly)
            }
            .disabled(busy)
            if busy {
                ProgressView().controlSize(.small)
            } else {
                Menu(fluent("mac_more"), systemImage: "ellipsis") { more }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .labelStyle(.iconOnly)
                    .fixedSize()
                    .help(fluent("mac_more"))
            }
            Button(fluent("mac_clear_selection"), systemImage: "xmark.circle.fill", action: clear)
                .labelStyle(.iconOnly)
                .help(fluent("mac_clear_selection"))
                .disabled(busy)
        }
        .buttonStyle(.borderless)
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .glassCapsule()
        .padding(8)
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { Shell.shared.selectionBars[id] = $0 }
        .onDisappear { Shell.shared.selectionBars[id] = nil }
    }

    private var actions: some View {
        HStack(spacing: 12) {
            Button(fluent("play_next"), systemImage: "text.line.first.and.arrowtriangle.forward") {
                Task { await run { Daemon.shared.enqueue($0, next: true) } }
            }.help(fluent("play_next"))
            Button(fluent("add_to_queue"), systemImage: "text.line.last.and.arrowtriangle.forward") {
                Task { await run { Daemon.shared.enqueue($0, next: false) } }
            }.help(fluent("add_to_queue"))
            if Daemon.shared.capabilities.playlists != .none {
                AddToPlaylistMenu {
                    var picked: [Track] = []
                    await run { picked = $0 }
                    return picked
                }
                .fixedSize()
                .help(fluent("add_to_playlist"))
            }
            if Daemon.shared.capabilities.downloads {
                Button(fluent("downloader_download"), systemImage: "arrow.down.circle") {
                    Task { await run { Daemon.shared.download($0.filter { !$0.offline }.map(\.key)) } }
                }.help(fluent("downloader_download"))
            }
            if let delete {
                Button(fluent("delete") + "…", systemImage: "trash", role: .destructive, action: delete)
                    .help(Daemon.shared.capabilities.deleteTitle + "…")
            }
        }
    }

    private func run(_ action: ([Track]) -> Void) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            let tracks = try await resolve()
            guard !tracks.isEmpty, !Task.isCancelled else { return }
            action(tracks)
            clear()
        } catch {
            if !Task.isCancelled { Daemon.shared.raise(.failure(error)) }
        }
    }
}

struct TrackPicking {
    let selection: RowSelection
    let selected: [Track]
    let click: (Int) -> Void
    let selectAll: () -> Void
    let clear: () -> Void
    var remove: (() -> Void)?
}

extension EnvironmentValues {
    @Entry var trackPicking: TrackPicking?
}

struct SelectAllSongs: View {
    @Environment(\.trackPicking) private var picking
    var body: some View {
        if let picking {
            Button(Strings.label("select_all", "Select All"), systemImage: "checkmark.circle", action: picking.selectAll)
                .pageAction(circle: true)
                .labelStyle(.iconOnly)
                .accessibilityLabel(Strings.label("select_all", "Select All"))
                .help(Strings.label("select_all", "Select All"))
        }
    }
}

extension View {
    func trackSelection(_ tracks: [Track]?, deletable: Bool = false,
                        remove: ((IndexSet) -> Void)? = nil, move: ((Int, Int) -> Void)? = nil,
                        play: @escaping (Int) -> Void) -> some View {
        modifier(TrackSelection(tracks: tracks ?? [], deletable: deletable, remove: remove, move: move, play: play))
    }
}

private struct TrackSelection: ViewModifier {
    let tracks: [Track]
    let deletable: Bool
    var remove: ((IndexSet) -> Void)?
    var move: ((Int, Int) -> Void)?
    let play: (Int) -> Void
    @State private var selection = RowSelection()
    @FocusState private var focused: Bool
    private var daemon: Daemon { .shared }

    private func songs(_ indexes: IndexSet) -> [Track] {
        indexes.compactMap { tracks.indices.contains($0) ? tracks[$0] : nil }
    }

    private func selectAll() {
        focused = true
        selection.selectAll(tracks.count)
    }

    private func click(_ index: Int) {
        focused = true
        let flags = NSEvent.modifierFlags
        _ = selection.click(index, command: flags.contains(.command), shift: flags.contains(.shift))
    }

    func body(content: Content) -> some View {
        let picked = songs(selection.picked)
        let removal = remove.map { remove in
            { remove(selection.picked); selection.clear() }
        }
        let picking = TrackPicking(selection: selection, selected: picked, click: click,
                                   selectAll: selectAll, clear: { selection.clear() }, remove: removal)
        ScrollViewReader { proxy in
            content
                .environment(\.trackPicking, tracks.isEmpty ? nil : picking)
                .focusable(!tracks.isEmpty)
                .focusEffectDisabled()
                .focused($focused)
                // Edit > Select All, which also owns Command-A while the list has focus.
                .onCommand(#selector(NSText.selectAll(_:)), perform: selectAll)
                .onKeyPress(phases: [.down, .repeat]) { press in
                    handle(press) { proxy.scrollTo($0) }
                }
                .onChange(of: tracks) { old, new in
                    selection.reconcile(old: old.map(\.key), new: new.map(\.key))
                }
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    if !picked.isEmpty {
                        SelectionBar(count: picked.count, delete: deletable
                                     ? { daemon.confirmDelete(picked); selection.clear() } : nil,
                                     clear: { selection.clear() }, resolve: { picked }) {
                            TrackMenu(tracks: picked, play: { daemon.play(tracks: picked) },
                                      edits: RowEdits(remove: removal, delete: deletable))
                        }
                    }
                }
        }
    }

    private func handle(_ press: KeyPress, scroll: (Int) -> Void) -> KeyPress.Result {
        let arrow = press.key == .upArrow || press.key == .downArrow
        guard press.phase == .down || arrow,
              let command = selection.key(press.key, modifiers: press.modifiers, count: tracks.count,
                                          reorderable: move != nil, deletes: remove != nil || deletable)
        else { return .ignored }
        switch command {
        case .moved(let row):
            scroll(row)
        case .selected:
            break
        case .reorder(let from, let to):
            move?(from, to)
            scroll(to)
        case .play(let row):
            play(row)
        case .playNext(let rows), .enqueue(let rows):
            daemon.enqueue(songs(rows), next: command == .playNext(rows))
        case .favorite(let rows):
            let keys = Set(songs(rows).map(\.key))
            let favorite = !keys.allSatisfy { daemon.isFavorite($0) }
            for key in keys { daemon.setFavorite(key, favorite) }
        case .delete(let rows):
            if let remove { remove(rows) } else { daemon.confirmDelete(songs(rows)) }
        }
        return .handled
    }
}
