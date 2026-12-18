import SwiftUI
import Testing
@testable import Kopuz

@Test @MainActor func guideAndOrderingRespectTextAndModifiers() {
    #expect(AppDelegate.opensGuide("?", modifiers: .shift, editing: false))
    #expect(!AppDelegate.opensGuide("?", modifiers: [], editing: true))
    #expect(!AppDelegate.opensGuide("?", modifiers: .command, editing: false))
    #expect(Pins.reordered(["a", "b"], moving: "b", by: -1) == ["b", "a"])
    #expect(Pins.reordered(["a", "b"], moving: "a", by: -1) == nil)
}

@Test @MainActor func shortcutNavigationUsesOnlyFilteredRowsAndReloadsSavedOverrides() throws {
    let rows: [Command] = [.volumeUp, .volumeDown]
    #expect(Shortcuts.neighbor(of: .volumeUp, down: true, in: rows) == .volumeDown)
    #expect(Shortcuts.neighbor(of: .volumeUp, down: false, in: rows) == nil)
    #expect(Shortcuts.neighbor(of: .next, down: true, in: rows) == nil)
    let suite = UUID().uuidString
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let first = Shortcuts(defaults: defaults)
    let second = Shortcuts(defaults: defaults)
    let binding = KeyCombo("j", shift: true)
    #expect(first.set(.next, to: binding) == nil)
    second.reload()
    #expect(second.label(.next) == binding.label)
    first.resetAll()
    second.reload()
    #expect(second.combo(.next) == Command.next.standard)
    if let key = Shortcuts.shared.label(.next) { #expect(Command.next.tooltip.contains(key)) }
}

@Test func resetGroupsCoverTheInterfaceOnceInDisplayOrder() {
    #expect(InterfaceGroup.all.sections == [
        .general, .navigation, .sidebar, .panel, .home, .library, .notifications, .palette,
        .player, .nowPlaying, .shortcuts
    ])
    for group in InterfaceGroup.all.sections { #expect(group.sections == [group]) }
}

@Test @MainActor func versionCopiesTheBuildAndOperatingSystem() {
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    #expect(LogReport.copy("1.2.3", to: board))
    #expect(board.string(forType: .string) == LogReport.summary("1.2.3"))
}

@Test @MainActor func playbackMenusUseTheSharedLanguageCatalogs() throws {
    #expect(Strings.languages.count >= 28)
    let menu = NSMenu()
    PlaybackMenu.shared.menuNeedsUpdate(menu)
    #expect(menu.items.last?.title == fluent("tray_quit"))
    for code in Strings.languages.keys {
        let catalog = try String(contentsOf: Strings.directory.appending(path: code + ".ftl"), encoding: .utf8)
        let values = Strings.parse(catalog)
        for key in ["play", "pause", "tray_quit", "tray_show_hide", "menu_hide", "keyboard_shortcuts"] {
            #expect(values[key]?.isEmpty == false)
        }
    }
}

@Test @MainActor func fixedShortcutsRemainReservedAfterConflictsAndReloads() throws {
    let suite = UUID().uuidString
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let bindings = Shortcuts(defaults: defaults)
    for name in ["command+q", "command+w", "command+h", "command+m", "command+,", "command+a",
                 "command+f", "control+command+f", "control+command+s", "control+m", "control+tab",
                 "option+up", "space"] {
        let combo = try #require(KeyCombo(stored: name))
        #expect(combo.reserved)
        bindings.set(.next, to: combo, reassign: true)
        #expect(bindings.combo(.next) == Command.next.standard)
    }
    #expect(Command.allCases.compactMap(\.standard).allSatisfy { !$0.reserved })
    #expect(!AppDelegate.reservesSpace(NSTableView()))
    #expect(AppDelegate.reservesSpace(NSButton()))
    #expect(AppDelegate.reservesSpace(NSTextField()))
}

/// KEYS-05, PL-53: the playlists panel has its own command, apart from the whole sidebar's.
@Test @MainActor func playlistsPanelCommandTogglesOnlyThePanel() {
    let layout = SidebarLayout.shared
    let before = layout.panel
    defer { layout.panel = before }
    #expect(Command.playlistsPanel.standard == KeyCombo("p", control: true))
    #expect(KeyCombo(stored: "control+command+s") != Command.playlistsPanel.standard)
    #expect(Command.allCases.filter { $0.standard == Command.playlistsPanel.standard } == [.playlistsPanel])
    Command.playlistsPanel.run()
    #expect(layout.panel == !before)
    Command.playlistsPanel.run()
    #expect(layout.panel == before)
}

@Test func commandMatchesReserveFourPluginRows() {
    func row(_ id: String) -> PaletteItem { .init(id: id, section: .commands, title: id) {} }
    let builtIn = (0..<11).map { row("builtin-\($0)") }
    let plugin = (0..<6).map { row("plugin-\($0)") }
    let result = PaletteItem.commandRows(builtIn + plugin)
    #expect(result.map(\.id) == builtIn.prefix(8).map(\.id) + plugin.prefix(4).map(\.id))
}

@Test @MainActor func artistSongsSortByAlbumKeepEachAlbumsRunningOrder() {
    func song(_ title: String, _ album: String, disc: UInt32, number: UInt32, ms: UInt64 = 0) -> Track {
        .with {
            $0.title = title
            $0.album = album
            $0.discNumber = disc
            $0.trackNumber = number
            $0.durationMs = ms
        }
    }
    let tracks = [
        song("Zed", "B", disc: 1, number: 2, ms: 3), song("Alpha", "B", disc: 2, number: 1, ms: 1),
        song("Mid", "A", disc: 1, number: 9, ms: 2), song("Beta", "B", disc: 1, number: 1, ms: 4),
    ]
    #expect(sortedSongs(tracks, by: .album, descending: false).map(\.title) == ["Mid", "Beta", "Zed", "Alpha"])
    #expect(sortedSongs(tracks, by: .album, descending: true).map(\.title) == ["Beta", "Zed", "Alpha", "Mid"])
    #expect(sortedSongs(tracks, by: .title, descending: false).map(\.title) == ["Alpha", "Beta", "Mid", "Zed"])
    #expect(sortedSongs(tracks, by: .duration, descending: true).map(\.title) == ["Beta", "Zed", "Mid", "Alpha"])
}

@Test @MainActor func pageWidthCapsTheContentAndLeavesNarrowPagesAlone() {
    #expect(SplitPage.margin(width: 1600, cap: 1400) == 100)
    #expect(SplitPage.margin(width: 1200, cap: 1400) == 0)
    #expect(SplitPage.margin(width: 2400, cap: 0) == 0)
    #expect(SplitPage.margin(width: 2400, cap: 1920) == 240)
}
