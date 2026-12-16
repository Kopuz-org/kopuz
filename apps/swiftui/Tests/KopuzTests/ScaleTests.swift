import AppKit
import SwiftUI
import Testing
@testable import Kopuz

private struct ScaleProbe: View {
    @State private var choice = 0

    var body: some View {
        Picker("Scale", selection: $choice) {
            Text("1").tag(0)
            Text("2").tag(1)
        }.pickerStyle(.segmented)
    }
}

@Test @MainActor func scalingKeepsTheOriginalControlAcrossTheAutomaticSize() async throws {
    let key = UUID().uuidString
    let percent = WindowSetting(wrappedValue: 100, key)
    defer { UserDefaults.standard.removeObject(forKey: key) }
    let view = NSHostingView(rootView: ScaleProbe().modifier(InterfaceScale(scaleKey: key)))
    view.frame = NSRect(x: 0, y: 0, width: 400, height: 100)
    func picker(_ view: NSView) -> NSSegmentedControl? {
        if let result = view as? NSSegmentedControl { return result }
        for child in view.subviews {
            if let result = picker(child) { return result }
        }
        return nil
    }
    view.layoutSubtreeIfNeeded()
    let control = try #require(picker(view))
    for value in [80, 100, 125, 100] {
        percent.wrappedValue = value
        try await Task.sleep(for: .milliseconds(50))
        view.layoutSubtreeIfNeeded()
        #expect(picker(view) === control)
    }
}
