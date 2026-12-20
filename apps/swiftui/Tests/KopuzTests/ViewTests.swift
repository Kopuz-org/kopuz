import AppKit
import IOKit.pwr_mgt
import KopuzProto
import SwiftUI
import Testing
@testable import Kopuz

/// Real views in an offscreen window, checked through the AppKit objects SwiftUI builds for them.
@MainActor
@Suite(.serialized)
struct ViewTests {
    @Test func homeShelfRestoresItsPositionOnlyForTheSameSourceAndRow() {
        let shell = Shell()
        let shelf = ShelfPaging()
        let start = ShelfPaging.Metrics(visible: 600, content: 2400, leading: 28, trailing: 28)
        var scrolled = start
        scrolled.offset = 344
        shelf.update(scrolled, shelf: .additions, shell: shell)
        shelf.update(.init())
        let rebuilt = ShelfPaging()
        #expect(rebuilt.update(start, shelf: .additions, shell: shell) == 316)
        #expect(rebuilt.update(scrolled, shelf: .additions, shell: shell) == nil)
        #expect(ShelfPaging().update(start, shelf: .artists, shell: shell) == nil)
        shell.sourceChanged()
        #expect(ShelfPaging().update(start, shelf: .additions, shell: shell) == nil)
    }

    private func window<Root: View>(_ root: Root, width: CGFloat = 1280, height: CGFloat = 800) -> (NSWindow, NSHostingController<Root>) {
        _ = NSApplication.shared
        let controller = NSHostingController(rootView: root)
        let window = NSWindow(contentRect: NSRect(x: -4000, y: -4000, width: width, height: height),
                              styleMask: [.titled, .closable, .resizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentViewController = controller
        window.setContentSize(NSSize(width: width, height: height))
        return (window, controller)
    }

    private func settle(_ window: NSWindow, _ milliseconds: Int = 400) async throws {
        for _ in 0..<(milliseconds / 50) {
            try await Task.sleep(for: .milliseconds(50))
            window.contentView?.superview?.layoutSubtreeIfNeeded()
        }
    }

    private func split(_ behavior: NSSplitViewItem.Behavior, in view: NSView) -> NSSplitViewItem? {
        if let split = view as? NSSplitView, let controller = split.delegate as? NSSplitViewController,
           let found = controller.splitViewItems.first(where: { $0.behavior == behavior }) { return found }
        for child in view.subviews {
            if let found = split(behavior, in: child) { return found }
        }
        return nil
    }

    @Test func reopeningTheSidebarKeepsTheMinimumWindowSize() async throws {
        try await SharedShell.run {
            let shell = Shell.shared
            let previous = (shell.inspector, shell.fullPlayer)
            defer { (shell.inspector, shell.fullPlayer) = previous }
            shell.fullPlayer = false
            shell.inspector = false
            let (window, _) = window(ContentView().frame(minWidth: 720), width: 720, height: 480)
            defer { window.orderOut(nil) }
            try await settle(window)
            let root = try #require(window.contentView?.superview)
            let sidebar = try #require(split(.sidebar, in: root))
            let controller = try #require(sidebar.viewController.parent as? NSSplitViewController)
            if !sidebar.isCollapsed {
                controller.toggleSidebar(nil)
                try await settle(window)
            }
            try #require(sidebar.isCollapsed)
            window.setContentSize(NSSize(width: 720, height: 480))
            try await settle(window)
            controller.toggleSidebar(nil)
            try await settle(window)
            #expect(!sidebar.isCollapsed)
            #expect(window.frame.width == 720)

            shell.fullPlayer = true
            try await settle(window)
            shell.fullPlayer = false
            try await settle(window)
            let current = try #require(split(.sidebar, in: root))
            #expect(current.collapseBehavior == .useConstraints)
            #expect(!current.isCollapsed)
            #expect(window.frame.width == 720)
        }
    }

    /// The arranged pane holding an item, and whether it rests: no slide attached, no offset, fully opaque.
    private func resting(_ item: NSSplitViewItem) -> Bool {
        guard let split = (item.viewController.parent as? NSSplitViewController)?.splitView,
              let pane = split.arrangedSubviews.first(where: { item.viewController.view.isDescendant(of: $0) }),
              let layer = pane.layer else { return false }
        return layer.animation(forKey: "paneMotion") == nil && layer.affineTransform() == .identity && layer.opacity == 1
    }

    /// The page column the sidebar's slide carries is back in place, nothing attached.
    private func pageResting(_ root: NSView) throws -> Bool {
        let sidebar = try #require(split(.sidebar, in: root))
        let splitView = try #require((sidebar.viewController.parent as? NSSplitViewController)?.splitView)
        let page = try #require(splitView.arrangedSubviews.first { !sidebar.viewController.view.isDescendant(of: $0) })
        return page.layer.map { $0.animation(forKey: "paneMotion") == nil && $0.affineTransform() == .identity } ?? true
    }

    /// Clicks SwiftUI's sidebar button in the window's toolbar.
    private func toggleSidebar(in window: NSWindow) throws {
        let item = try #require(window.toolbar?.items.first { $0.itemIdentifier.rawValue.hasSuffix("toggleSidebar") })
        let view = try #require(item.view)
        let rect = view.convert(view.bounds, to: nil)
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            NSApp.sendEvent(try #require(NSEvent.mouseEvent(
                with: type, location: NSPoint(x: rect.midX, y: rect.midY), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: type == .leftMouseDown ? 1 : 0)))
        }
    }

    @Test func paneSlidesKeepTheWindowAtItsMinimumSize() async throws {
        try await SharedShell.run {
            let shell = Shell.shared
            let previous = (shell.inspector, shell.fullPlayer)
            defer { (shell.inspector, shell.fullPlayer) = previous }
            (shell.inspector, shell.fullPlayer) = (false, false)
            let (window, _) = window(ContentView().frame(minWidth: 720), width: 720, height: 480)
            window.orderFrontRegardless()
            defer { window.orderOut(nil) }
            try await settle(window)
            let root = try #require(window.contentView?.superview)
            let size = window.frame.size
            #expect(window.contentLayoutRect.width == 720)
            let steps: [(String, () throws -> Void)] = [
                ("sidebar", { try self.toggleSidebar(in: window) }),
                ("sidebar", { try self.toggleSidebar(in: window) }),
                ("inspector", { shell.inspector = true }),
                ("inspector", { shell.inspector = false }),
            ]
            for (side, step) in steps {
                let item = try #require(split(side == "sidebar" ? .sidebar : .inspector, in: root))
                let was = item.isCollapsed
                try step()
                var slid = false
                for _ in 0..<40 {
                    try await Task.sleep(for: .milliseconds(16))
                    slid = slid || !resting(item)
                    #expect(window.frame.size == size, "\(side) moved the window to \(window.frame.size)")
                }
                #expect(slid, "\(side) changed without a slide")
                #expect(item.isCollapsed != was)
                #expect(resting(item))
            }
            #expect(window.frame.size == size)
        }
    }

    @Test func rapidPaneTogglesEndInTheLastRequestedState() async throws {
        try await SharedShell.run {
            let shell = Shell.shared
            let previous = (shell.inspector, shell.fullPlayer)
            defer { (shell.inspector, shell.fullPlayer) = previous }
            (shell.inspector, shell.fullPlayer) = (false, false)
            let (window, _) = window(ContentView())
            window.orderFrontRegardless()
            defer { window.orderOut(nil) }
            try await settle(window)
            let root = try #require(window.contentView?.superview)
            let sidebar = try #require(split(.sidebar, in: root))
            try #require(!sidebar.isCollapsed)
            for presses in [5, 4, 3] {
                let before = sidebar.isCollapsed
                for _ in 0..<presses {
                    try toggleSidebar(in: window)
                    try await Task.sleep(for: .milliseconds(30))
                }
                try await settle(window, 800)
                #expect(sidebar.isCollapsed == (presses.isMultiple(of: 2) ? before : !before))
                #expect(resting(sidebar))
            }
            for presses in [5, 4] {
                let before = shell.inspector
                for _ in 0..<presses {
                    shell.inspector.toggle()
                    try await Task.sleep(for: .milliseconds(30))
                }
                try await settle(window, 800)
                let inspector = try #require(split(.inspector, in: root))
                #expect(shell.inspector == (presses.isMultiple(of: 2) ? before : !before))
                #expect(inspector.isCollapsed == !shell.inspector)
                #expect(resting(inspector))
            }
        }
    }

    @Test func narrowWindowSidebarSlidesInOnceTheInspectorCloses() async throws {
        try await SharedShell.run {
            let shell = Shell.shared
            let previous = (shell.inspector, shell.fullPlayer)
            defer { (shell.inspector, shell.fullPlayer) = previous }
            (shell.inspector, shell.fullPlayer) = (true, false)
            let (window, _) = window(ContentView(), width: 860, height: 600)
            window.orderFrontRegardless()
            defer { window.orderOut(nil) }
            try await settle(window, 800)
            let root = try #require(window.contentView?.superview)
            let sidebar = try #require(split(.sidebar, in: root))
            let inspector = try #require(split(.inspector, in: root))
            try #require(sidebar.isCollapsed && !inspector.isCollapsed)
            try toggleSidebar(in: window)
            var slid = false
            var crowded = false
            for _ in 0..<50 {
                try await Task.sleep(for: .milliseconds(16))
                slid = slid || !resting(sidebar)
                crowded = crowded || (!sidebar.isCollapsed && !inspector.isCollapsed)
            }
            try await settle(window)
            #expect(!shell.inspector)
            #expect(inspector.isCollapsed && !sidebar.isCollapsed)
            #expect(slid, "the sidebar appeared without a slide")
            #expect(!crowded, "the sidebar took room the inspector still held")
            #expect(resting(sidebar) && resting(inspector))
            #expect(try pageResting(root))
        }
    }

    @Test func reduceMotionMovesPanesWithoutASlide() async throws {
        try await SharedShell.run {
            let shell = Shell.shared
            @WindowSetting("appearance.motion") var motion = MotionSetting.full
            let previous = (shell.inspector, shell.fullPlayer, motion)
            defer { (shell.inspector, shell.fullPlayer, motion) = previous }
            (shell.inspector, shell.fullPlayer, motion) = (false, false, .off)
            let (window, _) = window(ContentView())
            window.orderFrontRegardless()
            defer { window.orderOut(nil) }
            try await settle(window)
            let root = try #require(window.contentView?.superview)
            let sidebar = try #require(split(.sidebar, in: root))
            for _ in 0..<2 {
                let was = sidebar.isCollapsed
                try toggleSidebar(in: window)
                var slid = false
                for _ in 0..<20 {
                    try await Task.sleep(for: .milliseconds(16))
                    let page = try pageResting(root)
                    slid = slid || !resting(sidebar) || !page
                }
                #expect(!slid)
                #expect(sidebar.isCollapsed != was)
            }
        }
    }

    @Test func nowPlayingDuringASlideEndsInTheRequestedState() async throws {
        try await SharedShell.run {
            let shell = Shell.shared
            let previous = (shell.inspector, shell.fullPlayer)
            defer { (shell.inspector, shell.fullPlayer) = previous }
            (shell.inspector, shell.fullPlayer) = (false, false)
            let (window, _) = window(ContentView())
            window.orderFrontRegardless()
            defer { window.orderOut(nil) }
            try await settle(window)
            let root = try #require(window.contentView?.superview)
            let sidebar = try #require(split(.sidebar, in: root))
            try #require(!sidebar.isCollapsed)
            try toggleSidebar(in: window)
            try await Task.sleep(for: .milliseconds(60))
            shell.fullPlayer = true
            try await settle(window, 800)
            shell.fullPlayer = false
            try await settle(window, 800)
            #expect(sidebar.isCollapsed)
            #expect(resting(sidebar))
            #expect(try pageResting(root))
        }
    }

    @Test func resizingAcrossTheNarrowWidthDuringASlideSettles() async throws {
        try await SharedShell.run {
            let shell = Shell.shared
            let previous = (shell.inspector, shell.fullPlayer)
            defer { (shell.inspector, shell.fullPlayer) = previous }
            (shell.inspector, shell.fullPlayer) = (true, false)
            let (window, _) = window(ContentView(), width: 1000, height: 600)
            window.orderFrontRegardless()
            defer { window.orderOut(nil) }
            try await settle(window, 800)
            let root = try #require(window.contentView?.superview)
            let sidebar = try #require(split(.sidebar, in: root))
            try #require(!sidebar.isCollapsed)
            for (shown, width) in [(false, 860.0), (true, 1000.0)] {
                shell.inspector = shown
                try await Task.sleep(for: .milliseconds(60))
                window.setContentSize(NSSize(width: width, height: 600))
                try await settle(window, 800)
                let inspector = try #require(split(.inspector, in: root))
                #expect(inspector.isCollapsed == !shown, "inspector \(shown) at \(width)")
                #expect(!sidebar.isCollapsed, "sidebar at \(width) with the inspector \(shown)")
                #expect(resting(sidebar) && resting(inspector))
                #expect(try pageResting(root))
            }
        }
    }

    @Test func aSelectionMadeOffScreenScrollsItsRowIntoView() async throws {
        try await SharedShell.run {
            let shell = Shell.shared
            let previous = (shell.inspector, shell.fullPlayer, shell.section, shell.path)
            defer { (shell.inspector, shell.fullPlayer, shell.section, shell.path) = previous }
            (shell.inspector, shell.fullPlayer, shell.path) = (false, false, [])
            shell.select(.albums)
            // The sidebar on its own: on macOS 27.3 releasing a window that holds an inspector inside
            // a NavigationSplitView throws in AppKit ("Cannot unregister separator item").
            let (window, _) = window(Sidebar(), width: 260, height: 300)
            window.orderFrontRegardless()
            defer { window.orderOut(nil) }
            try await settle(window, 600)
            func outline(_ view: NSView) -> NSOutlineView? {
                (view as? NSOutlineView) ?? view.subviews.lazy.compactMap(outline).first
            }
            let root = try #require(window.contentView?.superview)
            let list = try #require(outline(root))
            let clip = try #require(list.enclosingScrollView?.contentView)
            try #require(list.frame.height > clip.bounds.height, "the sidebar does not scroll at this height")
            for destination in [Destination.home, .downloads, .home] {
                // Scrolled to the far end from the row about to be selected.
                let top = destination == .home ? list.frame.height - clip.bounds.height : 0
                clip.scroll(to: NSPoint(x: 0, y: top))
                list.enclosingScrollView?.reflectScrolledClipView(clip)
                try await settle(window, 200)
                shell.select(destination)
                try await settle(window, 600)
                let row = list.selectedRow
                #expect(row >= 0, "nothing selected for \(destination)")
                if row >= 0 {
                    #expect(clip.documentVisibleRect.intersects(list.rect(ofRow: row)), "\(destination) row \(row) is out of view")
                }
            }
        }
    }

    @Test func systemPlaylistDividerRestoresWidthAndSnapsToTheRail() async throws {
        try await SharedShell.run {
            let layout = SidebarLayout.shared
            let shell = Shell.shared
            let saved = (layout.panel, layout.right, layout.width, shell.inspector, shell.fullPlayer)
            defer { (layout.panel, layout.right, layout.width, shell.inspector, shell.fullPlayer) = saved }
            (layout.panel, layout.right, layout.width, shell.inspector, shell.fullPlayer) = (true, true, 260, false, false)
            let (window, _) = window(ContentView())
            defer { window.orderOut(nil) }
            try await settle(window)
            @MainActor func panelSplit(_ view: NSView) -> NSSplitView? {
                if let split = view as? NSSplitView, let controller = split.delegate as? NSSplitViewController,
                   controller.splitViewItems.count == 2,
                   controller.splitViewItems.allSatisfy({ $0.behavior == .default }) { return split }
                for child in view.subviews {
                    if let split = panelSplit(child) { return split }
                }
                return nil
            }
            let root = try #require(window.contentView)
            let split = try #require(panelSplit(root))
            let panel = try #require(split.arrangedSubviews.last)
            #expect(abs(panel.frame.width - 260) <= 1)
            for (proposed, expected) in [(128, SidebarLayout.rail), (218, 218)] {
                split.setPosition(split.bounds.width - split.dividerThickness - CGFloat(proposed), ofDividerAt: 0)
                try await settle(window)
                #expect(layout.width == expected)
                #expect(abs(panel.frame.width - CGFloat(expected)) <= 1)
            }
        }
    }

    /// The page's own scroll view: the largest one outside the sidebar lists.
    private func pageScroll(in view: NSView) -> NSScrollView? {
        func all(_ view: NSView) -> [NSScrollView] {
            ((view as? NSScrollView).map { [$0] } ?? []) + view.subviews.flatMap(all)
        }
        return all(view)
            .filter { !($0.documentView is NSOutlineView) && $0.window != nil }
            .max { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }
    }

    @Test func paneTogglesKeepThePagesOpen() async throws {
        try await SharedShell.run {
            let shell = Shell.shared
            let layout = SidebarLayout.shared
            @WindowSetting("queue.left") var queueLeft = false
            let previous = (shell.inspector, shell.fullPlayer, layout.panel, layout.right, queueLeft)
            defer { (shell.inspector, shell.fullPlayer, layout.panel, layout.right, queueLeft) = previous }
            (shell.inspector, shell.fullPlayer, layout.panel, layout.right, queueLeft) = (false, false, true, false, true)
            // Queue on the left: the inspector toggle adds and removes a column beside the page.
            let (window, _) = window(ContentView())
            window.orderFrontRegardless()
            defer { window.orderOut(nil) }
            try await settle(window)
            let root = try #require(window.contentView?.superview)
            let page = try #require(pageScroll(in: root))
            for shown in [true, false, true, false] {
                shell.inspector = shown
                try await settle(window)
                #expect(pageScroll(in: root) === page, "queue on the left, inspector \(shown)")
            }
            // The separate playlists column between 900 and 1259 pt goes when the inspector opens.
            queueLeft = false
            layout.right = true
            window.setContentSize(NSSize(width: 1000, height: 800))
            try await settle(window)
            let separate = try #require(pageScroll(in: root))
            for shown in [true, false, true, false] {
                shell.inspector = shown
                try await settle(window, 800)
                #expect(pageScroll(in: root) === separate, "separate column, inspector \(shown)")
            }
        }
    }

    @Test func closingNowPlayingBringsBackThePanesItHid() async throws {
        try await SharedShell.run {
            let shell = Shell.shared
            let previous = (shell.inspector, shell.pane, shell.fullPlayer)
            defer { (shell.inspector, shell.pane, shell.fullPlayer) = previous }
            shell.fullPlayer = false
            shell.inspector = true
            shell.pane = .lyrics
            let (window, _) = window(ContentView())
            defer { window.orderOut(nil) }
            try await settle(window)
            let root = try #require(window.contentView?.superview)
            let sidebar = try #require(split(.sidebar, in: root))
            let inspector = try #require(split(.inspector, in: root))
            #expect(!sidebar.isCollapsed)
            #expect(!inspector.isCollapsed)

            shell.fullPlayer = true
            try await settle(window)
            shell.fullPlayer = false
            try await settle(window)
            #expect(!sidebar.isCollapsed)
            #expect(!inspector.isCollapsed)
            #expect(shell.inspector)
            #expect(shell.pane == .lyrics)
        }
    }

    @Test func aSelectionBarLeavingDoesNotClearTheOneThatReplacedIt() async throws {
        let shell = Shell.shared
        shell.selectionBars = [:]
        defer { shell.selectionBars = [:] }
        struct Bars: View {
            var second: Bool
            var body: some View {
                VStack {
                    if second {
                        SelectionBar(count: 2, clear: {}, resolve: { [] }) { EmptyView() }.id("second")
                    } else {
                        SelectionBar(count: 1, clear: {}, resolve: { [] }) { EmptyView() }.id("first")
                    }
                }
            }
        }
        let (window, controller) = window(Bars(second: false), width: 700, height: 200)
        defer { window.orderOut(nil) }
        try await settle(window)
        #expect(shell.selectionBars.count == 1)
        #expect(shell.selectionBar > 0)

        controller.rootView = Bars(second: true)
        try await settle(window)
        #expect(shell.selectionBars.count == 1)
        #expect(shell.selectionBar > 0)
    }

    @Test func playAndShuffleDropTheirLabelsOnlyWhereTheyDoNotFit() async throws {
        let labelled = PlayButtons.labelledWidth
        #expect(labelled > 80)
        func width(room: CGFloat) async throws -> CGFloat {
            let view = PlayButtons(target: .songs("view-test"), play: {}, shuffle: {})
                .environment(\.actionRoom, room)
                .fixedSize()
            let (window, controller) = window(view, width: 600, height: 120)
            defer { window.orderOut(nil) }
            try await settle(window, 100)
            return controller.view.fittingSize.width
        }
        let wide = try await width(room: labelled + PlayButtons.siblings)
        let narrow = try await width(room: labelled + PlayButtons.siblings - 1)
        // The measured width allows for Pause, which is longer than Play in English.
        #expect(wide <= labelled + 0.5)
        #expect(wide > narrow + 40)
    }

    @Test func undoingAFolderRemovalStillSavesAfterThePaneCloses() async throws {
        let field = FieldSpec.with {
            $0.key = "dirs"
            $0.kind.tag = .directories
            $0.value = #"["/music/a","/music/b"]"#
        }
        var saved: [[String]] = []
        func removeFolder() throws -> Notice {
            @Bindable var edits = SchemaEdits()
            edits.refresh([field])
            let form = SchemaFields(fields: [field], answers: $edits.answers) { change in
                edits.submit(change) { value in
                    saved.append(try JSONDecoder().decode([String].self, from: Data(value.value.utf8)))
                    var updated = field
                    updated.value = value.value
                    return [updated]
                }
            }
            let folders = FolderListField(label: "Folders", value: form.binding(field.key), remote: nil)
            return try #require(folders.remove("/music/a"))
        }

        let notice = try removeFolder()
        try await eventually { saved.count == 1 }
        let undo = try #require(notice.undo)
        undo()
        try await eventually { saved.count == 2 }
        #expect(saved == [["/music/b"], ["/music/a", "/music/b"]])
    }
}

