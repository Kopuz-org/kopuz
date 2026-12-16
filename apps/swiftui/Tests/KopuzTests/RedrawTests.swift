import Foundation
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
                $0.contains("@AppStorage(") && !$0.trimmingCharacters(in: .whitespaces).hasPrefix("//")
            }
            #expect(uses.isEmpty, "\(file) holds @AppStorage: \(uses)")
        }
    }

    /// A bound ScrollPosition over a grid is rewritten as each row crosses the top, rebuilding the
    /// page and every tile on each frame of a scroll.
    @Test func libraryGridsJumpWithoutABoundScrollPosition() throws {
        let text = try Self.source("LibraryPage.swift")
        #expect(!text.contains(".scrollPosition($"))
    }

    @Test @MainActor func sidebarDisclosurePersists() {
        let shell = Shell.shared
        let before = shell.libraryExpanded
        defer { shell.libraryExpanded = before }
        shell.libraryExpanded = !before
        #expect(UserDefaults.standard.object(forKey: "sidebar.library") as? Bool == !before)
    }
}
