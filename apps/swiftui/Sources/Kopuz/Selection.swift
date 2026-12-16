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
                    .help(fluent("delete_from_disk") + "…")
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
            if !Task.isCancelled { Daemon.shared.raise(Notice(level: .error, text: Daemon.describe(error))) }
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
        if flags.contains(.command) || !selection.picked.isEmpty {
            selection.pick(index, extending: flags.contains(.shift))
        } else {
            selection.cursor = index
        }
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
                .onKeyPress(phases: [.down, .repeat]) { press in
                    handle(press) { proxy.scrollTo($0) }
                }
                .onChange(of: tracks) { old, new in
                    selection.reconcile(old: old.map(\.key), new: new.map(\.key))
                }
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    if !picked.isEmpty {
                        SelectionBar(count: picked.count, delete: deletable && daemon.capabilities.deleteFromDisk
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
        guard !tracks.isEmpty else { return .ignored }
        let flags = press.modifiers
        let index = selection.cursor ?? 0
        if press.key == .upArrow || press.key == .downArrow {
            guard flags.intersection([.command, .control]).isEmpty else { return .ignored }
            let step = press.key == .downArrow ? 1 : -1
            if flags.contains(.option) {
                guard let move, let row = selection.movableRow(by: step, count: tracks.count) else { return .ignored }
                selection.clear()
                selection.cursor = row + step
                move(row, row + step)
                scroll(row + step)
            } else {
                let target = selection.cursor == nil ? 0 : min(max(index + step, 0), tracks.count - 1)
                if flags.contains(.shift) {
                    if selection.picked.isEmpty { selection.pick(index, extending: false) }
                    selection.pick(target, extending: true)
                }
                selection.cursor = target
                scroll(target)
            }
            return .handled
        }
        guard press.phase == .down, let shortcut = TrackShortcut(press.key, modifiers: flags) else { return .ignored }
        let indexes = selection.picked.isEmpty ? IndexSet(integer: index) : selection.picked
        switch shortcut {
        case .clear:
            guard !selection.picked.isEmpty else { return .ignored }
            selection.clear()
        case .selectAll:
            selectAll()
        case .play:
            play(index)
        case .playNext, .enqueue:
            daemon.enqueue(songs(indexes), next: shortcut == .playNext)
            selection.clear()
        case .favorite:
            let keys = Set(songs(indexes).map(\.key))
            let favorite = !keys.allSatisfy { daemon.isFavorite($0) }
            for key in keys { daemon.setFavorite(key, favorite) }
            selection.clear()
        case .delete:
            guard selection.cursor != nil || !selection.picked.isEmpty else { return .ignored }
            if let remove {
                let alert = NSAlert()
                alert.messageText = fluent("mac_remove_arg1_from_the_playlist_question", ["v1": counted(indexes.count, .song)])
                alert.informativeText = fluent("mac_the_files_will_stay_in_your_library")
                alert.addButton(withTitle: fluent("remove"))
                alert.addButton(withTitle: fluent("cancel"))
                alert.buttons.first?.hasDestructiveAction = true
                guard alert.runModal() == .alertFirstButtonReturn else { return .handled }
                remove(indexes)
            } else if deletable && daemon.capabilities.deleteFromDisk {
                daemon.confirmDelete(songs(indexes))
            } else { return .ignored }
            selection.clear()
        }
        return .handled
    }
}
