import AppKit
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

    static func run<T>(_ body: () async throws -> T) async rethrows -> T {
        while busy { await withCheckedContinuation { waiting.append($0) } }
        busy = true
        defer {
            busy = false
            if !waiting.isEmpty { waiting.removeFirst().resume() }
        }
        return try await body()
    }
}
