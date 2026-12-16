import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "QuickSearch"
    width: 1080
    height: 740
    visible: true
    when: windowShown
    Component { id: palette; Palette {} }
    Component { id: stage; StageWindow { hostScreen: test.Window.window.screen } }
    function init() {
        UiPrefs.load([])
        Store.playlists = [{ id: "p", name: "Summer mix" }]
        Store.playlistFolders = [{ id: "f", name: "Summers" }]
        Store.track = null
        Store.capabilities = {}
        Api.waiting = []
        Plugins.actions = []
    }
    function test_compact_data() { return test_modes_data() }
    function test_compact(data) {
        Theme.forced = data.tag
        const box = createTemporaryObject(palette, test, { height: 410 })
        box.show(">")
        tryCompare(box, "opened", true)
        const list = box.contentItem.children.find(item => item instanceof ListView)
        const footer = box.contentItem.children[box.contentItem.children.length - 1]
        tryVerify(() => list.contentHeight > list.height)
        verify(footer.y + footer.height <= box.contentItem.height)
        list.positionViewAtEnd()
        tryCompare(list, "atYEnd", true)
        verify(list.y + list.height <= footer.y)
        box.close()
    }

    function test_fuzzy() {
        const box = createTemporaryObject(palette, test)
        verify(box.score("Summer mix", "smx") !== null)
        compare(box.score("Mix", "xm"), null)
        verify(box.score("mix", "mix") > box.score("Mixture", "mix"))
        verify(box.score("My Mix", "mix") > box.score("Remix", "mix"))
        verify(box.score("My Mix", "mm") > box.score("My-music-mix", "mm"))
        verify(box.score("a very long query", "aq") !== null)
    }
    function test_modes_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_modes(data) {
        Theme.forced = data.tag
        const box = createTemporaryObject(palette, test)
        box.show("  : sm")
        compare(box.mode, "playlists")
        compare(box.needle, "sm")
        compare(box.picks.length, 2)
        box.query = "@art"
        box.fetch()
        const artists = Api.waiting.pop()
        compare(artists.name, "GetArtists")
        box.query = "#album"
        box.fetch()
        const albums = Api.waiting.pop()
        compare(albums.name, "GetAlbums")
        artists.done({ artists: [{ name: "Artist", key: "a" }] })
        albums.done({ albums: [{ id: "b", title: "Album" }] })
        compare(box.picks.length, 1)
        compare(box.picks[0].key, "a:b")
        Plugins.actions = [{ id: "one", label: "Amplify", plugin: "Mixer", places: ["ACTION_PLACE_PALETTE"] }]
        box.query = ">ampf"
        compare(box.mode, "commands")
        verify(box.picks.some(item => item.key === "plugin:Mixer:one"))
        box.query = ""
        UiPrefs.set("recentActions", ["q:Band"])
        box.activate(box.picks.find(row => row.refill))
        compare(box.query, "Band")
        verify(box.visible)
    }
    function test_response_order() {
        const box = createTemporaryObject(palette, test)
        box.show("old")
        box.fetch()
        const old = Api.waiting.pop()
        box.query = "next"
        box.fetch()
        const call = Api.waiting.pop()
        old.done({ tracks: [{ key: "old" }] })
        verify(!box.picks.some(item => item.key === "t:old"))
        call.fail({})
        box.activate(box.picks.find(item => item.retry))
        const retry = Api.waiting.pop()
        compare(retry.name, "Search")
        const tracks = Array.from({ length: 10 }, (_, i) => ({ title: "Next " + i, key: String(i) }))
        retry.done({ tracks })
        compare(box.picks.filter(item => item.key.startsWith("t:")).length, 8)
        box.move(1)
        const key = box.picks[box.current].key
        Api.waiting.pop().done({ suggestions: [{ text: "Next music" }] })
        compare(box.picks[box.current].key, key)
        box.picks.find(item => item.key === "t:2").run()
        compare(Api.waiting.pop().request.startIndex, 2)
        Store.capabilities = { searchRadio: true }
        box.picks.find(item => item.key === "t:3").run()
        compare(Api.waiting.pop().request.context.trackRadio.key, "3")
        box.query = "new"
        verify(box.rows.some(row => row.inert))
        verify(!box.picks.some(item => item.key.startsWith("t:")))
    }
    function test_pins() {
        Store.pins = []
        Nav.folderMenu(Store.playlistFolders[0])[0].action()
        verify(Store.isPinned("folder", "f"))
        verify(!Commands.applies(Commands.get("panel.reset_order")))
        UiPrefs.set("panelOrder", ["playlist:p", "folder:f"])
        Commands.run("panel.reset_order")
        compare(UiPrefs.values.panelOrder.length, 0)
        verify(Store.isPinned("folder", "f"))
        Store.noticeAction.run()
        compare(UiPrefs.values.panelOrder[0], "playlist:p")
        verify(Store.isPinned("folder", "f"))
        Store.openPin(Store.pins[0])
        compare(Nav.trail.pop().page, "PlaylistFolderPage")
    }
    function test_other_display() {
        const available = Application.screens.length > 1
        compare(Commands.applies(Commands.get("view.player_on_other_display")), available)
        if (!available)
            return
        const other = createTemporaryObject(stage, test)
        other.toggle()
        tryCompare(other, "visibility", Window.FullScreen)
        verify(other.screen !== other.hostScreen)
        other.toggle()
        tryCompare(other, "visible", false)
    }
}
