import Foundation
import SwiftUI
import Synchronization
import Testing
@testable import Kopuz

/// Guards the causes perf/ found for per-frame rebuilds of the main window.
struct RedrawTests {
    private static let sources = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appendingPathComponent("Sources/Kopuz")

    private static func source(_ name: String) throws -> String {
        try String(contentsOf: sources.appendingPathComponent(name), encoding: .utf8)
    }

    /// A live resize writes the window and split view frames to the app's defaults on every frame,
    /// and each write re-evaluates every view holding an @AppStorage.
    @Test func mainWindowViewsKeepOutOfAppStorage() throws {
        let files = try FileManager.default.contentsOfDirectory(atPath: Self.sources.path)
            .filter { $0.hasSuffix(".swift") && $0 != "Settings.swift" }
        for file in files {
            let text = try Self.source(file)
            let uses = text.split(separator: "\n").filter {
                $0.contains("@AppStorage") && !$0.trimmingCharacters(in: .whitespaces).hasPrefix("//")
            }
            #expect(uses.isEmpty, "\(file) holds @AppStorage: \(uses)")
        }
    }

    /// A bound ScrollPosition over a grid is rewritten as each row crosses the top, rebuilding the
    /// page and every tile on each frame of a scroll.
    @Test func libraryGridsJumpWithoutABoundScrollPosition() throws {
        let grid = try Self.source("LibraryGrid.swift")
        #expect(grid.contains("ScrollViewReader"))
        #expect(!grid.contains(".scrollPosition($"))
        #expect(try !Self.source("LibraryPage.swift").contains(".scrollPosition($"))
    }

    @Test @MainActor func settingsObserveOnlyTheirKey() {
        let key = UUID().uuidString
        let otherKey = UUID().uuidString
        defer {
            UserDefaults.standard.removeObject(forKey: key)
            UserDefaults.standard.removeObject(forKey: otherKey)
        }
        let size = WindowSetting(wrappedValue: BarSize.normal, key)
        let settings = WindowSetting(wrappedValue: BarSize.normal, key)
        let other = WindowSetting(wrappedValue: false, otherKey)
        let changed = Mutex(false)
        withObservationTracking {
            _ = size.wrappedValue
        } onChange: {
            changed.withLock { $0 = true }
        }
        other.wrappedValue = true
        #expect(!changed.withLock { $0 })
        settings.projectedValue.wrappedValue = .large
        #expect(changed.withLock { $0 })
        #expect(size.wrappedValue == .large)
        #expect(UserDefaults.standard.string(forKey: key) == "large")
    }

    @Test @MainActor func columnPreferencesKeepSwiftUIEncoding() {
        let key = UUID().uuidString
        defer { UserDefaults.standard.removeObject(forKey: key) }
        let original = AppStorage(wrappedValue: TableColumnCustomization<LibrarySong>(), key)
        original.wrappedValue[visibility: "artist"] = .hidden
        let columns = WindowSetting(wrappedValue: TableColumnCustomization<LibrarySong>(), key)
        #expect(columns.wrappedValue[visibility: "artist"] == .hidden)
        columns.wrappedValue[visibility: "album"] = .visible
        let saved = AppStorage(wrappedValue: TableColumnCustomization<LibrarySong>(), key)
        #expect(saved.wrappedValue[visibility: "album"] == .visible)
    }

    @Test @MainActor func switchingInspectorKeepsToolbarAndPicker() async throws {
        let shell = Shell.shared
        let previous = (shell.inspector, shell.pane)
        defer { (shell.inspector, shell.pane) = previous }
        shell.inspector = true
        shell.pane = .queue
        let controller = NSHostingController(rootView: InspectorColumn(room: ColumnRoom()))
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 520, height: 480),
            styleMask: [.titled, .resizable, .fullSizeContentView], backing: .buffered, defer: false
        )
        defer { window.orderOut(nil) }
        window.toolbar = NSToolbar(identifier: "Inspector")
        window.contentViewController = controller
        func picker(in view: NSView) -> NSSegmentedControl? {
            if let control = view as? NSSegmentedControl { return control }
            for child in view.subviews {
                if let control = picker(in: child) { return control }
            }
            return nil
        }
        let root = try #require(window.contentView?.superview)
        root.layoutSubtreeIfNeeded()
        try await Task.sleep(for: .milliseconds(50))
        let toolbar = try #require(window.toolbar)
        let item = try #require(toolbar.items.first)
        let view = try #require(item.view)
        view.layoutSubtreeIfNeeded()
        let control = try #require(picker(in: view))
        for (index, pane) in [(1, Pane.lyrics), (0, .queue)] {
            control.selectedSegment = index
            control.sendAction(control.action, to: control.target)
            try await Task.sleep(for: .milliseconds(50))
            root.layoutSubtreeIfNeeded()
            #expect(shell.pane == pane)
            #expect(window.toolbar === toolbar)
            #expect(toolbar.items.first === item)
            let updated = try #require(item.view)
            #expect(picker(in: updated) === control)
        }
    }

    @Test @MainActor func sidebarDisclosurePersists() {
        let shell = Shell.shared
        let before = shell.libraryExpanded
        defer { shell.libraryExpanded = before }
        shell.libraryExpanded = !before
        #expect(UserDefaults.standard.object(forKey: "sidebar.library") as? Bool == !before)
    }
}
