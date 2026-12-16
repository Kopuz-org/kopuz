import KopuzProto
import Testing
@testable import Kopuz

@Test func splitGenresUseTheFirstAvailableCoverAndDropEmptyNames() {
    let genres = GenreInfo.index([
        .with { $0.genre = "Bop / Jazz; Ambient, " },
        .with { $0.genre = "Jazz"; $0.artwork = .init() },
        .with { $0.genre = "Bop / Jazz" }
    ])
    #expect(genres.map(\.id) == ["Ambient", "Bop", "Jazz"])
    #expect(genres.last?.artwork != nil)
    #expect(genres.first?.artwork == nil)
}

@Test func genreColumnsCycleThroughBothDirectionsAndOriginalOrder() {
    let tracks = ["Beta", "Alpha", "Delta"].map { title in Track.with { $0.title = title } }
    var order = GenreOrder()
    order.cycle(.title)
    #expect(order.apply(tracks).map(\.title) == ["Alpha", "Beta", "Delta"])
    order.cycle(.title)
    #expect(order.apply(tracks).map(\.title) == ["Delta", "Beta", "Alpha"])
    order.cycle(.title)
    #expect(order.apply(tracks) == tracks)
}

@Test @MainActor func cachedPagesExpireAfterTenMinutesAndEvictTheOldest() {
    let cache = CatalogCache()
    let start = ContinuousClock.now
    func page(_ i: Int) -> CatalogCache.Key { .init(kind: .page, id: String(i)) }
    for i in 0...64 {
        cache.store(.init(), for: page(i), now: start + .seconds(i))
    }
    #expect(cache.page(page(0)) == nil)
    #expect(cache.page(page(1))?.fresh(at: start + .seconds(600)) == true)
    #expect(cache.page(page(1))?.fresh(at: start + .seconds(601)) == false)
    #expect(cache.page(.init(kind: .album, id: "1")) == nil)
    cache.clear()
    #expect(cache.page(page(64)) == nil)
}

@Test @MainActor func libraryHeartChangesOverrideCatalogLikesWithoutLosingDislikes() {
    let changes = CatalogChanges()
    let item = CatalogItem.with {
        $0.track.key = "a"
        $0.actions.rateRef = "catalog"
        $0.actions.rating = .dislike
    }
    changes.changedFavorite("a", on: false)
    #expect(changes.rating(item) == .dislike)
    changes.changedFavorite("a", on: true)
    #expect(changes.rating(item) == .like)
    changes.clear()
    #expect(changes.rating(item) == .dislike)
}
