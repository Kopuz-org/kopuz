import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Selection"
    width: 900
    height: 680
    visible: true
    when: windowShown
    readonly property var songs: ["a", "b", "c", "d", "e"].map(key => ({ key, title: key }))
    Component { id: model; Selection { rows: test.songs } }
    Component { id: column; TrackColumn { width: test.width; tracks: test.songs; primaryList: true } }
    Component { id: listing; PagedList { width: test.width; height: test.height; call: "GetTracks"; items: reply => reply.items } }
    Component { id: pill; SelectionBar {} }

    function init() {
        Api.waiting = []
        Store.favorites = {}
        Nav.clearSelection()
    }

    Component {
        id: page
        ScrollPage {
            property alias list: list
            width: test.width
            height: test.height
            TrackColumn { id: list; primaryList: true }
        }
    }
    Component { id: rowTable; TrackTable {} }
    function test_long_list() {
        const view = createTemporaryObject(page, test)
        const list = view.list
        list.tracks = Array.from({ length: 1000 }, (_, at) => ({ key: "k" + at, title: "Song " + at }))
        waitForRendering(view)
        const built = () => list.children.filter(child => !!child.trackRow).length
        verify(built() > 5 && built() < 80, "built " + built())
        compare(list.children[999].trackRow, null)
        list.forceActiveFocus()
        list.move(999)
        verify(!!list.children[999].trackRow)
        tryVerify(() => list.children[999].mapToItem(view, 0, 0).y < view.height)
        verify(built() < 80)
        view.contentY = 0
        verify(!!list.children[0].trackRow)
        compare(list.currentRow().track.key, "k999")
    }

    // Rows are rounded to whole pixels, and disc headings sit between them.
    function test_long_list_stays_filled_data() {
        return [{ tag: "compact", discs: false }, { tag: "box set", discs: true }]
    }
    function test_long_list_stays_filled(data) {
        const view = createTemporaryObject(page, test)
        const list = view.list
        const table = createTemporaryObject(rowTable, test, { rowHeight: data.discs ? 56 : 43.2 })
        list.table = table
        list.groupDiscs = data.discs
        list.tracks = Array.from({ length: 1500 }, (_, at) => ({ key: "k" + at, title: "Song " + at, discNumber: 1 + Math.floor(at / 10) }))
        waitForRendering(view)
        for (const part of [0.5, 0.75, 1]) {
            view.contentY = (view.contentHeight - view.height) * part
            wait(0)
            const blank = list.children.filter(child => child.loaded === false
                && child.mapToItem(view, 0, 0).y + child.height > 0 && child.mapToItem(view, 0, 0).y < view.height)
            compare(blank.length, 0)
            const built = list.children.filter(child => !!child.trackRow).length
            verify(built < 120, "built " + built)
        }
    }

    function test_ranges() {
        const picked = createTemporaryObject(model, test)
        verify(!picked.click(2, Qt.ShiftModifier))
        picked.click(0, Qt.ControlModifier)
        picked.click(2, Qt.ControlModifier)
        picked.click(4, Qt.ShiftModifier)
        compare(picked.tracks(), [songs[0], songs[2], songs[3], songs[4]])
        picked.click(3, Qt.ShiftModifier)
        compare(picked.tracks(), [songs[0], songs[2], songs[3]])
        picked.click(2, Qt.NoModifier)
        compare(picked.tracks(), [songs[0], songs[3]])
        picked.rows = songs.slice(1)
        picked.retain()
        compare(picked.tracks(), [songs[3]])
        picked.all()
        picked.click(4, Qt.NoModifier)
        compare(picked.count, 4)
        picked.click(2, Qt.NoModifier)
        compare(picked.count, 3)
    }

    function test_select_all_resolves_on_action() {
        const list = createTemporaryObject(listing, test)
        const first = Api.waiting.pop()
        first.done({ total: 5, items: songs.slice(0, 2) })
        const picked = list.selection
        Api.waiting = []
        picked.all()
        compare(picked.count, 5)
        compare(Api.waiting.length, 0)
        let received = []
        picked.perform(items => received = items)
        Api.waiting.pop().fail({ message: "Failed" })
        compare(received.length, 0)
        compare(Store.notice, "Failed")
        compare(picked.count, 5)
        picked.perform(items => received = items)
        Api.waiting.pop().done({ total: 5, items: songs })
        compare(received, songs)
        compare(picked.count, 0)
        picked.all()
        picked.perform(items => received = [])
        picked.clear()
        Api.waiting.pop().done({ total: 5, items: songs })
        compare(received, songs)
    }

    function test_undo_duplicate_playlist_slots() {
        Nav.removePlaylistRows({ id: "p", trackKeys: ["a", "b", "a", "c", "d"] }, [0, 2], true)
        const requests = []
        function answer() {
            const call = Api.waiting.shift()
            requests.push([call.name, call.request])
            if (call.done)
                call.done({})
        }
        answer()
        answer()
        compare(Store.noticeAction.label, "undo")
        Store.noticeAction.run()
        answer()
        answer()
        answer()
        compare(requests, [
            ["RemovePlaylistTrack", { id: "p", index: 2 }],
            ["RemovePlaylistTrack", { id: "p", index: 0 }],
            ["AddPlaylistTracks", { id: "p", keys: ["a", "a"] }],
            ["ReorderPlaylist", { id: "p", from: 3, to: 0 }],
            ["ReorderPlaylist", { id: "p", from: 4, to: 2 }]
        ])
    }

    Component { id: album; AlbumPage { width: test.width; height: test.height; albumId: "a" } }
    Component { id: playlist; PlaylistPage { width: test.width; height: test.height; playlistId: "p" } }

    function test_hero_data() {
        return [{ tag: "album", page: album }, { tag: "playlist", page: playlist }]
    }
    function test_hero(data) {
        Store.capabilities = { deleteFromDisk: true, playlists: "PLAYLIST_CAPABILITY_REORDER" }
        Store.playlists = [{ id: "p", name: "Songs", trackKeys: ["a", "b", "a"] }]
        const page = createTemporaryObject(data.page, test)
        verify(page)
        if (data.page === album)
            page.allTracks = songs
        else
            Api.waiting.filter(call => call.name === "GetTracksByKeys").pop().done({ items: songs })
        const action = findChild(page, "pickAll")
        verify(action.visible)
        action.clicked()
        compare(Nav.selectionCount, page.tracks.length)
        compare(Nav.selection.canDelete, data.page === album)
        if (data.page === playlist) {
            Nav.selection.click(0, Qt.NoModifier)
            compare(Nav.selectionCount, 2)
            compare(Nav.selection.tracks().map(item => item.key), ["b", "a"])
        }
    }

    SignalSpy { id: menus; target: Nav; signalName: "menuRequested" }

    function test_actions_data() { return test_cursor_data() }
    function test_actions(data) {
        Theme.forced = data.look
        const list = createTemporaryObject(column, test)
        const bar = createTemporaryObject(pill, test)
        const original = test.width
        const caps = Store.capabilities
        try {
            Store.capabilities = { playlists: "PLAYLIST_CAPABILITY_REORDER" }
            let removed = []
            list.removeRows = rows => removed = rows
            list.selection.click(1, Qt.ControlModifier)
            list.selection.click(3, Qt.ControlModifier)
            test.width = 1400
            tryVerify(() => !bar.compact)
            const full = bar.implicitWidth
            test.width = Math.floor(bar.expandedWidth)
            tryVerify(() => bar.compact && bar.implicitWidth < full)
            const chosen = list.children[1].trackRow
            menus.clear()
            findChild(chosen, "trackActions").clicked()
            const entries = menus.signalArguments[0][0]
            compare(entries[0].label, "b +1")
            entries.find(item => item.label === Api.t("remove_from_playlist")).action()
            compare(removed, [1, 3])
            compare(list.selection.count, 0)
            list.selection.all()
            Nav.rowMenu(list.children[1].trackRow)
            compare(menus.signalArguments[1][0][0].label, "a +4")
        } finally {
            test.width = original
            Store.capabilities = caps
        }
    }

    function test_cursor_data() {
        return [{ tag: "kopuz", look: "kopuz" }, { tag: "material", look: "material" }]
    }
    function test_cursor(data) {
        Theme.forced = data.look
        const list = createTemporaryObject(column, test)
        const bar = createTemporaryObject(pill, test)
        waitForRendering(list)
        compare(Nav.listFocus, list.selection)
        const row = list.children[2].trackRow
        verify(row.track)
        mouseClick(row, row.width / 2, row.height / 2)
        compare(list.current, 2)
        verify(list.activeFocus)
        mousePress(row, row.width / 2, row.height / 2)
        tryCompare(list.selection, "count", 1, 1200)
        mouseRelease(row, row.width / 2, row.height / 2)
        compare(bar.count, 1)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Return)
        compare(bar.count, 2)
        keyClick(Qt.Key_Return, Qt.ShiftModifier)
        const request = Api.waiting.filter(call => call.name === "SetQueue").pop().request
        compare(request.mode, "QUEUE_MODE_PLAY_NEXT")
        compare(request.context.tracks.keys, ["c", "d"])
        compare(bar.count, 0)
        keyClick(Qt.Key_D, Qt.ControlModifier)
        verify(Store.isFavorite("d"))
        list.selection.all()
        let removed = []
        list.removeRows = indices => removed = indices
        keyClick(Qt.Key_Delete)
        compare(removed, [0, 1, 2, 3, 4])
    }
}
