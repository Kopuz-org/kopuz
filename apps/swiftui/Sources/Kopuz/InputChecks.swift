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
        if wanted("foot") { await foot(h) }
        if wanted("inspector-menu") { await inspectorMenu(h) }
        if wanted("rtl") { await rightToLeft(h) }
        if wanted("veil") { await veil(h) }
        if wanted("panel-close") { await panelClose(h) }
        if wanted("reopen") { await reopen(h) }
    }

    /// Closing the library window releases its split views, inspector included, and the Window
    /// menu brings it back. The run's log is read for AppKit's separator item exception.
    private static func reopen(_ h: PerfHarness) async {
        h.window.performClose(nil)
        await h.frames(60)
        let closed = PlayerWindow.library?.isVisible != true
        menuItems(NSApp.mainMenu).compactMap(\.submenu).forEach { $0.delegate?.menuNeedsUpdate?($0) }
        guard let windows = NSApp.windowsMenu, let item = windows.items.first(where: { $0.title == "Kopuz" }) else {
            check("REOPEN", false, "closed \(closed), no Kopuz item in the Window menu")
            return
        }
        windows.performActionForItem(at: windows.index(of: item))
        await h.frames(120)
        let window = PlayerWindow.library
        check("REOPEN", closed && window?.isVisible == true && inspectorPane(in: window?.contentView?.superview) != nil,
              "closed \(closed), reopened \(window?.isVisible == true), inspector \(inspectorPane(in: window?.contentView?.superview) != nil)")
    }

    /// PL-53: the playlists panel closes from its own header button, the header's last accessory.
    private static func panelClose(_ h: PerfHarness) async {
        let layout = SidebarLayout.shared
        layout.panel = true
        await h.frames(30)
        guard let list = outline(in: h.window),
              let header = (0..<list.numberOfRows).last(where: { list.rowView(atRow: $0, makeIfNecessary: false)?.isGroupRowStyle == true }) else {
            check("PL-53-close", false, "no playlists header")
            return
        }
        let rect = list.convert(list.rect(ofRow: header), to: nil)
        // 12 points of trailing padding, then the centre of a 24 point button.
        let point = NSPoint(x: rect.maxX - 24, y: rect.midY)
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            guard let event = NSEvent.mouseEvent(with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                                                 windowNumber: h.window.windowNumber, context: nil, eventNumber: 0, clickCount: 1,
                                                 pressure: type == .leftMouseDown ? 1 : 0) else { continue }
            NSApp.sendEvent(event)
        }
        await h.frames(30)
        check("PL-53-close", !layout.panel, "header row \(header) of \(list.numberOfRows), panel \(layout.panel)")
        layout.panel = true
        await h.frames(30)
    }

    /// Review-4 nit 1: a sidebar at its full frame but out of sight, slid off before its layout or
    /// laid out before its slide in, takes no click.
    private static func veil(_ h: PerfHarness) async {
        let shell = Shell.shared
        guard let pane = sidebarPane(in: h.window.contentView?.superview), let list = outline(in: h.window),
              let button = h.window.toolbar?.items.first(where: { $0.itemIdentifier.rawValue.hasSuffix("toggleSidebar") })?.view else {
            check("VEIL", false, "no sidebar, list or toolbar button")
            return
        }
        func click(_ rect: NSRect) {
            func event(_ type: NSEvent.EventType) -> NSEvent? {
                NSEvent.mouseEvent(with: type, location: NSPoint(x: rect.midX, y: rect.midY), modifierFlags: [],
                                   timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: h.window.windowNumber,
                                   context: nil, eventNumber: 0, clickCount: 1, pressure: type == .leftMouseDown ? 1 : 0)
            }
            guard let down = event(.leftMouseDown), let up = event(.leftMouseUp) else { return }
            // Queued first: the table's tracking loop takes the release from the queue.
            NSApp.postEvent(up, atStart: false)
            NSApp.sendEvent(down)
        }
        func row(_ index: Int) -> NSRect { list.convert(list.rect(ofRow: index), to: nil) }
        let (kept, stray) = (list.numberOfRows / 2, list.numberOfRows / 2 + 1)
        click(row(stray))
        await h.frames(30)
        let strayItem = shell.sidebarSelection
        click(row(kept))
        await h.frames(30)
        let keptItem = shell.sidebarSelection
        guard keptItem != nil, strayItem != nil, keptItem != strayItem else {
            check("VEIL", false, "rows \(kept) and \(stray) do not select: \(String(describing: keptItem)) \(String(describing: strayItem))")
            return
        }
        for phase in ["close", "open"] {
            var unseen = false
            PaneMotion.unseen = { side in
                guard side == .sidebar, !unseen else { return }
                unseen = true
                click(row(stray))
            }
            click(button.convert(button.bounds, to: nil))
            await h.frames(90)
            PaneMotion.unseen = nil
            check("VEIL-\(phase)", unseen && shell.sidebarSelection == keptItem,
                  "caught unseen \(unseen), selection \(String(describing: shell.sidebarSelection)) kept \(String(describing: keptItem))")
        }
    }

    /// Launched in a right-to-left language: the sidebar leaves by its own edge.
    private static func rightToLeft(_ h: PerfHarness) async {
        // Through the Language setting, as the person would pick it, when the launch was not already right to left.
        if fluent("is_rtl") != "true" {
            Preferences.shared.edit(.language("ar")) { $0.language = "ar" }
            await h.frames(120)
        }
        guard let pane = sidebarPane(in: h.window.contentView?.superview), let split = pane.superview,
              let button = h.window.toolbar?.items.first(where: { $0.itemIdentifier.rawValue.hasSuffix("toggleSidebar") })?.view else {
            check("RTL-sidebar", false, "no sidebar or toolbar button")
            return
        }
        let onRight = pane.frame.midX > split.bounds.midX
        func press() {
            let rect = button.convert(button.bounds, to: nil)
            for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
                guard let event = NSEvent.mouseEvent(with: type, location: NSPoint(x: rect.midX, y: rect.midY), modifierFlags: [],
                                                     timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: h.window.windowNumber,
                                                     context: nil, eventNumber: 0, clickCount: 1, pressure: type == .leftMouseDown ? 1 : 0) else { continue }
                NSApp.sendEvent(event)
            }
        }
        await capture(h.window, "rtl-open")
        press()
        var furthest: CGFloat = 0
        for step in 0..<40 {
            await h.frame()
            let layer = pane.layer.map { $0.presentation() ?? $0 }
            let shift = layer?.affineTransform().tx ?? 0
            if abs(shift) > abs(furthest) { furthest = shift }
            if step == 12 { await capture(h.window, "rtl-closing") }
        }
        await h.frames(30)
        check("RTL-sidebar", fluent("is_rtl") == "true" && furthest != 0 && (furthest > 0) == onRight,
              "rtl \(fluent("is_rtl")) language \(Strings.selected) of \(Strings.languages.count) config \(Preferences.shared.config.language) sidebar on the \(onRight ? "right" : "left") moved \(furthest)")
        press()
        await h.frames(60)
        await capture(h.window, "rtl-reopened")
    }

    /// The View menu's Show Inspector slides the pane like the toolbar does, and a second press
    /// during the slide turns it back.
    private static func inspectorMenu(_ h: PerfHarness) async {
        // SwiftUI fills its command items in when a menu is about to open.
        menuItems(NSApp.mainMenu).compactMap(\.submenu).forEach { $0.delegate?.menuNeedsUpdate?($0) }
        let items = menuItems(NSApp.mainMenu).filter { $0.title.localizedCaseInsensitiveContains("inspector") }
        check("INSPECTOR-MENU-item", items.count == 1,
              items.map { "\($0.title) \(String(describing: $0.action)) \(String(describing: $0.target))" }.joined(separator: ", "))
        guard let item = items.first, let menu = item.menu,
              let pane = inspectorPane(in: h.window.contentView?.superview) else { return }
        let shell = Shell.shared
        shell.inspector = false
        await h.frames(60)
        menu.performActionForItem(at: menu.index(of: item))
        var slid = false
        for _ in 0..<30 where !slid {
            await h.frame()
            slid = pane.layer?.animation(forKey: "paneMotion") != nil
        }
        check("INSPECTOR-MENU-slide", slid && shell.inspector, "slide \(slid) inspector \(shell.inspector)")
        menu.performActionForItem(at: menu.index(of: item))
        await h.frames(90)
        check("INSPECTOR-MENU-back", !shell.inspector && pane.layer?.animation(forKey: "paneMotion") == nil
                && pane.layer?.affineTransform() == .identity, "inspector \(shell.inspector)")

        // Show and Hide Sidebar, Control-Command-S: the same slide as the toolbar button.
        guard let sidebar = menuItems(NSApp.mainMenu).first(where: { $0.keyEquivalent == "s" && $0.keyEquivalentModifierMask == [.control, .command] }),
              let sidebarMenu = sidebar.menu, let sidebarPane = sidebarPane(in: h.window.contentView?.superview) else {
            check("SIDEBAR-MENU-item", false, "no item or pane")
            return
        }
        let shown = !sidebarPane.isHidden
        sidebarMenu.performActionForItem(at: sidebarMenu.index(of: sidebar))
        var moved = false
        for _ in 0..<30 where !moved {
            await h.frame()
            moved = sidebarPane.layer?.animation(forKey: "paneMotion") != nil
        }
        await h.frames(60)
        check("SIDEBAR-MENU-slide", moved && sidebarPane.isHidden == shown, "slide \(moved) hidden \(sidebarPane.isHidden) was shown \(shown)")
        sidebarMenu.performActionForItem(at: sidebarMenu.index(of: sidebar))
        await h.frames(60)
    }

    private static func sidebarPane(in view: NSView?) -> NSView? {
        guard let view else { return nil }
        if let split = view as? NSSplitView, let item = (split.delegate as? NSSplitViewController)?.splitViewItems.first(where: { $0.behavior == .sidebar }) {
            return split.arrangedSubviews.first { item.viewController.view.isDescendant(of: $0) }
        }
        return view.subviews.lazy.compactMap { sidebarPane(in: $0) }.first
    }

    private static func inspectorPane(in view: NSView?) -> NSView? {
        guard let view else { return nil }
        if let split = view as? NSSplitView, let item = (split.delegate as? NSSplitViewController)?.splitViewItems.first(where: { $0.behavior == .inspector }) {
            return split.arrangedSubviews.first { item.viewController.view.isDescendant(of: $0) }
        }
        return view.subviews.lazy.compactMap { inspectorPane(in: $0) }.first
    }

    /// Rows scrolled under the sidebar's foot: a still for the eye, nothing to assert.
    private static func foot(_ h: PerfHarness) async {
        let window = h.window
        let frame = window.frame
        window.setFrame(NSRect(x: frame.minX, y: frame.maxY - 520, width: frame.width, height: 520), display: true)
        Shell.shared.playlistsExpanded = true
        await h.frames(60)
        guard let outline = outline(in: window), let clip = outline.enclosingScrollView?.contentView else {
            check("FOOT", false, "no sidebar outline")
            return
        }
        let room = outline.frame.height - clip.bounds.height
        check("FOOT", room > 0, "outline \(outline.frame.height) clip \(clip.bounds.height)")
        for (index, fraction) in [0.3, 0.6].enumerated() where room > 0 {
            clip.scroll(to: NSPoint(x: 0, y: room * fraction + 9))
            outline.enclosingScrollView?.reflectScrolledClipView(clip)
            await h.frames(30)
            await capture(window, "foot-\(index)")
        }
        window.setFrame(frame, display: true)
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
