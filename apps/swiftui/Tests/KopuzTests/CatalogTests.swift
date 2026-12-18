import GRPCCore
import KopuzProto
import Testing
@testable import Kopuz

@Test func homePagesTheLastShelfOnlyAfterThePageEnds() {
    var rows = CatalogRows()
    let first = CatalogDetail.with {
        $0.continuation = "next"
        $0.tracks = [.with { $0.key = "a" }]
        $0.shelves = [.with { $0.continuation = "more"; $0.items = [.with { $0.id = "one" }] }]
    }
    rows.receive(first, plainFeed: false, after: nil)
    #expect(rows.continuation == "next")
    rows.receive(.with { $0.tracks = [.with { $0.key = "b" }] }, plainFeed: false, after: "next")
    #expect(rows.shelves.first?.items.map(\.id) == ["a", "b"])
    #expect(rows.continuation == "more")
    rows.receive(.with {
        $0.shelves = [.with { $0.continuation = "more"; $0.items = [.with { $0.id = "two" }] }]
    }, plainFeed: false, after: "more")
    #expect(rows.shelves.last?.items.map(\.id) == ["one", "two"])
    #expect(rows.continuation == nil)
    var plain = CatalogRows()
    plain.receive(first, plainFeed: true, after: nil)
    plain.receive(.init(), plainFeed: true, after: "next")
    #expect(plain.continuation == nil)
}

@Test func homePlacesTheCatalogFiltersAboveTheFirstVisibleFeedRow() {
    var layout = HomeLayout(catalog: true)
    #expect(layout.chipRow(hasMix: true) == .forYou)
    #expect(layout.chipRow(hasMix: false) == .catalog)
    layout.hidden.insert(.forYou)
    #expect(layout.chipRow(hasMix: true) == .catalog)
    layout.hidden.remove(.forYou)
    layout.move(.catalog, by: -1)
    #expect(layout.chipRow(hasMix: true) == .catalog)
    layout.hidden.insert(.catalog)
    #expect(layout.chipRow(hasMix: true) == nil)
}

@Test func pressingTheSelectedCatalogFilterReturnsToTheSourcePage() {
    let first = Kopuz_V1_CatalogChip.with { $0.id = "first"; $0.selected = true }
    let second = Kopuz_V1_CatalogChip.with { $0.id = "second" }
    var filters = CatalogFilters()
    filters.update([first, second])
    #expect(filters.selected(first))
    filters.toggle(first)
    #expect(!filters.selected(first))
    filters.toggle(second)
    filters.update([])
    #expect(filters.chips.count == 2)
    #expect(filters.page == second.id)
    filters.toggle(second)
    #expect(filters.page == nil)
    #expect(!filters.selected(first))
}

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

@Test @MainActor func searchKeepsPagingWhileTheLoadingRowStaysOnScreen() async throws {
    func page(_ n: Int, last: Int) -> Kopuz_V1_SearchResults {
        .with {
            $0.tracks = [.with { $0.key = "t\(n)" }]
            if n < last { $0.continuation = "c\(n)" }
        }
    }
    var asked: [String] = []
    let pages = SearchPages()
    pages.show(page(1, last: 5)) { token in
        asked.append(token)
        return page(Int(token.dropFirst())! + 1, last: 5)
    }
    #expect(asked.isEmpty)
    pages.visible = true
    for _ in 0..<50 where pages.results?.hasContinuation == true {
        await pages.request?.value
    }
    #expect(asked == ["c1", "c2", "c3", "c4"])
    #expect(pages.results?.tracks.map(\.key) == ["t1", "t2", "t3", "t4", "t5"])
    #expect(pages.loading == false)

    // A failed page waits for Retry, and a page answering an older search is dropped.
    var fail = true
    pages.show(page(1, last: 3)) { token in
        if fail { throw RPCError(code: .unavailable, message: "down") }
        return page(Int(token.dropFirst())! + 1, last: 3)
    }
    await pages.request?.value
    #expect(pages.failed)
    #expect(pages.results?.tracks.count == 1)
    fail = false
    pages.retry()
    for _ in 0..<50 where pages.results?.hasContinuation == true {
        await pages.request?.value
    }
    #expect(pages.results?.tracks.map(\.key) == ["t1", "t2", "t3"])

    pages.visible = false
    pages.show(page(1, last: 4)) { _ in page(9, last: 9) }
    pages.visible = true
    let stale = pages.request
    pages.show(.with { $0.tracks = [.with { $0.key = "new" }] })
    await stale?.value
    #expect(pages.results?.tracks.map(\.key) == ["new"])
}
