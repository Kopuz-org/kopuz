import AppKit
import SwiftUI
import KopuzProto
import Testing
@testable import Kopuz

/// The keys and clicks of track lists, grids, the songs table and the sidebar, through the same
/// functions the views call.
@MainActor
struct SelectionTests {
    private func key(_ code: UInt16, _ flags: NSEvent.ModifierFlags, in window: NSWindow) throws -> NSEvent {
        try #require(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0,
                                      windowNumber: window.windowNumber, context: nil, characters: "",
                                      charactersIgnoringModifiers: "", isARepeat: false, keyCode: code))
    }

    /// A track list of `count` rows, pressed one key at a time.
    private struct List {
        var rows = RowSelection()
        var count = 5
        var reorderable = false
        var deletes = false

        mutating func press(_ key: KeyEquivalent, _ modifiers: EventModifiers = []) -> TrackKeyCommand? {
            rows.key(key, modifiers: modifiers, count: count, reorderable: reorderable, deletes: deletes)
        }
    }

    @Test func arrowsAndReturnMoveTheCursorAndPlayOrTick() {
        var list = List()
        var command = list.press(.upArrow)
        #expect(command == .moved(4))
        list = List()
        command = list.press(.downArrow)
        #expect(command == .moved(0))
        command = list.press(.upArrow)
        #expect(command == .moved(0))
        command = list.press(.return)
        #expect(command == .play(0))
        command = list.press(.downArrow, .shift)
        #expect(command == .moved(1))
        #expect(list.rows.picked == IndexSet([0, 1]))
        command = list.press(.return)
        #expect(command == .selected)
        #expect(list.rows.picked == IndexSet([0]))
    }

    @Test func selectAllEscapeAndVerbsActOnTheSelectionOrTheCursorRow() {
        var list = List(deletes: true)
        var command = list.press(.escape)
        #expect(command == nil)
        command = list.press(.return, .shift)
        #expect(command == nil)
        command = list.press("a", .command)
        #expect(command == .selected)
        #expect(list.rows.picked.count == 5)
        command = list.press("a", .control)
        #expect(command == .selected)
        command = list.press(.escape)
        #expect(command == .selected)
        #expect(list.rows.picked.isEmpty)
        list.rows.cursor = 2
        command = list.press(.return, .shift)
        #expect(command == .playNext([2]))
        command = list.press(.return, .control)
        #expect(command == .enqueue([2]))
        command = list.press("d", .control)
        #expect(command == .favorite([2]))
        list.deletes = false
        command = list.press(.delete)
        #expect(command == nil)
        list.deletes = true
        _ = list.rows.click(3, command: true, shift: false)
        command = list.press(.delete)
        #expect(command == .delete([3]))
        #expect(list.rows.picked.isEmpty)
    }

    @Test func optionArrowsMoveOneRowOfAReorderableList() {
        var list = List(count: 4)
        list.rows.cursor = 1
        var command = list.press(.downArrow, .option)
        #expect(command == nil)
        list.reorderable = true
        command = list.press(.downArrow, .option)
        #expect(command == .reorder(from: 1, to: 2))
        #expect(list.rows.cursor == 2)
        command = list.press(.upArrow, .option)
        #expect(command == .reorder(from: 2, to: 1))
        list.rows.cursor = 3
        command = list.press(.downArrow, .option)
        #expect(command == nil)
        list.rows.selectAll(4)
        command = list.press(.upArrow, .option)
        #expect(command == nil)
    }

    @Test func tileClicksOpenPickAndRange() {
        var tiles = RowSelection()
        var opened = tiles.click(2, command: false, shift: false)
        #expect(opened)
        #expect(tiles.picked.isEmpty && tiles.cursor == 2)
        opened = tiles.click(2, command: true, shift: false)
        #expect(!opened)
        #expect(tiles.picked == IndexSet([2]))
        opened = tiles.click(5, command: false, shift: true)
        #expect(!opened)
        #expect(tiles.picked == IndexSet(2...5))
        opened = tiles.click(3, command: false, shift: false)
        #expect(!opened)
        #expect(tiles.picked == IndexSet([2, 4, 5]))
        var fresh = RowSelection()
        opened = fresh.click(1, command: false, shift: true)
        #expect(!opened)
        #expect(fresh.picked == IndexSet([1]))
    }

    private func playlist(_ id: String, _ name: String, keys: [String], art: Bool = false) -> Playlist {
        .with {
            $0.id = id
            $0.name = name
            $0.trackKeys = keys
            if art { $0.artwork = .with { $0.target.playlist = id } }
        }
    }

    @Test func playlistCardsLeadWithSortedFoldersAndSayWhatTheServerHolds() {
        let playlists = [playlist("p1", "Road", keys: ["a", "b"], art: true), playlist("p2", "Bus", keys: ["c"]),
                         playlist("p3", "Train", keys: ["a", "b", "c"])]
        let folders: [Kopuz_V1_PlaylistFolderInfo] = [
            .with { $0.id = "f1"; $0.name = "Work"; $0.playlistIds = ["p3"] },
            .with { $0.id = "f2"; $0.name = "Away"; $0.playlistIds = ["p1", "p2"] },
        ]
        let local = LibraryCard.playlists(playlists, folders: folders, inside: nil, filter: .init(), sort: .title,
                                          descending: true, server: false, downloads: ["a"])
        #expect(local.map(\.title) == ["Work", "Away"])
        #expect(local[1].subtitle == fluent("playlist_folder_count", ["count": "2"]))
        #expect(local[1].artwork == playlists[0].artwork)
        #expect(local[1].route == .playlistFolder("f2"))
        let server = LibraryCard.playlists(playlists, folders: folders, inside: nil, filter: .init(), sort: .songs,
                                           descending: false, server: true, downloads: ["a", "c"])
        #expect(server.map(\.title) == ["Bus", "Road", "Train"])
        #expect(server[0].subtitle == fluent("server_playlist_detail", ["detail": counted(1, .song)]))
        #expect(server.map(\.downloaded) == [1, 1, 2])
    }

    private func window(_ keys: [String], loaded: Int) -> SongWindow {
        let request = SongRequest(source: nil, filter: .init(), sort: SongOrder(field: .added), grouping: nil,
                                  genres: false, generation: 0, recents: 0, favorites: 0, retry: 0)
        let rows = (0..<loaded).map { index in LibrarySong(id: index, track: .with { $0.key = keys[index] }) }
        return SongWindow(request: request, total: keys.count, stats: .init(), rows: rows)
    }

    @Test func aRefetchKeepsPickedSongsUntilTheWholeListingSaysTheyAreGone() {
        let old = window(["a", "b", "c", "d"], loaded: 4)
        let listing = ["x", "a", "d", "b"]
        var new = window(listing, loaded: 2)
        let carried = new.carry([0, 3], kept: [], from: old)
        #expect(carried.rows == [1])
        #expect(carried.kept == ["d"])
        new.pages[0] = listing.indices.map { index in LibrarySong(id: index, track: .with { $0.key = listing[index] }) }
        let adopted = new.adopt(Array(new.pages[0]!.suffix(2)), kept: ["d", "gone"])
        #expect(adopted.rows == [2])
        #expect(adopted.kept.isEmpty)
        #expect(new.carry([0, 1, 2, 3], kept: [], from: old).rows == Set(0..<4))
    }

    @Test func optionArrowsMoveTheSelectedPlaylistInTheSidebar() throws {
        _ = NSApplication.shared
        let window = NSWindow(contentRect: NSRect(x: -4000, y: -4000, width: 400, height: 300),
                              styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        #expect(Pins.movement(try key(126, [.option, .numericPad, .function], in: window)) == -1)
        #expect(Pins.movement(try key(125, .option, in: window)) == 1)
        #expect(Pins.movement(try key(126, [.option, .shift], in: window)) == nil)
        #expect(Pins.movement(try key(126, [], in: window)) == nil)

        let suite = "test.panel.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let layout = SidebarLayout(defaults: defaults)
        let playlists = [playlist("p1", "One", keys: []), playlist("p2", "Two", keys: []), playlist("p3", "Three", keys: [])]
        let folders: [Kopuz_V1_PlaylistFolderInfo] = [.with { $0.id = "f"; $0.name = "F"; $0.playlistIds = ["p3"] }]
        var ids = layout.panelIDs(playlists: playlists, folders: folders)
        #expect(ids == ["folder:f", "playlist:p1", "playlist:p2"])
        #expect(layout.move(playlist: "p2", by: -1, panel: ids, pins: .shared))
        ids = layout.panelIDs(playlists: playlists, folders: folders)
        #expect(ids == ["folder:f", "playlist:p2", "playlist:p1"])
        #expect(SidebarLayout(defaults: defaults).panelOrder == ids)
        #expect(!layout.move(playlist: "p3", by: 1, panel: ids, pins: .shared))

        let shell = Shell()
        shell.select(.playlist("p1"))
        #expect(!shell.sidebarShortcut(try key(126, .option, in: window)))
    }
}
