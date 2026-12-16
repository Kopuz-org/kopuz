import SwiftUI

struct InterfaceScale: ViewModifier {
    static let values = [80, 90, 100, 110, 125, 140]
    @WindowSetting("interface.scale") private var percent = 100

    func body(content: Content) -> some View {
        let scale = Self.values.contains(percent) ? percent : 100
        content
            .transformEnvironment(\.font) { font in
                if scale != 100, font == nil {
                    font = .system(size: NSFont.systemFontSize * CGFloat(scale) / 100)
                }
            }
            .transformEnvironment(\.controlSize) { size in
                if scale <= 90 { size = .small }
                if scale >= 125 { size = .large }
            }
            .transformEnvironment(\.defaultMinListRowHeight) { height in
                height *= CGFloat(scale) / 100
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
        }
    }
}
