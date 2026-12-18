#if KOPUZ_PERF
import AppKit
import ObjectiveC
import SwiftUI

/// Checks against the app's own windows that need its real daemon, menus and screens. A session
/// whose console belongs to another user cannot activate the app, so AppKit is told the app is
/// active and the library window is key; every event goes to this process's windows only.
@MainActor
enum InputChecks {
    nonisolated(unsafe) static weak var keyWindow: NSWindow?
    private static var swapped = false
    static var folder = ""

    static func pretendActive(_ window: NSWindow) {
        keyWindow = window
        guard !swapped else { return }
        swapped = true
        exchange(NSApplication.self, #selector(getter: NSApplication.isActive), #selector(getter: NSApplication.inputChecksActive))
        exchange(NSWindow.self, #selector(getter: NSWindow.isKeyWindow), #selector(getter: NSWindow.inputChecksKey))
    }

    private static func exchange(_ type: AnyClass, _ original: Selector, _ replacement: Selector) {
        guard let a = class_getInstanceMethod(type, original), let b = class_getInstanceMethod(type, replacement) else { return }
        method_exchangeImplementations(a, b)
    }

    static func check(_ id: String, _ pass: Bool, _ detail: String) {
        NSLog("CHECK %@ %@ %@", id, pass ? "PASS" : "FAIL", detail)
    }

    static func run(_ h: PerfHarness) async {
        folder = ProcessInfo.processInfo.environment["KOPUZ_INPUT_SHOTS"] ?? NSTemporaryDirectory()
        let only = ProcessInfo.processInfo.environment["KOPUZ_INPUT_ONLY"].map { Set($0.split(separator: ",").map(String.init)) }
        func wanted(_ name: String) -> Bool { only?.contains(name) ?? true }
        pretendActive(h.window)
        Shell.shared.select(.home)
        await h.frames(90)
        if wanted("sidebar") { await sidebar(h) }
        if wanted("display") { await display(h) }
    }

    private static func menuItems(_ menu: NSMenu?) -> [NSMenuItem] {
        (menu?.items ?? []).flatMap { [$0] + menuItems($0.submenu) }
    }

    /// SHELL-84, PLAYER-53, NP-18: the command exists only with a second screen, opens the player
    /// there, and Escape closes it. Full screen itself never engages in a session without a console.
    private static func display(_ h: PerfHarness) async {
        let library = h.window
        let title = fluent("mac_player_on_other_display")
        let items = menuItems(NSApp.mainMenu).filter { $0.title == title }
        let other = PlayerWindow.otherDisplayFrame
        check("SHELL-84", NSScreen.screens.count >= 2 && other != nil && items.count >= 2,
              "screens \(NSScreen.screens.map { "\($0.localizedName) \($0.frame)" }) menus \(items.compactMap { $0.menu?.title })")
        guard let item = items.first, let menu = item.menu else { return }
        menu.performActionForItem(at: menu.index(of: item))
        await h.wait(upTo: 240) { PlayerWindow.presentation?.isVisible == true }
        await h.frames(60)
        guard let shown = PlayerWindow.presentation else {
            check("NP-18", false, "no presentation window")
            return
        }
        check("NP-18", shown.isVisible && shown.screen != nil && shown.screen != library.screen && shown.frame == other,
              "frame \(shown.frame) on \(shown.screen?.localizedName ?? "-") library on \(library.screen?.localizedName ?? "-")")
        await capture(shown, "np18-presentation")
        key(53, "\u{1b}", in: shown)
        await h.wait(upTo: 600) { PlayerWindow.presentation?.isVisible != true }
        await h.frames(60)
        check("NP-18-escape", PlayerWindow.presentation?.isVisible != true, "visible after Escape: \(PlayerWindow.presentation?.isVisible ?? false)")
    }

    /// PL-58, PL-61, DND-07, DND-08: rows of the sidebar's Pinned and Playlists sections reorder
    /// by dragging, and the order is kept.
    private static func sidebar(_ h: PerfHarness) async {
        let daemon = Daemon.shared
        let names = ["Reorder A", "Reorder B", "Reorder C"]
        for name in names { daemon.createPlaylist(name) }
        await h.wait(upTo: 600) { names.allSatisfy { name in daemon.playlists.contains { $0.name == name } } }
        let made = names.compactMap { name in daemon.playlists.first { $0.name == name } }
        guard made.count == names.count else {
            check("PL-58", false, "playlists not created: \(daemon.playlists.map(\.name))")
            return
        }
        let pins = Pins.shared
        for playlist in made.prefix(2) { pins.toggle(.init(kind: .playlist, id: playlist.id, name: playlist.name)) }
        await pins.saved?.value
        await pins.load()
        Shell.shared.pinnedExpanded = true
        Shell.shared.playlistsExpanded = true
        await h.frames(60)
        guard let outline = outline(in: h.window) else {
            check("PL-58", false, "no sidebar outline")
            return
        }
        let runs = childRuns(outline)
        guard let pinRun = runs.last(where: { $0.count == pins.pins.count }),
              let listRun = runs.last(where: { $0.count == daemon.playlists.count && $0.lowerBound > pinRun.lowerBound }) else {
            check("PL-58", false, "sections not found: runs \(runs) pins \(pins.pins.count) playlists \(daemon.playlists.count)")
            return
        }
        await capture(h.window, "pl58-before")

        let ids = SidebarLayout.shared.panelIDs(playlists: daemon.playlists, folders: daemon.folders)
        let moved = reorder(outline, row: listRun.lowerBound, below: listRun.upperBound - 1)
        await h.frames(30)
        let expected = Array(ids.dropFirst()) + [ids[0]]
        check("PL-58", moved && SidebarLayout.shared.panelOrder == expected,
              "dropped \(moved) order \(SidebarLayout.shared.panelOrder) expected \(expected)")
        let saved = UserDefaults.standard.stringArray(forKey: "sidebar.playlistOrder")
        check("DND-07", saved == expected, "saved \(saved ?? [])")

        let before = pins.pins.map(\.id)
        let pinMoved = reorder(outline, row: pinRun.lowerBound, below: pinRun.lowerBound + 1)
        await pins.saved?.value
        await pins.load()
        await h.frames(30)
        let swapped = [before[1], before[0]] + before.dropFirst(2)
        check("PL-61", pinMoved && pins.pins.map(\.id) == swapped, "dropped \(pinMoved) pins \(pins.pins.map(\.id)) expected \(swapped)")
        check("DND-08", pins.pins.map(\.id) == swapped, "reloaded from the daemon")
        await capture(h.window, "pl58-after")

        // Showing the pin row scrolls Home out of view, and the list leaves a row out of view
        // unselected; Albums stays in view.
        Shell.shared.select(.albums)
        let album = Pins.Pin(kind: .album, id: "pl61-album", name: "Pinned Album")
        pins.toggle(album)
        await pins.saved?.value
        await h.frames(30)
        guard let albumRun = childRuns(outline).last(where: { $0.count == pins.pins.count }) else {
            check("PL-61-active", false, "pinned section not found after pinning")
            return
        }
        let albumRow = albumRun.upperBound - 1
        outline.selectRowIndexes([albumRow], byExtendingSelection: false)
        await h.wait(upTo: 240) { Shell.shared.path.last == album.route }
        await h.frames(30)
        let opened = Shell.shared.path.last == album.route
        check("PL-61-active", opened && outline.selectedRow == albumRow && Shell.shared.sidebarSelection == .pin(album.id),
              "opened \(opened) selected row \(outline.selectedRow) of pin \(albumRow) selection \(String(describing: Shell.shared.sidebarSelection))")
        await capture(h.window, "pl61-active")
        Shell.shared.goBack()
        await h.wait(upTo: 240) { (0..<albumRun.lowerBound).contains(outline.selectedRow) }
        check("PL-61-left", (0..<albumRun.lowerBound).contains(outline.selectedRow) && Shell.shared.sidebarSelection == .page(.albums),
              "selected row \(outline.selectedRow), pins from \(albumRun.lowerBound), selection \(String(describing: Shell.shared.sidebarSelection))")
        pins.toggle(album)
        await pins.saved?.value
    }

    private static func tables(in window: NSWindow) -> [NSTableView] {
        func find(_ view: NSView) -> [NSTableView] {
            (view as? NSTableView).map { [$0] } ?? view.subviews.flatMap(find)
        }
        return window.contentView?.superview.map(find) ?? []
    }

    /// The sidebar.
    private static func outline(in window: NSWindow) -> NSOutlineView? {
        tables(in: window).lazy.compactMap { $0 as? NSOutlineView }.first { $0.style == .sourceList }
    }

    /// Runs of rows nested under a section header, in display order.
    private static func childRuns(_ outline: NSOutlineView) -> [Range<Int>] {
        var runs: [Range<Int>] = []
        var start: Int?
        for row in 0...outline.numberOfRows {
            let child = row < outline.numberOfRows && outline.level(forRow: row) > 0
            if child, start == nil { start = row }
            if !child, let first = start {
                runs.append(first..<row)
                start = nil
            }
        }
        return runs
    }

    /// Drags `row` to just below `target` the way the outline's own drag would, through its data
    /// source and drop handling.
    private static func reorder(_ outline: NSOutlineView, row: Int, below target: Int) -> Bool {
        guard let source = outline.dataSource, let item = outline.item(atRow: row),
              let writer = source.outlineView?(outline, pasteboardWriterForItem: item) else { return false }
        let board = NSPasteboard(name: .init("kopuz-input-\(UUID().uuidString)"))
        defer { board.releaseGlobally() }
        board.clearContents()
        board.writeObjects([writer])
        let dragged = [NSDraggingItem(pasteboardWriter: writer)]
        guard let session = session(board, dragged, source: outline) else { return false }
        source.outlineView?(outline, draggingSession: session, willBeginAt: .zero, forItems: [item])
        // The outline takes drops only where it is visible.
        outline.scrollRowToVisible(target)
        outline.enclosingScrollView?.layoutSubtreeIfNeeded()
        let rect = outline.rect(ofRow: target)
        let info = HandDrag(board, at: outline.convert(NSPoint(x: rect.midX, y: rect.maxY - 2), to: nil),
                            in: outline.window, source: outline, items: dragged)
        guard !outline.draggingEntered(info).isEmpty else { return false }
        _ = outline.draggingUpdated(info)
        let done = outline.prepareForDragOperation(info) && outline.performDragOperation(info)
        outline.concludeDragOperation(info)
        source.outlineView?(outline, draggingSession: session, endedAt: .zero, operation: done ? .move : [])
        return done
    }

    /// A drag session made but never started: the window server never finishes a drag here.
    private static func session(_ board: NSPasteboard, _ items: [NSDraggingItem], source: NSView) -> NSDraggingSession? {
        let selector = NSSelectorFromString("_initWithPasteboard:draggingItems:clippingRect:source:isTouch:")
        typealias Initializer = @convention(c) (AnyObject, Selector, NSPasteboard, NSArray, CGRect, AnyObject, Bool) -> AnyObject
        let initialize = unsafeBitCast(class_getMethodImplementation(NSDraggingSession.self, selector), to: Initializer.self)
        return initialize(class_createInstance(NSDraggingSession.self, 0) as AnyObject, selector, board,
                          items as NSArray, .zero, source, false) as? NSDraggingSession
    }

    static func key(_ code: UInt16, _ characters: String, flags: NSEvent.ModifierFlags = [], in window: NSWindow) {
        for type in [NSEvent.EventType.keyDown, .keyUp] {
            guard let event = NSEvent.keyEvent(with: type, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
                                               windowNumber: window.windowNumber, context: nil, characters: characters,
                                               charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code) else { continue }
            NSApp.postEvent(event, atStart: false)
        }
    }

    static func capture(_ window: NSWindow, _ name: String) async {
        await PerfScenarios.captureOwnWindow(window, to: "\(folder)/\(name).jpg")
    }
}

/// A drag the window server would describe, for a drop delivered by hand.
@MainActor
private final class HandDrag: NSObject, @MainActor NSDraggingInfo {
    let draggingPasteboard: NSPasteboard
    var draggingLocation: NSPoint
    weak var draggingDestinationWindow: NSWindow?
    var draggingSource: Any?
    private let items: [NSDraggingItem]
    private var last: NSDragOperation = []

    init(_ pasteboard: NSPasteboard, at point: NSPoint, in window: NSWindow?, source: Any, items: [NSDraggingItem]) {
        draggingPasteboard = pasteboard
        draggingLocation = point
        draggingDestinationWindow = window
        draggingSource = source
        self.items = items
    }

    var draggingSourceOperationMask: NSDragOperation { [.copy, .move, .generic] }
    var draggedImageLocation: NSPoint { draggingLocation }
    var draggedImage: NSImage? { nil }
    var draggingSequenceNumber: Int { 1 }
    func slideDraggedImage(to screenPoint: NSPoint) {}
    var draggingFormation: NSDraggingFormation = .default
    var animatesToDestination = false
    var numberOfValidItemsForDrop = 1
    func enumerateDraggingItems(options: NSDraggingItemEnumerationOptions = [], for view: NSView?, classes: [AnyClass],
                                searchOptions: [NSPasteboard.ReadingOptionKey: Any] = [:],
                                using block: (NSDraggingItem, Int, UnsafeMutablePointer<ObjCBool>) -> Void) {
        var stop = ObjCBool(false)
        for (index, item) in items.enumerated() where !stop.boolValue { block(item, index, &stop) }
    }
    var springLoadingHighlight: NSSpringLoadingHighlight { .none }
    func resetSpringLoading() {}
    // AppKit's own drag info answers these, and the drop views ask for them.
    @objc func _lastDragDestinationOperation() -> UInt { last.rawValue }
    @objc func _setLastDragDestinationOperation(_ operation: UInt) { last = NSDragOperation(rawValue: operation) }
}

extension NSApplication {
    @objc var inputChecksActive: Bool { true }
}

extension NSWindow {
    @objc var inputChecksKey: Bool { self === InputChecks.keyWindow }
}
#endif
