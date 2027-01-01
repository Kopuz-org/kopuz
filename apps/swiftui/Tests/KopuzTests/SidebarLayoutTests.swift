import Foundation
import KopuzProto
import Testing
@testable import Kopuz

@MainActor
struct SidebarLayoutTests {
    private func defaults() -> UserDefaults {
        let name = "SidebarLayoutTests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: name)!
        defaults.removePersistentDomain(forName: name)
        return defaults
    }

    private let everything = Kopuz_V1_SourceCapabilities.with {
        $0.discover = true
        $0.scanFolders = true
    }

    @Test func startsWithThePagesGroupedAsBefore() {
        let layout = SidebarLayout(defaults: defaults())
        #expect(layout.isDefault)
        #expect(layout.blocks(everything) == [
            .pages([.home, .library, .discover, .radio]),
            .pages([.favorites, .genres, .folders, .downloads, .stats]),
            .pinned,
            .playlists,
        ])
        let bare = layout.blocks(.init()).flatMap { block -> [SidebarItem] in
            if case .pages(let items) = block { return items }
            return []
        }
        #expect(bare.contains(.home))
        #expect(!bare.contains(.discover) && !bare.contains(.folders))
    }

    @Test func hidingTheGapJoinsTheGroups() {
        let layout = SidebarLayout(defaults: defaults())
        layout.setShown(.gap, false)
        #expect(layout.blocks(everything).first == .pages(
            [.home, .library, .discover, .radio, .favorites, .genres, .folders, .downloads, .stats]
        ))
    }

    @Test func movingWithinAGroupLeavesHiddenItemsInPlace() {
        let layout = SidebarLayout(defaults: defaults())
        let songs = layout.order.firstIndex(of: .songs)
        layout.move(in: [.home, .library, .discover, .radio], from: IndexSet(integer: 3), to: 0)
        #expect(layout.blocks(everything).first == .pages([.radio, .home, .library, .discover]))
        #expect(layout.order.firstIndex(of: .songs) == songs)
    }

    @Test func changesSurviveARelaunch() {
        let store = defaults()
        let layout = SidebarLayout(defaults: store)
        layout.setShown(.albums, true)
        layout.setShown(.genres, false)
        layout.move(from: IndexSet(integer: layout.order.firstIndex(of: .playlists)!), to: 0)
        layout.tintedIcons = true
        layout.size = .large
        let reopened = SidebarLayout(defaults: store)
        #expect(reopened.order == layout.order)
        #expect(reopened.hidden == layout.hidden)
        #expect(reopened.tintedIcons)
        #expect(reopened.size == .large)
        reopened.reset()
        #expect(SidebarLayout(defaults: store).isDefault)
    }

    @Test func repairsAnOrderFromAnotherVersion() {
        let store = defaults()
        store.set(["radio", "home", "radio", "gone"], forKey: "sidebar.order")
        store.set([String](), forKey: "sidebar.hidden")
        let layout = SidebarLayout(defaults: store)
        #expect(Set(layout.order) == Set(SidebarItem.allCases))
        #expect(layout.order.count == SidebarItem.allCases.count)
        #expect(layout.order.firstIndex(of: .radio)! < layout.order.firstIndex(of: .home)!)
        #expect(!layout.isShown(.albums))
    }
}
