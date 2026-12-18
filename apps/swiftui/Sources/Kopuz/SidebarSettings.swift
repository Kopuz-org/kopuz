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
        pageWidth = defaults.object(forKey: "navigation.width") == nil ? 1400 : defaults.integer(forKey: "navigation.width")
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

    /// The panel's rows: folders, then the playlists outside them, in the order the user set.
    func panelIDs(playlists: [Playlist], folders: [Kopuz_V1_PlaylistFolderInfo]) -> [String] {
        let filed = Set(folders.flatMap(\.playlistIds))
        let ids = folders.map { Self.row(folder: $0.id) } + playlists.filter { !filed.contains($0.id) }.map { Self.row(playlist: $0.id) }
        guard !panelOrder.isEmpty else { return ids }
        let rank = Dictionary(panelOrder.enumerated().map { ($1, $0) }, uniquingKeysWith: min)
        return ids.sorted { rank[$0, default: .max] < rank[$1, default: .max] }
    }

    nonisolated static func row(folder id: String) -> String { "folder:" + id }
    nonisolated static func row(playlist id: String) -> String { "playlist:" + id }

    /// Move the playlist one row up or down the panel, or among the pins when the panel does not
    /// list it. False when it is in neither.
    func move(playlist id: String, by delta: Int, panel ids: [String], pins: Pins) -> Bool {
        if ids.contains(Self.row(playlist: id)) {
            if let order = Pins.reordered(ids, moving: Self.row(playlist: id), by: delta) { panelOrder = order }
            return true
        }
        guard let pin = pins.pins.first(where: { $0.kind == .playlist && $0.rawID == id }) else { return false }
        pins.move(pin, by: delta)
        return true
    }

    func resetPanelOrder() {
        let saved = panelOrder
        panelOrder = []
        Daemon.shared.raise(.init(level: .info, text: fluent("panel_order_reset")) { [weak self] in
            self?.panelOrder = saved
        })
    }

    var separate: Bool { panel && right }

    static let rail = 72

    func resizePanel(to proposed: Int) {
        let collapsed = width == Self.rail ? proposed <= 180 : proposed < 150
        let next = collapsed ? Self.rail : min(proposed, 420)
        if width != next { width = next }
    }

    var panelWidth: Int {
        get { right ? width : max(190, width) }
        set { width = newValue }
    }

    var panelWidths: [Int] {
        var choices = Set([200, 260, 320, 380, panelWidth])
        if right { choices.insert(Self.rail) }
        return choices.sorted()
    }
}

struct SidebarSettings: View {
    @WindowSetting("navigation.start") private var start = "home"
    private var layout: SidebarLayout { .shared }
    private var pins: Pins { .shared }

    var body: some View {
        @Bindable var layout = layout
        Section(fluent("interface_nav")) {
            Picker(fluent("mac_start_page"), selection: $start) {
                ForEach(Destination.roots, id: \.self) { page in Text(page.title).tag(page.key) }
            }
            .settingTarget("start")
            Picker(fluent("interface_page_width"), selection: $layout.pageWidth) {
                Text(fluent("interface_page_width_standard")).tag(1400)
                Text(fluent("interface_page_width_wide")).tag(1920)
                Text(fluent("interface_page_width_full")).tag(0)
            }
            .settingTarget("width")
            Toggle(fluent("mac_show_source_switcher"), isOn: Preferences.shared.binding(\.showSourceToggle) { .showSourceToggle($0) })
                .setting(.showSourceToggle)
            InterfaceReset(.navigation)
        }
        Section(fluent("interface_sidebar")) {
            DisclosureGroup(fluent("mac_destinations")) {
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
        Section(Strings.label("interface_panel", "Playlists Panel")) {
            Toggle(fluent("mac_show_panel"), isOn: $layout.panel)
            .settingTarget("playlists")
            Picker(fluent("interface_panel_side"), selection: $layout.right) {
                Text(fluent("interface_sheet_side_left")).tag(false)
                Text(fluent("interface_sheet_side_right")).tag(true)
            }
            Picker(fluent("mac_width"), selection: $layout.panelWidth) {
                ForEach(layout.panelWidths, id: \.self) { width in Text(fluent("mac_arg1_pt", ["v1": width.formatted()])).tag(width) }
            }
            if pins.pins.isEmpty {
                LabeledContent(fluent("pinned")) {
                    Text(fluent("interface_panel_no_pins")).foregroundStyle(.secondary)
                }
            } else {
                ForEach(pins.pins) { pin in
                    HStack {
                        Label(pin.name, systemImage: pin.symbol)
                        Text(pin.kind.displayName).foregroundStyle(.secondary)
                        Spacer()
                        moves(first: pin == pins.pins.first, last: pin == pins.pins.last) { pins.move(pin, by: $0) }
                        Button(Strings.label("unpin_from_sidebar", "Unpin from Sidebar"), systemImage: "pin.slash") { pins.toggle(pin) }
                            .labelStyle(.iconOnly)
                            .help(Strings.label("unpin_from_sidebar", "Unpin from Sidebar"))
                    }
                }
            }
            InterfaceReset(.panel)
        }
    }

    private func moves(first: Bool, last: Bool, action: @escaping (Int) -> Void) -> some View {
        HStack {
            Button(Strings.label("move_up", "Move Up"), systemImage: "chevron.up") { action(-1) }.disabled(first)
            Button(Strings.label("move_down", "Move Down"), systemImage: "chevron.down") { action(1) }.disabled(last)
        }.labelStyle(.iconOnly)
    }
}

struct PanelToggles: View {
    var body: some View {
        @Bindable var layout = SidebarLayout.shared
        Toggle(fluent("interface_panel_show_pins"), isOn: Binding(get: { Pins.shared.shown }, set: { Pins.shared.setShown($0) }))
        Toggle(fluent("interface_panel_show_playlists"), isOn: $layout.playlists)
        Toggle(fluent("interface_panel_playlist_covers"), isOn: $layout.covers)
    }
}