/// Tests that drive `Shell.shared` take turns. Suites run in parallel and interleave at every
/// await, so one test's pane toggles would otherwise land in the middle of another's.
@MainActor
enum SharedShell {
    private static var busy = false
    private static var waiting: [CheckedContinuation<Void, Never>] = []
    /// With the displays asleep AppKit's display link stops, so animations never finish and a
    /// pane AppKit was animating stays collapsed. Held for the rest of the process, the same
    /// assertions `caffeinate -u -d` takes.
    private static let awake: Void = {
        var display = IOPMAssertionID(0)
        _ = IOPMAssertionCreateWithName(kIOPMAssertionTypePreventUserIdleDisplaySleep as CFString,
                                        IOPMAssertionLevel(kIOPMAssertionLevelOn), "Kopuz view tests" as CFString, &display)
        var user = IOPMAssertionID(0)
        _ = IOPMAssertionDeclareUserActivity("Kopuz view tests" as CFString, kIOPMUserActiveLocal, &user)
    }()

    static func run<T>(_ body: () async throws -> T) async rethrows -> T {
        _ = awake
        while busy { await withCheckedContinuation { waiting.append($0) } }
        busy = true
        defer {
            busy = false
            if !waiting.isEmpty { waiting.removeFirst().resume() }
        }
        return try await body()
    }
}
