import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Discover"
    width: 1100
    height: 860
    visible: true
    when: windowShown
    Component { id: landing; DiscoverPage { anchors.fill: parent } }
    readonly property var song: ({ key: "t", title: "Song", artist: "Artist" })
    readonly property var album: ({ id: "a", title: "Album", artist: "Artist" })
    readonly property var catalog: ({ id: "a", title: "Album", kind: "CATALOG_ITEM_ALBUM" })
    readonly property var pages: ["radio", "new", "charts"].map(id => ({
        id, label: { value: id }, landing: id !== "new"
    }))

    function init() {
        Store.activeSource = { id: "one", name: "Music" }
        Store.capabilities = { discover: true, pages, searchFilters: [{}] }
        CatalogCache.clear()
        Api.waiting = []
    }

    function last(name) {
        return Api.waiting.filter(item => item.name === name).pop()
    }

    function open() {
        const page = createTemporaryObject(landing, test)
        tryVerify(() => !!last("GetDiscoverRows"))
        return page
    }

    function test_rows_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_rows(data) {
        Theme.forced = data.tag
        const page = open()
        verify(findChild(page, "discoverRefresh").disabled)
        const calls = Api.waiting.filter(item => item.name === "GetCatalogDetail")
        compare(calls.map(call => call.request.id), ["radio", "charts"])
        verify(!last("GetAlbums"))
        calls[1].done({ shelves: [{}, { items: [catalog] }, { items: [song] }] })
        compare(page.previews[1].items, [catalog])
        compare(page.previews[0].items, [])
        calls[0].fail({ code: 14, message: "offline" })
        last("GetDiscoverRows").done({ neverPlayed: [album] })
        verify(!page.loading && page.hasRows && !page.failure)
        compare(page.previews[0].error.message, "offline")
        findChild(page, "discoverRefresh").clicked()
        verify(page.loading)
        compare(page.previews[1].items, [catalog])
        last("RefreshDiscoverRows").done({ mixes: [catalog] })
        verify(page.loading)
        last("GetCatalogDetail").fail({ code: 9, message: "expired" })
        verify(page.signedOut)
        compare(findChild(page, "discoverState").actionLabel, "library_sign_in")
    }

    function test_library_data() { return test_rows_data() }
    function test_library(data) {
        Theme.forced = data.tag
        Store.capabilities = { completePlayHistory: true }
        verify(Store.canDiscover)
        const page = open()
        tryVerify(() => !!last("GetAlbums"))
        last("GetAlbums").done({ albums: [{ genre: "Soul / Blues, Jazz" }, { genre: "Soul;Blues", artwork: { version: 1 } },
            { genre: "Soul", artwork: { version: 2 } }], total: 3 })
        last("GetDiscoverRows").done({ forgottenFavorites: [song], neverPlayed: [album] })
        compare(page.genres.map(row => row.name), ["Blues", "Jazz", "Soul"])
        compare(page.genres[2].artwork.version, 1)
        const grid = findChild(page, "discoverGenres")
        tryVerify(() => grid.columns >= 3 && grid.height > 0 && grid.height === findChild(grid, "genreCover").height)
        tryVerify(() => !!findChild(page, "forgottenSong"))
        findChild(page, "forgottenSong").open()
        compare(last("SetQueue").request.context.trackRadio.key, "t")
        const oldRows = last("GetDiscoverRows")
        const oldAlbums = last("GetAlbums")
        Store.queueEpoch++
        wait(20)
        compare(last("GetDiscoverRows"), oldRows)
        compare(last("GetAlbums"), oldAlbums)
        Store.pagesRefreshed()
        tryVerify(() => !!last("RefreshDiscoverRows"))
        last("RefreshDiscoverRows").done({})
        tryVerify(() => !!page.genres?.length)
        verify(!page.empty)
    }

    Component {
        id: sample
        Rectangle {
            width: 204
            height: 124
            color: "#ff00ff"
            GenreCard {
                anchors.fill: parent
                anchors.margins: 2
                genre: "Soul"
                landscape: true
            }
        }
    }

    function test_genreCorners() {
        Theme.forced = "material"
        const view = createTemporaryObject(sample, test)
        const art = findChild(view, "genreCover")
        art.source = Qt.resolvedUrl("../assets/logo.png")
        tryCompare(art, "ready", true)
        // The logo is red over a green genre tile. Check both the art and its transparent corners.
        tryVerify(() => {
            const frame = grabImage(view)
            const x = Math.floor(frame.width / 3)
            const y = Math.floor(frame.height / 4)
            return frame.red(x, y) > frame.green(x, y) + 30
        })
        const image = grabImage(view)
        const scale = image.width / view.width
        for (const x of [3, view.width - 4])
            for (const y of [3, view.height - 4])
                compare(image.pixel(Math.floor(x * scale), Math.floor(y * scale)), view.color)
    }

    function test_genreCover_data() { return test_rows_data() }
    function test_genreCover(data) {
        Theme.forced = data.tag
        Store.capabilities = { completePlayHistory: true }
        const page = open()
        tryVerify(() => !!last("GetAlbums"))
        last("GetAlbums").done({ albums: [{ genre: "Electronic", artwork: { version: 1 } }], total: 1 })
        const grid = findChild(page, "discoverGenres")
        const cover = findChild(grid, "genreCover")
        const label = findChild(grid, "genreName")
        cover.source = Qt.resolvedUrl("../assets/logo.png")
        tryCompare(cover, "ready", true)
        tryVerify(() => cover.width > 0 && cover.height === grid.height)
        compare(cover.height, Math.max(Theme.font.normal * 7, Math.round(cover.width * 9 / 16)))
        compare(label.lineCount, 1)
        verify(!label.truncated)
        verify(label.y + label.height <= cover.height - Theme.spacing.larger)
        verify(Theme.contrast(label.color, Theme.scrim) >= 4.5)
    }

    function test_narrowHeader_data() { return test_rows_data() }
    function test_narrowHeader(data) {
        Theme.forced = data.tag
        const page = open()
        page.anchors.fill = undefined
        page.width = Theme.minimumPageWidth
        const title = findChild(page, "discoverTitle")
        waitForRendering(page)
        verify(!title.truncated)
        const refresh = findChild(page, "discoverRefresh")
        const center = refresh.mapToItem(page, refresh.width / 2, refresh.height / 2)
        compare(Math.round(center.x + refresh.width / 2), page.width - Theme.spacing.extraLarge)
    }

    function test_source() {
        Store.activeSource = null
        Store.capabilities = {}
        const page = createTemporaryObject(landing, test)
        wait(10)
        verify(!last("GetDiscoverRows"))
        Store.activeSource = { id: "one" }
        Store.capabilities = { discover: true, searchFilters: [{}] }
        tryVerify(() => !!last("GetDiscoverRows"))
        const old = last("GetDiscoverRows")
        Store.activeSource = { id: "two" }
        tryVerify(() => last("GetDiscoverRows") !== old)
        old.done({ mixes: [catalog] })
        last("GetDiscoverRows").fail({ code: 12 })
        verify(page.empty)
        page.reload(true)
        last("RefreshDiscoverRows").fail({ code: 14, message: "offline" })
        compare(page.failure.message, "offline")
        findChild(page, "discoverState").action()
        last("RefreshDiscoverRows").done({ mixes: [catalog] })
        verify(page.hasRows && !page.loading && !page.failure)
        const beforeAuth = last("GetDiscoverRows")
        Store.activeSource = { id: "two", authenticated: true }
        tryVerify(() => last("GetDiscoverRows") !== beforeAuth)
    }
}
