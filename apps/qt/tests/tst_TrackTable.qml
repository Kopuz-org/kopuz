import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "LibraryColumns"
    width: 1130
    height: 800
    visible: true
    when: windowShown
    Component { id: table; TrackTable { available: test.width } }
    Component { id: library; LibraryPage { anchors.fill: parent } }
    Component { id: listing; PagedList { width: test.width; height: test.height; call: "GetTracks"; items: reply => reply.items } }
    readonly property var songs: [
        { key: "a", title: "First", albumId: "one", album: "Alpha", artist: "A", trackNumber: 2, bitrate: 300, offline: true },
        { key: "b", title: "Second", albumId: "two", album: "Beta", artist: "B", trackNumber: 1, bitrate: 100, explicit: true },
        { key: "c", title: "Third", albumId: "one", album: "Alpha", artist: "A", trackNumber: 1, bitrate: 200, cached: true }
    ]
    function init() {
        UiPrefs.load([])
        Nav.libraryTab = "songs"
        Nav.libraryFilters = {}
        Nav.setLibrarySort("songs", { sort: "TRACK_SORT_DATE_ADDED" })
        Nav.setLibrarySort("favorites", { sort: "TRACK_SORT_UNSPECIFIED" })
        Api.waiting = []
    }

    function test_layout() {
        const layout = createTemporaryObject(table, test)
        compare(layout.columns.map(item => item.id), ["title", "artist", "album", "durationMs"])
        layout.toggle("title")
        verify(layout.visibleFields.includes("title"))
        layout.reorder("album", "title")
        compare(layout.columns[0].id, "album")
        layout.resize("album", 850)
        compare(layout.layout.widths.album, 600)
        layout.resize("album", -50)
        compare(layout.layout.widths.album, 60)
        layout.toggle("genre")
        layout.available = 540
        verify(!layout.columns.some(item => item.id === "genre"))
        layout.available = 480
        verify(layout.stacked)
        layout.facet = "favorites"
        verify(!layout.layout.widths)
        layout.press("artist")
        compare(layout.order, "artist")
        layout.press("artist")
        verify(layout.descending)
        layout.press("artist")
        compare(layout.order, "")
        layout.facet = "songs"
        compare(layout.layout.widths.album, 60)
    }

    function test_group() {
        const layout = createTemporaryObject(table, test)
        layout.rows = songs
        layout.groupBy("year")
        const read = Api.waiting.filter(item => item.name === "GetAlbums" && item.request.query?.ids).pop()
        compare(read.request.query.ids.ids, ["one", "two"])
        read.done({ albums: [{ id: "one", year: 2001, genre: "Jazz" }, { id: "two", year: 1998 }] })
        compare(layout.sortedRows(songs).map(track => track.groupLabel), ["1998", "2001", "2001"])
        compare(layout.cell(songs[0], "genre"), "Jazz")
        layout.groupBy("album")
        layout.press("album")
        compare(layout.sortedRows(songs).map(track => track.key), ["b", "c", "a"])
        layout.groupBy("artist")
        const mixed = Array.from({ length: 40 }, (_, at) => ({ key: String(at), title: "T", artist: "A",
            album: at % 2 ? "Beta" : "Alpha", trackNumber: Math.floor(at / 2) + 1 }))
        compare(layout.sortedRows(mixed).map(track => track.album + track.trackNumber),
            Array.from({ length: 40 }, (_, at) => (at < 20 ? "Alpha" : "Beta") + (at % 20 + 1)))
        layout.press("bitrate")
        compare(layout.group, "")
        compare(layout.sortedRows(songs).map(track => track.key), ["b", "c", "a"])
        layout.toggle("rating")
        Api.waiting.filter(item => item.name === "GetStats").pop().done({ ratings: { a: 3 } })
        compare(layout.cell(songs[0], "rating"), "★★★")
    }

    function test_scroll_data() { return test_click_data() }
    function test_scroll(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(library, test)
        const list = page.view
        const items = Array.from({ length: 64 }, (_, i) => ({ key: String(i), title: "Song " + i }))
        Api.waiting.filter(item => item.name === "GetTracks").pop().done({ items, total: items.length })
        waitForRendering(page)
        list.contentY = list.height
        waitForRendering(page)
        verify(!list.section.delegate)
        verify(!findChild(list, "groupLabel"))
        const sort = findChild(page, "sort_title")
        compare(list.mapToItem(page, 0, 0).y, sort.mapToItem(page, 0, sort.height).y)
        const thumb = findChild(list, "scrollThumb")
        // Rows end in a button, so the bar and its hit area stay in the margin.
        verify(thumb.mapToItem(list, 0, 0).x >= list.width - list.rightMargin)
        Theme.forced = ""
    }

    function test_click_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_click(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(library, test)
        const list = page.view
        const read = Api.waiting.filter(item => item.name === "GetTracks").pop()
        read.done({ items: songs, total: songs.length })
        waitForRendering(page)
        compare(list.count, 3)
        const button = findChild(page, "sort_title")
        verify(button)
        button.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(page.songFilter.sort, "TRACK_SORT_TITLE")
        verify(list.stale)
        verify(!list.enabled)
        Api.waiting.filter(item => item.name === "GetTracks").pop().done({ items: songs, total: songs.length })
        verify(!list.stale)
        verify(list.enabled)
        list.selection.click(1, Qt.ControlModifier)
        compare(list.selection.count, 1)
        page.layoutTable.groupBy("album")
        Api.waiting.filter(item => item.name === "GetTracks").pop().done({ items: songs, total: songs.length })
        compare(list.rows.map(row => row.groupLabel), ["Alpha", "Alpha", "Beta"])
        waitForRendering(page)
        compare(list.currentSection, "Alpha")
    }

    function test_year_batches() {
        const page = createTemporaryObject(library, test)
        const list = page.view
        page.layoutTable.groupBy("year")
        Api.waiting.filter(item => item.name === "GetTracks").pop().done({ items: songs, total: songs.length })
        waitForRendering(page)
        compare(list.currentSection, Api.t("library_group_unknown"))
        Api.waiting.filter(item => item.name === "GetAlbums" && item.request.query?.ids).pop().done({ albums: [{ id: "one", year: 2001 }, { id: "two", year: 1998 }] })
        waitForRendering(page)
        compare(list.rows.map(row => row.groupLabel), ["1998", "2001", "2001"])
        compare(list.currentSection, "1998")
        const labels = list.contentItem.children.filter(item => item.visible && item.objectName === "groupLabel")
        compare(labels.map(item => item.heading).sort(), ["1998", "2001"])
    }

    function test_extend() {
        const list = createTemporaryObject(listing, test)
        Api.waiting.pop().done({ items: songs.slice(0, 1), total: songs.length })
        list.selection.click(0, Qt.ControlModifier)
        list.extend(2)
        verify(list.selection.resolving)
        Api.waiting.pop().done({ items: songs, total: 3 })
        compare(list.selection.count, 3)
        compare(list.currentIndex, 2)
    }

    function test_folder() {
        Nav.playlistFromFolder("/test/Music/")
        const call = Api.waiting.pop()
        compare(call.name, "GetFolderTracks")
        compare(call.request.prefix, "/test/Music/")
        call.done({ items: songs, total: songs.length })
        compare(Api.waiting.pop().request, { name: "Music", keys: ["a", "b", "c"] })
    }
}
