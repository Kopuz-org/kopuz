import SwiftUI

enum HomeShelf: String, CaseIterable, Identifiable, Codable {
    case forYou, featured, jump, listen, additions, releases, genre, artists, playlists, recents, catalog
    var id: Self { self }

    var title: String {
        switch self {
        case .forYou: Strings.label("for_you", "For You")
        case .featured: fluent("featured_album")
        case .jump: Strings.label("jump_back_in", "Jump Back In")
        case .listen: fluent("home_section_listen_now")
        case .additions: fluent("recently_added")
        case .releases: fluent("new_releases")
        case .genre: Strings.label("made_for_you", "Made for You")
        case .artists: fluent("top_artists")
        case .playlists: fluent("mac_your_playlists")
        case .recents: Strings.label("recently_played", "Recently Played")
        case .catalog: fluent("home_section_catalog")
        }
    }
}

struct HomeLayout: Codable, Equatable {
    var order: [HomeShelf]
    var hidden: Set<HomeShelf> = []
    var list = false
    var height = 300

    init(catalog: Bool) {
        order = catalog ? [.forYou, .catalog, .playlists, .jump, .additions, .genre, .artists, .recents]
                        : HomeShelf.allCases.filter { $0 != .catalog }
        if catalog { hidden = Set(order.dropFirst(3)) }
    }

    init(data: Data, catalog: Bool) {
        self.init(catalog: catalog)
        guard let saved = try? JSONDecoder().decode(Self.self, from: data),
              saved.order.count == order.count, Set(saved.order) == Set(order) else { return }
        self = saved
        resize(saved.height)
    }

    mutating func move(_ row: HomeShelf, by step: Int) {
        guard let index = order.firstIndex(of: row), order.indices.contains(index + step) else { return }
        order.swapAt(index, index + step)
    }

    mutating func resize(_ value: Int) { height = min(800, max(220, value)) }

    func chipRow(hasMix: Bool) -> HomeShelf? {
        guard !hidden.contains(.catalog) else { return nil }
        return order.first { $0 == .catalog || ($0 == .forYou && hasMix && !hidden.contains(.forYou)) }
    }
}

@propertyWrapper @MainActor
struct HomeArrangement: DynamicProperty {
    @WindowSetting("home.local") private var local = Data()
    @WindowSetting("home.catalog") private var catalog = Data()
    private var usesCatalog: Bool {
        let daemon = Daemon.shared
        return !daemon.offlineReads && (daemon.capabilities.discover || !daemon.capabilities.pages.isEmpty)
    }

    var wrappedValue: HomeLayout {
        get { HomeLayout(data: usesCatalog ? catalog : local, catalog: usesCatalog) }
        nonmutating set {
            guard let data = try? JSONEncoder().encode(newValue) else { return }
            if usesCatalog { catalog = data } else { local = data }
        }
    }

    var projectedValue: Binding<HomeLayout> {
        Binding(get: { wrappedValue }, set: { wrappedValue = $0 })
    }

    func reset() { wrappedValue = HomeLayout(catalog: usesCatalog) }
}

struct HomeSettings: View {
    @HomeArrangement private var layout

    var body: some View {
        Section(fluent("home")) {
            ForEach(layout.order) { row in
                ShelfEditor(row: row, layout: $layout)
                    .settingTarget(row == layout.order.first ? "home" : "home.\(row.id)")
            }
            InterfaceReset(.home)
        }
    }
}

struct ShelfEditor: View {
    let row: HomeShelf
    @Binding var layout: HomeLayout

    var body: some View {
        let hidden = layout.hidden.contains(row)
        HStack(spacing: 10) {
            Text(row.title).fontWeight(.medium).lineLimit(1)
            Spacer(minLength: 4)
            if row == .listen {
                Picker(fluent("mac_listen_now_layout"), selection: $layout.list) {
                    Text(fluent("layout_cards")).tag(false)
                    Text(fluent("layout_list")).tag(true)
                }
                .labelsHidden().pickerStyle(.segmented).fixedSize()
            } else if row == .featured {
                Button(fluent("mac_shorter"), systemImage: "minus") { layout.resize(layout.height - 40) }
                    .disabled(layout.height == 220)
                Text(fluent("mac_arg1_pt", ["v1": layout.height.formatted()])).monospacedDigit()
                Button(fluent("mac_taller"), systemImage: "plus") { layout.resize(layout.height + 40) }
                    .disabled(layout.height == 800)
            }
            Button(Strings.label("move_up", "Move Up"), systemImage: "chevron.up") { layout.move(row, by: -1) }
                .disabled(row == layout.order.first)
            Button(Strings.label("move_down", "Move Down"), systemImage: "chevron.down") { layout.move(row, by: 1) }
                .disabled(row == layout.order.last)
            Button(hidden ? fluent("mac_show_section") : fluent("mac_hide_section"), systemImage: hidden ? "eye.slash" : "eye") {
                if hidden { layout.hidden.remove(row) } else { layout.hidden.insert(row) }
            }
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .controlSize(.small)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(row.title))
    }
}
