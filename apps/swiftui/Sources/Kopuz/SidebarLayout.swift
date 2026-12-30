import KopuzProto
import SwiftUI

/// Everything the sidebar can show, in one list the person orders: its pages, the gap that sets
/// two groups of them apart, and the pinned and playlists sections.
enum SidebarItem: String, CaseIterable, Identifiable {
    case home, library, songs, albums, artists, allPlaylists, discover, radio
    case gap
    case favorites, genres, folders, downloads, stats
    case pinned, playlists

    var id: Self { self }

    /// The Library's own tabs start hidden: the Library row already leads to them.
    static let hiddenAtFirst: Set<SidebarItem> = [.songs, .albums, .artists, .allPlaylists]

    var target: SidebarTarget? {
        switch self {
        case .home: .page(.home)
        case .library: .page(.library)
        case .songs: .tab(.songs)
        case .albums: .tab(.albums)
        case .artists: .tab(.artists)
        case .allPlaylists: .tab(.playlists)
        case .discover: .page(.discover)
        case .radio: .page(.radio)
        case .favorites: .page(.favorites)
        case .genres: .page(.genres)
        case .folders: .page(.folders)
        case .downloads: .page(.downloads)
        case .stats: .page(.stats)
        case .gap, .pinned, .playlists: nil
        }
    }

    var title: String {
        switch self {
        case .allPlaylists: String(localized: "All Playlists")
        case .gap: String(localized: "Space Between Groups")
        case .pinned: fluent("pinned")
        case .playlists: fluent("playlists")
        default: target?.title ?? ""
        }
    }

    var symbol: String {
        switch self {
        case .gap: "arrow.up.and.down"
        case .pinned: "pin"
        case .playlists: "music.note.list"
        default: target?.symbol ?? ""
        }
    }

    func available(_ capabilities: Kopuz_V1_SourceCapabilities) -> Bool {
        switch self {
        case .discover: capabilities.discover || !capabilities.pages.isEmpty
        case .folders: capabilities.scanFolders
        default: true
        }
    }
}

/// What a sidebar row leads to: a page, or the Library opened on one of its tabs.
enum SidebarTarget: Hashable {
    case page(Destination)
    case tab(LibraryTab)

    var title: String {
        switch self {
        case .page(let destination): destination.title
        case .tab(let tab): tab.title
        }
    }

    var symbol: String {
        switch self {
        case .page(let destination): destination.symbol
        case .tab(let tab): tab.symbol
        }
    }
}

enum SidebarSize: String, CaseIterable, Identifiable {
    case system, small, medium, large

    var id: Self { self }

    var title: LocalizedStringKey {
        switch self {
        case .system: "Same as System"
        case .small: "Small"
        case .medium: "Medium"
        case .large: "Large"
        }
    }

    func resolved(system: SidebarRowSize) -> SidebarRowSize {
        switch self {
        case .system: system
        case .small: .small
        case .medium: .medium
        case .large: .large
        }
    }
}

/// How this app's sidebar is arranged, kept in its own defaults.
@MainActor @Observable
final class SidebarLayout {
    static let shared = SidebarLayout()

    enum Block: Equatable {
        case pages([SidebarItem])
        case pinned
        case playlists
    }

    private(set) var order: [SidebarItem]
    private(set) var hidden: Set<SidebarItem>
    var tintedIcons: Bool { didSet { defaults.set(tintedIcons, forKey: Self.tintedKey) } }
    var size: SidebarSize { didSet { defaults.set(size.rawValue, forKey: Self.sizeKey) } }
    @ObservationIgnored private let defaults: UserDefaults

