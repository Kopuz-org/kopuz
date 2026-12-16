import GRPCCore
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

@Test @MainActor func onlyTheLastHoveredPlayablePagePrefetches() async throws {
    let cache = CatalogCache()
    let album = CatalogCache.Key(kind: .album, id: "album")
    let playlist = CatalogCache.Key(kind: .playlist, id: "playlist")
    var requests: [String] = []
    cache.schedulePrefetch(album, inside: true) { requests.append("album") }
    cache.schedulePrefetch(album, inside: false) { requests.append("left") }
    cache.schedulePrefetch(playlist, inside: true) { requests.append("playlist") }
    cache.schedulePrefetch(.init(kind: .artist, id: "id"), inside: true) { requests.append("artist") }
    #expect(requests.isEmpty)
    let task = try #require(cache.dwell)
    await task.value
    #expect(requests == ["playlist"])
    cache.clear()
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

@Test @MainActor func onlyMissingOrUnsupportedPlaylistsTryAnAlbum() {
    for code: RPCError.Code in [.notFound, .unimplemented] {
        #expect(CatalogCache.canTryAlbum(after: RPCError(code: code, message: "missing")))
    }
    for code: RPCError.Code in [.permissionDenied, .unauthenticated, .deadlineExceeded, .unavailable] {
        #expect(!CatalogCache.canTryAlbum(after: RPCError(code: code, message: "retry")))
    }
    #expect(!CatalogCache.canTryAlbum(after: CancellationError()))
}
