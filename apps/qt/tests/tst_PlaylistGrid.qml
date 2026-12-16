import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "PlaylistGrid"
    width: 1080
    height: 720
    visible: true
    when: windowShown
    Component { id: listing; PlaylistGrid { anchors.fill: parent } }
    Component { id: folder; PlaylistFolderPage { anchors.fill: parent; folderId: "f" } }
    Component { id: library; LibraryPage { anchors.fill: parent } }

    function init() {
        Store.capabilities = { folders: true, playlists: "PLAYLIST_CAPABILITY_REORDER" }
        Store.playlists = [
            { id: "1", name: "Alpha", trackKeys: ["a"] },
            { id: "2", name: "Beta", trackKeys: ["b", "c"] },
            { id: "3", name: "Gamma", trackKeys: ["d"] },
            { id: "4", name: "Moon", trackKeys: ["e"] }
        ]
        Store.playlistFolders = [{ id: "f", name: "Stars", playlistIds: ["4", "1"] }]
        Store.playlistsLoaded = true
        Store.playlistsError = ""
        Nav.libraryTab = "playlists"
        Nav.libraryFilters = {}
        Nav.setLibrarySort("playlists", { field: "name", descending: false })
        UiPrefs.load([])
        Api.waiting = []
    }

    function test_folders() {
        const grid = createTemporaryObject(listing, test)
        compare(grid.rows.map(item => item.name), ["Stars", "Beta", "Gamma"])
        compare(grid.playlistCount, 2)
        compare(grid.rows[0].trackKeys, ["e", "a"])
        Nav.setLibrarySort("playlists", { field: "tracks", descending: false })
        compare(grid.rows.map(item => item.name), ["Stars", "Gamma", "Beta"])
        grid.search = "ALP"
        compare(grid.rows.map(item => item.name), ["Alpha"])
        grid.search = ""
        grid.folderId = "f"
        compare(grid.rows.map(item => item.name), ["Moon", "Alpha"])
        const page = createTemporaryObject(folder, test)
        verify(page)
        Store.playlistFolders = []
        compare(grid.rows.length, 0)
        Store.playlistsError = "Offline"
        verify(page.visible)
    }

    function test_duplicates() {
        Nav.addTracks(Store.playlists[1], ["b", "c"])
        compare(Store.notice, "playlist_already_holds")
        compare(Api.waiting.length, 0)
        Nav.addTracks(Store.playlists[1], ["b", "d"])
        const add = Api.waiting.pop()
        compare(add.request.keys, ["d"])
        add.done({})
        compare(Store.notice, "playlist_tracks_added")
    }

    function test_grid_data() {
        return [{ tag: "kopuz", look: "kopuz" }, { tag: "material", look: "material" }]
    }
    function test_grid(data) {
        Theme.forced = data.look
        const page = createTemporaryObject(library, test)
        const grid = page.view
        waitForRendering(grid)
        compare(page.total, 2)
        const first = grid.itemAtIndex(0).children[0]
        const last = grid.itemAtIndex(2).children[0]
        mouseClick(first, first.width / 2, first.width / 2, Qt.LeftButton, Qt.ControlModifier)
        compare(grid.selection.count, 1)
        verify(first.selected)
        mouseClick(last, last.width / 2, last.width / 2, Qt.LeftButton, Qt.ShiftModifier)
        compare(grid.selection.count, 3)
        mouseClick(first, first.width / 2, first.width / 2)
        compare(grid.selection.count, 2)
        let keys = []
        grid.selection.perform(items => keys = items.map(item => item.key))
        const fetch = Api.waiting.pop()
        compare(fetch.name, "GetTracksByKeys")
        compare(fetch.request.keys, ["b", "c", "d"])
        fetch.done({ items: [{ key: "d" }, { key: "b" }, { key: "c" }] })
        compare(keys, ["b", "c", "d"])
        grid.forceActiveFocus()
        keyClick(Qt.Key_G)
        compare(grid.currentIndex, 2)
        Store.queueContext = { playlist: { id: "3" } }
        verify(last.playing)
        Store.capabilities = {}
        compare(Nav.createMenu().length, 0)
        Nav.newPlaylist([])
        compare(Store.notice, "error_server_not_configured")
        Store.activeSource = { anonymous: true }
        compare(page.empty.title, "source_anon_playlists")
        Store.activeSource = { authenticated: true }
        compare(page.empty.title, "no_playlists_found")
    }
}
