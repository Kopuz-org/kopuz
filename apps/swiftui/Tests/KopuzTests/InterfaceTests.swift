import SwiftUI
import Testing
@testable import Kopuz

@Test @MainActor func guideAndOrderingRespectTextAndModifiers() {
    #expect(AppDelegate.opensGuide("?", modifiers: .shift, editing: false))
    #expect(!AppDelegate.opensGuide("?", modifiers: [], editing: true))
    #expect(!AppDelegate.opensGuide("?", modifiers: .command, editing: false))
    #expect(Pins.movement(for: .upArrow, modifiers: [.option, .numericPad]) == -1)
    #expect(Pins.movement(for: .downArrow, modifiers: .option) == 1)
    #expect(Pins.movement(for: .upArrow, modifiers: [.option, .command]) == nil)
    #expect(Pins.movement(for: .upArrow, modifiers: []) == nil)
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