    private static let orderKey = "sidebar.order"
    private static let hiddenKey = "sidebar.hidden"
    private static let tintedKey = "sidebar.tintedIcons"
    private static let sizeKey = "sidebar.size"

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        let stored = defaults.stringArray(forKey: Self.orderKey)?.compactMap(SidebarItem.init)
        order = Self.completed(stored ?? [])
        let storedHidden = defaults.stringArray(forKey: Self.hiddenKey).map { Set($0.compactMap(SidebarItem.init)) }
        hidden = (storedHidden ?? SidebarItem.hiddenAtFirst)
            .union(SidebarItem.hiddenAtFirst.subtracting(stored ?? []))
        tintedIcons = defaults.bool(forKey: Self.tintedKey)
        size = defaults.string(forKey: Self.sizeKey).flatMap(SidebarSize.init) ?? .system
    }

    var isDefault: Bool {
        order == SidebarItem.allCases && hidden == SidebarItem.hiddenAtFirst && !tintedIcons && size == .system
    }

    func isShown(_ item: SidebarItem) -> Bool { !hidden.contains(item) }

    func setShown(_ item: SidebarItem, _ shown: Bool) {
        if shown { hidden.remove(item) } else { hidden.insert(item) }
        save()
    }

    func move(from source: IndexSet, to destination: Int) {
        order.move(fromOffsets: source, toOffset: destination)
        save()
    }

    /// Reorders the rows of one group. Whatever is hidden between them stays where it is.
    func move(in group: [SidebarItem], from source: IndexSet, to destination: Int) {
        let slots = order.indices.filter { group.contains(order[$0]) }
        var moved = group
        moved.move(fromOffsets: source, toOffset: destination)
        guard slots.count == moved.count else { return }
        for (slot, item) in zip(slots, moved) { order[slot] = item }
        save()
    }

    func reset() {
        order = SidebarItem.allCases
        hidden = SidebarItem.hiddenAtFirst
        tintedIcons = false
        size = .system
        save()
    }

    func blocks(_ capabilities: Kopuz_V1_SourceCapabilities) -> [Block] {
        var blocks: [Block] = []
        var pages: [SidebarItem] = []
        func close() {
            if !pages.isEmpty { blocks.append(.pages(pages)) }
            pages = []
        }
        for item in order where isShown(item) && item.available(capabilities) {
            switch item {
            case .gap: close()
            case .pinned:
                close()
                blocks.append(.pinned)
            case .playlists:
                close()
                blocks.append(.playlists)
            default: pages.append(item)
            }
        }
        close()
        return blocks
    }

    private func save() {
        defaults.set(order.map(\.rawValue), forKey: Self.orderKey)
        defaults.set(hidden.map(\.rawValue).sorted(), forKey: Self.hiddenKey)
    }

    /// The stored order with each item once, and items a later version adds put after the one
    /// they follow by default.
    private static func completed(_ stored: [SidebarItem]) -> [SidebarItem] {
        var seen: Set<SidebarItem> = []
        var order = stored.filter { seen.insert($0).inserted }
        for (index, item) in SidebarItem.allCases.enumerated() where !seen.contains(item) {
            let before = index > 0 ? order.firstIndex(of: SidebarItem.allCases[index - 1]) : nil
            order.insert(item, at: before.map { $0 + 1 } ?? 0)
        }
        return order
    }
}

/// Hide this row, or open the sheet that arranges them all.
struct SidebarItemMenu: View {
    let item: SidebarItem

    var body: some View {
        Button("Hide from Sidebar", systemImage: "eye.slash") {
            SidebarLayout.shared.setShown(item, false)
        }
        Button("Customize Sidebar…", systemImage: "slider.horizontal.3") {
            Shell.shared.customizingSidebar = true
        }
    }
}

/// How the rows look, in the sheet and in the Appearance settings.
struct SidebarStyleControls: View {
    var body: some View {
        @Bindable var layout = SidebarLayout.shared
        Picker("Row Size", selection: $layout.size) {
            ForEach(SidebarSize.allCases) { Text($0.title).tag($0) }
        }
        Toggle("Use Accent Color for Icons", isOn: $layout.tintedIcons)
    }
}

struct SidebarCustomizeSheet: View {
    private var layout: SidebarLayout { .shared }
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        SheetScaffold(
            title: "Customize Sidebar",
            subtitle: String(localized: "Drag to reorder. Clear a box to hide it."),
            width: 420,
            height: 640,
            minHeight: 420
        ) {
            VStack(spacing: 0) {
                List {
                    ForEach(layout.order) { item in
                        row(item)
                    }
                    .onMove { layout.move(from: $0, to: $1) }
                }
                .listStyle(.inset)
                .scrollContentBackground(.hidden)
                Divider()
                Form {
                    SidebarStyleControls()
                }
                .padding(.horizontal, 18)
                .padding(.vertical, 12)
            }
        } actions: {
            Button("Reset to Default") { layout.reset() }
                .disabled(layout.isDefault)
            Button("Done") { dismiss() }
                .keyboardShortcut(.defaultAction)
        }
        .onExitCommand { dismiss() }
    }

    private func row(_ item: SidebarItem) -> some View {
        let available = item.available(Daemon.shared.capabilities)
        return HStack(spacing: 8) {
            Toggle(isOn: Binding(
                get: { layout.isShown(item) },
                set: { layout.setShown(item, $0) }
            )) {
                Label {
                    Text(item.title)
                } icon: {
                    Image(systemName: item.symbol)
                        .foregroundStyle(.secondary)
                        .frame(width: 20)
                }
            }
            .toggleStyle(.checkbox)
            Spacer(minLength: 8)
            if !available {
                Text("Not in this source")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Image(systemName: "line.3.horizontal")
                .foregroundStyle(.tertiary)
                .accessibilityHidden(true)
        }
        .padding(.vertical, 2)
        .accessibilityActions {
            Button("Move Up") { shift(item, by: -1) }
            Button("Move Down") { shift(item, by: 1) }
        }
    }

    private func shift(_ item: SidebarItem, by step: Int) {
        guard let index = layout.order.firstIndex(of: item), layout.order.indices.contains(index + step) else { return }
        layout.move(from: IndexSet(integer: index), to: step > 0 ? index + 2 : index - 1)
    }
}
