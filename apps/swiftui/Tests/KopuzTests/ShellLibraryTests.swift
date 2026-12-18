import AppKit
import Testing
@testable import Kopuz

/// The window's own key and mouse handlers, driven with constructed events in an offscreen window.
@MainActor
struct ShellLibraryTests {
    private func window() -> NSWindow {
        _ = NSApplication.shared
        let window = NSWindow(contentRect: NSRect(x: -4000, y: -4000, width: 400, height: 300),
                              styleMask: [.titled, .closable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        return window
    }

    private func key(_ code: UInt16, _ characters: String, _ flags: NSEvent.ModifierFlags = [], in window: NSWindow) throws -> NSEvent {
        try #require(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0,
                                      windowNumber: window.windowNumber, context: nil, characters: characters,
                                      charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code))
    }

    @Test func mouseButtonsFourAndFiveGoBackAndForward() {
        let shell = Shell()
        shell.select(.albums)
        shell.select(.library)
        #expect(shell.navigate(mouseButton: 3))
        #expect(shell.section == .albums)
        #expect(shell.navigate(mouseButton: 4))
        #expect(shell.section == .library)
        #expect(!shell.navigate(mouseButton: 2))
        #expect(shell.section == .library)
    }

    @Test func controlTabCyclesFacetsAndSlashFocusesTheFilter() throws {
        let window = window()
        defer { window.close() }
        let previous = PlayerWindow.library
        PlayerWindow.library = window
        defer { PlayerWindow.library = previous }
        let shell = Shell()
        shell.select(.artists)
        #expect(shell.libraryShortcut(try key(48, "\t", .control, in: window)))
        #expect(shell.section == .playlists)
        #expect(shell.libraryShortcut(try key(48, "\t", [.control, .shift], in: window)))
        #expect(shell.section == .artists)
        shell.select(.playlists)
        #expect(shell.libraryShortcut(try key(48, "\t", [.control, .shift], in: window)))
        #expect(shell.section == .artists)
        let focus = shell.focusFilter
        #expect(shell.libraryShortcut(try key(44, "/", in: window)))
        #expect(shell.focusFilter != focus)
        shell.select(.home)
        #expect(!shell.libraryShortcut(try key(48, "\t", .control, in: window)))
    }

    @Test func escapeInTheMiniPlayerClosesIt() throws {
        let mini = window()
        mini.orderFront(nil)
        let previous = PlayerWindow.mini
        PlayerWindow.mini = mini
        defer { PlayerWindow.mini = previous; mini.close() }
        #expect(PlayerWindow.escape(try key(53, "\u{1b}", in: mini)))
        #expect(!mini.isVisible)
    }

    @Test func spaceInAPlayerWindowPlaysUnlessATextFieldHasIt() throws {
        let mini = window()
        defer { mini.close() }
        #expect(AppDelegate.takesSpace(try key(49, " ", in: mini)))
        #expect(!AppDelegate.takesSpace(try key(49, " ", .command, in: mini)))
        let field = NSTextField()
        mini.contentView?.addSubview(field)
        mini.makeFirstResponder(field)
        #expect(!AppDelegate.takesSpace(try key(49, " ", in: mini)))
    }

    @Test func listeningFollowsWindowHeightUntilTheFirstChoice() {
        let shell = Shell()
        #expect(!shell.showsStatistics)
        shell.roomForStatistics = true
        #expect(shell.showsStatistics)
        shell.showsStatistics.toggle()
        shell.select(.home)
        shell.select(.stats)
        #expect(!shell.showsStatistics)
        shell.showsStatistics.toggle()
        shell.roomForStatistics = false
        #expect(shell.showsStatistics)
        #expect(!Shell().showsStatistics)
    }

