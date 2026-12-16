import SwiftUI

enum HomeShelf: String, CaseIterable, Identifiable, Codable {
    case forYou, featured, jump, listen, additions, releases, genre, artists, playlists, recents, catalog
    var id: Self { self }

    var title: LocalizedStringKey {
        switch self {
        case .forYou: "For You"
        case .featured: "Featured Album"
        case .jump: "Jump Back In"
        case .listen: "Listen Now"
        case .additions: "Recently Added"
        case .releases: "New Releases"
        case .genre: "Made for You"
        case .artists: "Top Artists"
        case .playlists: "Your Playlists"
        case .recents: "Recently Played"
        case .catalog: "Recommendations"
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
}

@propertyWrapper @MainActor
struct HomeArrangement: DynamicProperty {
    @WindowSetting("home.local") private var local = Data()
    @WindowSetting("home.catalog") private var catalog = Data()
    private var usesCatalog: Bool { !Daemon.shared.capabilities.pages.isEmpty }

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
    @State private var confirmReset = false

    var body: some View {
        Section("Home") {
            ForEach(layout.order) { row in
                ShelfEditor(row: row, layout: $layout)
                    .settingTarget(row == layout.order.first ? "home" : "home.\(row.id)")
            }
            Button("Reset Home…") { confirmReset = true }
                .confirmationDialog("Reset Home?", isPresented: $confirmReset) {
                    Button("Reset Home", role: .destructive) { _layout.reset() }
                }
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
                Picker("Listen Now Layout", selection: $layout.list) {
                    Text("Cards").tag(false)
                    Text("List").tag(true)
                }
                .labelsHidden().pickerStyle(.segmented).fixedSize()
            } else if row == .featured {
                Button("Shorter", systemImage: "minus") { layout.resize(layout.height - 40) }
                    .disabled(layout.height == 220)
                Text("\(layout.height) pt").monospacedDigit()
                Button("Taller", systemImage: "plus") { layout.resize(layout.height + 40) }
                    .disabled(layout.height == 800)
            }
            Button("Move Up", systemImage: "chevron.up") { layout.move(row, by: -1) }
                .disabled(row == layout.order.first)
            Button("Move Down", systemImage: "chevron.down") { layout.move(row, by: 1) }
                .disabled(row == layout.order.last)
            Button(hidden ? "Show Section" : "Hide Section", systemImage: hidden ? "eye.slash" : "eye") {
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
