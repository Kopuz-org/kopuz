import SwiftUI

struct InterfaceScale: ViewModifier {
    static let values = [80, 90, 100, 110, 125, 140]
    @WindowSetting("interface.scale") private var percent = 100

    static func overrideSize(at percent: Int) -> ControlSize? {
        switch percent {
        case 80, 90: .small
        case 125, 140: .large
        default: nil
        }
    }

    func body(content: Content) -> some View {
        // Writing even the existing controlSize makes it explicit. Toolbars need automatic sizing.
        if percent == 100 || !Self.values.contains(percent) {
            content
        } else {
            let ratio = CGFloat(percent) / 100
            let scaled = content
                .transformEnvironment(\.font) { font in
                    if font == nil { font = .system(size: NSFont.systemFontSize * ratio) }
                }
                .transformEnvironment(\.defaultMinListRowHeight) { $0 *= ratio }
            if let size = Self.overrideSize(at: percent) {
                scaled.controlSize(size)
            } else {
                scaled
            }
        }
    }
}

struct InterfacePreferences: View {
    @WindowSetting("interface.scale") private var scale = 100
    @WindowSetting("artists.similar") private var showSimilar = true

    var body: some View {
        Section("Interface") {
            Picker("Interface size", selection: $scale) {
                ForEach(InterfaceScale.values, id: \.self) { value in Text("\(value)%").tag(value) }
            }
            .settingTarget("scale")
            Toggle("Show similar artists", isOn: $showSimilar).settingTarget("similar")
            InterfaceReset(.general)
        }
    }
}