    @Test func playlistRailSnapsWithHysteresisAndRemembersItsWidth() throws {
        let suite = "test.rail.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let layout = SidebarLayout(defaults: defaults)
        layout.right = true
        for (proposed, expected) in [(150, 150), (149, 72), (180, 72), (181, 181), (500, 420), (239, 239)] {
            layout.resizePanel(to: proposed)
            #expect(layout.width == expected)
            #expect(layout.panelWidths.contains(expected))
            #expect(SidebarLayout(defaults: defaults).width == expected)
        }
        layout.resizePanel(to: 100)
        layout.right = false
        #expect(layout.panelWidth == 190)
        #expect(!layout.panelWidths.contains(SidebarLayout.rail))
        layout.right = true
        #expect(layout.panelWidth == SidebarLayout.rail)
    }

    @Test func resettingThePlaylistOrderOffersUndo() throws {
        let suite = "test.sidebar.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let layout = SidebarLayout(defaults: defaults)
        layout.panelOrder = ["playlist:b", "playlist:a"]
        layout.resetPanelOrder()
        #expect(layout.panelOrder.isEmpty)
        let notice = try #require(Daemon.shared.notices.visible.first { $0.text == fluent("panel_order_reset") })
        let undo = try #require(notice.undo)
        undo()
        #expect(layout.panelOrder == ["playlist:b", "playlist:a"])
    }

    @Test func gridArrowsMoveByTileAndRowAndTypingJumps() {
        #expect(GridCursor.move(nil, key: .rightArrow, columns: 4, count: 10) == 0)
        #expect(GridCursor.move(1, key: .downArrow, columns: 4, count: 10) == 5)
        #expect(GridCursor.move(8, key: .downArrow, columns: 4, count: 10) == 9)
        #expect(GridCursor.move(5, key: .upArrow, columns: 4, count: 10) == 1)
        #expect(GridCursor.move(0, key: .leftArrow, columns: 4, count: 10) == 0)
        var typing = GridCursor()
        let titles = ["Across the Sound", "Bronze", "Breakwater", "Clarity"]
        let start = ContinuousClock.now
        #expect(typing.type("B", in: titles, now: start) == 1)
        #expect(typing.type("r", in: titles, now: start + .milliseconds(300)) == 1)
        #expect(typing.type("e", in: titles, now: start + .milliseconds(600)) == 2)
        #expect(typing.type("c", in: titles, now: start + .milliseconds(1600)) == 3)
    }

    @Test func narrowTablesShedOptionalColumnsInGPUIsOrder() {
        let standard: [SongField] = [.artist, .album, .duration]
        #expect(SongField.shed(standard, width: 900).isEmpty)
        #expect(SongField.shed(standard, width: 600) == [.album])
        #expect(SongField.shed(standard + [.genre, .plays], width: 760) == [.genre])
        #expect(SongField.shed(standard + [.genre, .plays], width: 700) == [.genre, .plays])
        #expect(SongField.shed(standard, width: 300) == [.album, .artist])
    }

    @Test func columnMovesReachTheTablesCustomization() throws {
        let key = "test.columns.\(UUID().uuidString)"
        defer { UserDefaults.standard.removeObject(forKey: key) }
        #expect(SongColumns.reorders)
        let columns = SongColumns(key)
        let ids = SongField.columnIDs
        let shown = ["title", "Artist", "Album", "Time"]
        #expect(columns.order(ids) == ids)
        columns.move("Album", left: true, shown: shown, standard: ids)
        #expect(columns.order(ids).filter(shown.contains) == ["title", "Album", "Artist", "Time"])
        columns.move("title", left: false, shown: shown, standard: ids)
        #expect(columns.order(ids).filter(shown.contains) == ["Album", "title", "Artist", "Time"])
        columns.move("Time", left: false, shown: shown, standard: ids)
        #expect(columns.order(ids).filter(shown.contains) == ["Album", "title", "Artist", "Time"])
        let saved = try JSONEncoder().encode(columns.value)
        let decoded = try JSONDecoder().decode(SongColumns.Value.self, from: saved)
        #expect(decoded == columns.value)
        #expect(String(decoding: saved, as: UTF8.self).contains("columnOrder"))
    }
}
