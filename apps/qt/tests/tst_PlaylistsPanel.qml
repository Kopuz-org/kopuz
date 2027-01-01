import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "PlaylistsPanel"
    width: 650
    height: 620
    visible: true
    when: windowShown
    Component { id: panel; PlaylistsPanel { height: test.height } }

    function init() {
        UiPrefs.load([])
        Store.playlists = [{ id: "p", name: "Summer mix", trackKeys: ["s"] },
            { id: "q", name: "Filed" }, { id: "r", name: "Winter mix" }]
        Store.playlistFolders = [{ id: "f", name: "Seasons", playlistIds: ["q"] }]
        Store.pins = [{ kind: "artist", id: "a", title: "An artist" }, { kind: "playlist", id: "q", title: "Filed" }]
        Nav.trail = []
        Api.waiting = []
    }

    function test_resize() {
        compare(UiPrefs.panelSize(200, 149), 72)
        compare(UiPrefs.panelSize(72, 179), 72)
        compare(UiPrefs.panelSize(72, 181), 181)
        compare(UiPrefs.panelSize(200, 505), 420)
        const view = createTemporaryObject(panel, test)
        waitForRendering(view)
        const grip = findChild(view, "panelGrip")
        mouseDrag(grip, 2, 60, -125, 0, Qt.LeftButton)
        tryVerify(() => view.collapsed)
        verify(!findChild(view, "panelClose"))
        UiPrefs.load(Api.waiting.pop().request.entries)
        compare(view.width, 72)
        mouseDrag(grip, 2, 60, 170, 0, Qt.LeftButton)
        tryVerify(() => !view.collapsed)
        findChild(view, "panelList").forceActiveFocus()
        keyClick(Qt.Key_Escape)
        verify(!UiPrefs.values.panel)
    }

    function test_alwaysVisible() {
        UiPrefs.set("panelAlwaysVisible", true)
        const view = createTemporaryObject(panel, test)
        findChild(view, "panelList").forceActiveFocus()
        keyClick(Qt.Key_Escape)
        verify(UiPrefs.values.panel)
        verify(!findChild(view, "libraryToggle"))
    }

    function test_keyboard() {
        const view = createTemporaryObject(panel, test)
        const list = findChild(view, "panelList")
        waitForRendering(view)
        compare(list.count, 5)
        list.forceActiveFocus()
        keyClick(Qt.Key_Down, Qt.AltModifier)
        compare(Store.pins[0].id, "q")
        compare(list.currentIndex, 1)
        keyClick(Qt.Key_Down, Qt.AltModifier)
        compare(list.currentIndex, 1)
        keyClick(Qt.Key_Down)
        keyClick(Qt.Key_Return)
        compare(Nav.trail[0].page, "PlaylistFolderPage")
        verify(view.selected(view.rows[2]))
        keyClick(Qt.Key_Down, Qt.AltModifier)
        compare(list.currentIndex, 3)
        compare(UiPrefs.values.panelOrder, ["playlist:p", "folder:f", "playlist:r"])
        UiPrefs.load(Api.waiting.pop().request.entries)
        compare(view.rows[2].playlist.id, "p")
        verify(findChild(view, "panelOrderMenu").visible)
        Commands.run("panel.reset_order")
        verify(!findChild(view, "panelOrderMenu").visible)
        compare(view.rows[2].folder.id, "f")
        Store.noticeAction.run()
        compare(view.rows[2].playlist.id, "p")
    }

    function test_drag_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_drag(data) {
        Theme.forced = data.tag
        const view = createTemporaryObject(panel, test)
        waitForRendering(view)
        function drag(from, to) {
            const row = findChild(view, "panelRow." + from)
            const target = findChild(view, "panelRow." + to)
            const end = target.mapToItem(row, 100, target.height * 0.8)
            mouseDrag(row, 100, 10, 0, end.y - 10, Qt.LeftButton)
        }
        drag(0, 1)
        tryCompare(Store.pins[0], "id", "q")
        waitForRendering(view)
        drag(2, 4)
        compare(UiPrefs.values.panelOrder, ["playlist:p", "playlist:r", "folder:f"])
        compare(Nav.trail, [])
    }

    function test_lazy_covers() {
        const view = createTemporaryObject(panel, test)
        waitForRendering(view)
        compare(Api.waiting.length, 0)
        UiPrefs.set("playlistCovers", true)
        const call = Api.waiting.find(item => item.name === "GetArtist")
        verify(!!call)
        call.done({ info: { artwork: { version: 1 } } })
        compare(view.artwork.get("artist:a").version, 1)
        UiPrefs.set("pins", false)
        compare(view.rows.length, 3)
        UiPrefs.set("playlists", false)
        compare(view.rows.length, 0)
    }

    function test_collapsed_art_and_cache_clear() {
        Store.activeSource = { id: "s1" }
        UiPrefs.set("playlistCovers", false)
        const view = createTemporaryObject(panel, test)
        waitForRendering(view)
        compare(Api.waiting.filter(item => item.name === "GetArtist").length, 0)

        view.compactRail = true
        verify(view.collapsed)
        const first = Api.waiting.filter(item => item.name === "GetArtist").pop()
        verify(!!first)
        first.done({ info: { artwork: { version: 3 } } })
        compare(view.artwork.get("artist:a").version, 3)

        Api.waiting = []
        Store.bump(["TABLE_ARTISTS"])
        const afterArtists = Api.waiting.filter(item => item.name === "GetArtist").pop()
        verify(!!afterArtists)
        afterArtists.done({ info: { artwork: { version: 4 } } })
        compare(view.artwork.get("artist:a").version, 4)

        Api.waiting = []
        Store.bump(["TABLE_ALBUMS"])
        const afterAlbums = Api.waiting.filter(item => item.name === "GetArtist").pop()
        verify(!!afterAlbums)
        afterAlbums.done({ info: { artwork: { version: 5 } } })
        compare(view.artwork.get("artist:a").version, 5)

        Api.waiting = []
        Store.activeSource = { id: "s2" }
        const afterSwitch = Api.waiting.filter(item => item.name === "GetArtist").pop()
        verify(!!afterSwitch)
        compare(view.artwork.get("artist:a"), null)
    }

    function test_pins_scoped_per_source() {
        Store.pins = []
        Store.activeSource = { id: "local" }
        Store.togglePin({ kind: "artist", id: "1", title: "Local Artist" })
        Store.togglePin({ kind: "album", id: "a1", title: "Local Album" })
        Store.activeSource = { id: "jellyfin" }
        Store.togglePin({ kind: "artist", id: "1", title: "Jellyfin Artist" })
        Store.togglePin({ kind: "album", id: "j1", title: "Jellyfin Album" })
        // Legacy pin without sourceId stays visible across all sources.
        Store.pins = Store.pins.concat([{ kind: "album", id: "legacy", title: "Legacy Album" }])

        compare(Store.visiblePins.map(p => p.title), ["Jellyfin Artist", "Jellyfin Album", "Legacy Album"])
        verify(Store.isPinned("artist", "1"))
        verify(!Store.isPinned("album", "a1"))

        Store.movePin(0, 1)
        compare(Store.visiblePins.map(p => p.title), ["Jellyfin Album", "Jellyfin Artist", "Legacy Album"])

        Store.activeSource = { id: "local" }
        compare(Store.visiblePins.map(p => p.title), ["Local Artist", "Local Album", "Legacy Album"])
        verify(Store.isPinned("artist", "1"))
        verify(!Store.isPinned("album", "j1"))

        Store.togglePin({ kind: "artist", id: "1", title: "Local Artist" })
        verify(!Store.isPinned("artist", "1"))
        Store.activeSource = { id: "jellyfin" }
        verify(Store.isPinned("artist", "1"))
    }
}
