import KopuzProto
import SwiftUI

@MainActor @Observable
final class SidebarLayout {
    static let shared = SidebarLayout(defaults: .standard)
    private let defaults: UserDefaults
    var order: [String] { didSet { defaults.set(order, forKey: "sidebar.order") } }
    var hidden: Set<String> { didSet { defaults.set(Array(hidden), forKey: "sidebar.hidden") } }
    var panel: Bool { didSet { defaults.set(panel, forKey: "sidebar.showPanel") } }
    var right: Bool { didSet { defaults.set(right, forKey: "sidebar.right") } }
    var width: Int { didSet { defaults.set(width, forKey: "sidebar.width") } }
    var playlists: Bool { didSet { defaults.set(playlists, forKey: "sidebar.showPlaylists") } }
    var covers: Bool { didSet { defaults.set(covers, forKey: "sidebar.covers") } }
    var pageWidth: Int { didSet { defaults.set(pageWidth, forKey: "navigation.width") } }
    var panelOrder: [String] { didSet { defaults.set(panelOrder, forKey: "sidebar.playlistOrder") } }

    init(defaults: UserDefaults) {
        self.defaults = defaults
        order = defaults.stringArray(forKey: "sidebar.order") ?? []
        hidden = Set(defaults.stringArray(forKey: "sidebar.hidden") ?? [])
        panel = defaults.object(forKey: "sidebar.showPanel") as? Bool ?? true
        right = defaults.bool(forKey: "sidebar.right")
        width = defaults.object(forKey: "sidebar.width") == nil ? 260 : defaults.integer(forKey: "sidebar.width")
        playlists = defaults.object(forKey: "sidebar.showPlaylists") as? Bool ?? true
        covers = defaults.object(forKey: "sidebar.covers") as? Bool ?? true
        pageWidth = defaults.integer(forKey: "navigation.width")
        panelOrder = defaults.stringArray(forKey: "sidebar.playlistOrder") ?? []
    }

    var destinations: [Destination] {
        let saved = order.compactMap { Destination.root($0) }
        return saved + Destination.roots.filter { !saved.contains($0) }
    }

    func visible(_ destination: Destination) -> Binding<Bool> {
        Binding(get: { !self.hidden.contains(destination.key) }, set: { shown in
            if shown { self.hidden.remove(destination.key) } else { self.hidden.insert(destination.key) }
        })
    }

    func move(_ page: Destination, by delta: Int) {
        var roots = destinations
        guard let index = roots.firstIndex(of: page), roots.indices.contains(index + delta) else { return }
        roots.swapAt(index, index + delta)
        order = roots.map(\.key)
    }

    func resetPanelOrder() {
        let saved = panelOrder
        panelOrder = []
        Daemon.shared.raise(.init(level: .info, text: "Playlist order reset") { [weak self] in
            self?.panelOrder = saved
        })
    }

    var separate: Bool { panel && right }
}

struct SidebarSettings: View {
    @WindowSetting("navigation.start") private var start = "home"
    private var layout: SidebarLayout { .shared }
    private var pins: Pins { .shared }

    var body: some View {
        @Bindable var layout = layout
        Section("Navigation") {
            Picker("Start page", selection: $start) {
                ForEach(Destination.roots, id: \.self) { page in Text(page.title).tag(page.key) }
            }
            .settingTarget("start")
            Picker("Page width", selection: $layout.pageWidth) {
                Text("Standard").tag(1400)
                Text("Wide").tag(1920)
                Text("Full").tag(0)
            }
            .settingTarget("width")
            Toggle("Show source switcher", isOn: Preferences.shared.binding(\.showSourceToggle) { .showSourceToggle($0) })
                .setting(.showSourceToggle)
            InterfaceReset(.navigation)
        }
        Section("Sidebar") {
            DisclosureGroup("Destinations") {
                let roots = layout.destinations
                ForEach(roots, id: \.self) { page in
                    HStack {
                        Toggle(isOn: layout.visible(page)) { Label(page.title, systemImage: page.symbol) }
                            .toggleStyle(.checkbox)
                        Spacer()
                        moves(first: page == roots.first, last: page == roots.last) { layout.move(page, by: $0) }
                    }
                }
            }
            .settingTarget("sidebar")
            PanelToggles()
            InterfaceReset(.sidebar)
        }
        Section("Playlists Panel") {
            Toggle("Show panel", isOn: $layout.panel)
            .settingTarget("playlists")
            Picker("Side", selection: $layout.right) {
                Text("Left").tag(false)
                Text("Right").tag(true)
            }
            Picker("Width", selection: $layout.width) {
                ForEach([200, 260, 320, 380], id: \.self) { width in Text("\(width) pt").tag(width) }
            }
            if pins.pins.isEmpty {
                Text("No pinned items").foregroundStyle(.secondary)
            } else {
                ForEach(pins.pins) { pin in
                    HStack {
                        Label(pin.name, systemImage: pin.symbol)
                        Text(pin.kind.rawValue.capitalized).foregroundStyle(.secondary)
                        Spacer()
                        moves(first: pin == pins.pins.first, last: pin == pins.pins.last) { pins.move(pin, by: $0) }
                        Button("Unpin", systemImage: "pin.slash") { pins.toggle(pin) }.labelStyle(.iconOnly)
                    }
                }
            }
            InterfaceReset(.panel)
        }
    }

    private func moves(first: Bool, last: Bool, action: @escaping (Int) -> Void) -> some View {
        HStack {
            Button("Move Up", systemImage: "chevron.up") { action(-1) }.disabled(first)
            Button("Move Down", systemImage: "chevron.down") { action(1) }.disabled(last)
        }.labelStyle(.iconOnly)
    }
}

struct PanelToggles: View {
    var body: some View {
        @Bindable var layout = SidebarLayout.shared
        Toggle("Show pinned items", isOn: Binding(get: { Pins.shared.shown }, set: { Pins.shared.setShown($0) }))
        Toggle("Show playlists", isOn: $layout.playlists)
        Toggle("Show playlist covers", isOn: $layout.covers)
    }
}
