import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "SearchResults"
    visible: true
    width: 1080
    height: 740
    when: windowShown
    Component { id: search; SearchPage { anchors.fill: parent } }
    Component { id: trigger; SearchTrigger {} }
    Component { id: tile; CatalogTile { modelData: test.hit; searching: true } }
    Component { id: listing; TrackColumn { width: test.width; tracks: [test.song]; context: ({ playlist: { id: "p" } }) } }
    SignalSpy { id: palette; target: Nav; signalName: "paletteRequested" }
    readonly property var song: ({ key: "t", title: "Track", credits: [{ key: "a", name: "Artist" }] })
    readonly property var hit: ({ id: "t", title: "Track", kind: "CATALOG_ITEM_TRACK", track: song })
    readonly property var album: ({ id: "b", title: "Album", artistKey: "a", artist: "Artist", kind: "CATALOG_ITEM_ALBUM" })
    readonly property var filters: ["all", "songs"].map(id => ({ id, label: { value: id } }))

    function init() {
        Store.activeSource = null
        Store.capabilities = {}
        Store.queueContext = {}
        Store.track = null
        Nav.query = ""
        Nav.trail = []
        Api.waiting = []
        palette.clear()
    }
    function last(name) {
        const call = Api.waiting.filter(item => item.name === name).pop()
        verify(!!call, name)
        return call
    }
    function test_library_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_library(data) {
        Theme.forced = data.tag
        Store.capabilities = { deleteFromDisk: true }
        const page = createTemporaryObject(search, test)
        verify(page)
        last("GetGenres").done({ genres: ["Jazz", "Soul"] })
        last("GetRecentlyAddedAlbums").done({ albums: [album] })
        compare(page.genres.length, 2)
        verify(findChild(page, "searchField").visible)
        page.search("Band")
        const stale = last("Search")
        page.search("One")
        last("Search").done({ tracks: Array(12).fill(song), albums: [album, { id: "c", title: "Two", artistKey: "b", artist: "Band" }] })
        compare(page.tracks.length, 12)
        tryVerify(() => Nav.listFocus?.rows === page.tracks)
        verify(!Nav.listFocus.canDelete)
        verify(!Nav.listFocus.handles({ key: Qt.Key_Delete }))
        compare(page.artists.map(item => item.key), ["a", "b"])
        stale.done({})
        compare(page.artists.length, 2)
        page.search("Other")
        verify(!findChild(page, "results").enabled)
        last("Search").fail({ message: "Error" })
        compare(page.failure, "Error")
        page.run()
        last("Search").done({})
        verify(!page.failure)
        page.search("")
        compare(page.results, null)
        const button = createTemporaryObject(trigger, test)
        findChild(button, "quickSearch").forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(palette.count, 1)
    }
    function test_catalog_data() { return test_library_data() }
    function test_catalog(data) {
        Theme.forced = data.tag
        Store.capabilities = { searchFilters: filters, searchRadio: true }
        const page = createTemporaryObject(search, test)
        page.search("test")
        compare(last("Search").request.filter, "all")
        const shelves = ["CAROUSEL", "HERO", "GRID", "TRACK_GRID", "LIST"].map(layout => ({
            title: layout, layout: "SHELF_LAYOUT_" + layout, items: layout === "LIST" ? [hit] : [hit, album], searchFilter: "songs"
        }))
        last("Search").done({ shelves })
        waitForRendering(page)
        compare(page.shelves.length, 5)
        page.choose("songs")
        compare(last("Search").request.filter, "songs")
        last("Search").done({ shelves: [shelves[0]], continuation: "more" })
        page.more()
        compare(last("Search").request.continuation, "more")
        last("Search").fail({ message: "lost" })
        verify(page.stalled)
        page.moreIfNeeded()
        verify(!page.paging)
        page.more()
        last("Search").done({ shelves: [{ items: [hit] }] })
        compare(page.shelves[0].items.length, 3)
        page.search("another")
        compare(last("Search").request.filter, "songs")
        Store.activeSource = { id: "new" }
        tryCompare(page, "filter", "all")
        last("Search").fail({ code: 16, message: "Sign in" })
        verify(page.signIn)
        const card = createTemporaryObject(tile, test)
        card.open()
        compare(last("SetQueue").request.context.trackRadio.key, "t")
        Store.track = song
        card.open()
        compare(Api.waiting.pop().name, "Toggle")
        const column = createTemporaryObject(listing, test)
        verify(!column.children[0].trackRow.current)
        Store.queueContext = { playlist: { id: "p" } }
        verify(column.children[0].trackRow.current)
    }

    function test_catalog_playback() {
        Store.playCatalog(album)
        last("GetCatalogDetail").done({ tracks: [song, song], continuation: "more" })
        compare(last("SetQueue").request.context.tracks.keys, ["t"])
        last("SetQueue").done({})
        compare(Store.catalogPlaying, "b")
        last("GetCatalogDetail").done({ tracks: [song, { key: "second" }], continuation: "more" })
        compare(last("SetQueue").request.mode, "QUEUE_MODE_APPEND")
        compare(last("SetQueue").request.context.tracks.keys, ["second"])
        last("SetQueue").done({})
        compare(Api.waiting.filter(item => item.name === "GetCatalogDetail").length, 2)
        CatalogCache.clear()
        Store.playCatalog(album)
        const late = last("GetCatalogDetail")
        Store.playTracks([song], 0)
        late.done({ tracks: [{ key: "late" }] })
        compare(last("SetQueue").request.context.tracks.keys, ["t"])
    }

    function test_no_duplicate_initial_search() {
        Nav.query = "ambient"
        const page = createTemporaryObject(search, test)
        compare(Api.waiting.filter(item => item.name === "Search").length, 1)
        page.visible = false
        page.visible = true
        wait(360)
        compare(Api.waiting.filter(item => item.name === "Search").length, 1)
    }
}
