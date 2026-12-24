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

    function test_drill_data() { return test_modes_data() }
    function test_drill(data) {
        Theme.forced = data.tag
        Store.capabilities = {rate:true, save:true, follow:true, removeFromHistory:true}
        Plugins.actions = [{ id:"boost", label:"Amplify", plugin:"Mixer", places:["ACTION_PLACE_TRACK"] }]
        const box = createTemporaryObject(palette, test)
        box.show("Winter")
        tryCompare(box, "opened", true)
        box.fetch()
        Api.waiting.pop().done({ shelves:[{items:[{
            kind:"CATALOG_ITEM_TRACK", title:"Winter", track:{key:"t",title:"Winter"},
            actions:{rateRef:"t", saveRef:"s", followRef:"f", historyToken:"h"}
        }]}] })
        box.current = box.picks.findIndex(row => row.key === "t:t")
        verify(box.current >= 0)
        keyClick(Qt.Key_Tab)
        compare(box.targetRow?.label, "Winter")
        verify(box.picks.some(row => row.label === "catalog_like"))
        verify(box.picks.some(row => row.label === "catalog_dislike"))
        verify(box.picks.some(row => row.label === "catalog_follow"))
        verify(box.picks.some(row => row.label === Api.t("catalog_remove_history")))
        box.query = "ampf"
        compare(box.picks.length, 1)
        compare(box.picks[0].detail, "Mixer")
        box.picks[0].run()
        compare(Api.waiting.pop().request.trackKeys, ["t"])
        keyClick(Qt.Key_Escape)
        verify(box.opened)
        compare(box.targetRow, null)
        keyClick(Qt.Key_Escape)
        tryVerify(() => !box.visible)
    }
    function test_ownedPlaylist() {
        Store.capabilities = {playlistDetails:true, playlists:"PLAYLIST_CAPABILITY_REORDER"}
        CatalogCache.clear()
        const box = createTemporaryObject(palette, test)
        box.show("Weekend")
        box.fetch()
        const playlist = {kind:"CATALOG_ITEM_PLAYLIST", title:"Weekend", id:"p"}
        Api.waiting.pop().done({ shelves:[{items:[playlist]}] })
        box.current = box.picks.findIndex(row => row.key === "catalog:p")
        box.drill()
        const call = Api.waiting.pop()
        compare(call.name, "GetCatalogDetail")
        call.done(Object.assign({}, playlist, {privacy:"PLAYLIST_PRIVACY_PRIVATE"}))
        verify(box.picks.some(row => row.label === "playlist_edit_details"))
        verify(box.picks.some(row => row.label === "delete_playlist" && row.danger))
        box.close()
    }

    function test_sourceReady() {
        Store.activeSource = null
        const box = createTemporaryObject(palette, test)
        box.show(":Summer")
        tryCompare(box, "opened", true)
        Store.activeSource = {id:"local"}
        verify(box.opened)
        box.drill()
        verify(!!box.targetRow)
        Store.activeSource = {id:"remote"}
        tryVerify(() => !box.visible)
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
    function test_selection_data() { return test_modes_data() }
    function test_selection(data) {
        Theme.forced = data.tag
        const box = createTemporaryObject(palette, test)
        box.show(">")
        tryCompare(box, "opened", true)
        const list = box.contentItem.children.find(item => item instanceof ListView)
        tryVerify(() => list.itemAtIndex(2)?.item)
        mouseMove(test, 2, 2)
        box.current = 0
        const shown = () => [1, 2].filter(at => list.itemAtIndex(at).item.selected)
        compare(shown(), [1])
        const second = list.itemAtIndex(2)
        mouseMove(second, 100, 20)
        mouseMove(second, 104, 22)
        compare(box.current, 1)
        compare(shown(), [2])
        box.close()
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
    function test_targets_data() { return test_modes_data() }
    function test_targets(data) {
        Theme.forced = data.tag
        Store.sources = [{id:"here", active:true}, {id:"local2", name:"Local", worksOffline:true},
            {id:"web", name:"Server"}]
        Store.network = {internetDown:true}
        const box = createTemporaryObject(palette, test)
        box.show("")
        tryCompare(box, "opened", true)
        compare(box.width, 620)
        for (const id of ["nav.library", "app.settings"]) {
            const cmd = Commands.get(id)
            const item = box.picks.find(row => row.key === "p:" + cmd.label)
            compare(item.hint, Commands.keyLabel(cmd.keys[0]))
        }
        box.query = ">" + Api.t("command_palette")
        verify(box.picks.some(item => item.key === "c:app.palette"))
        box.query = ">switch"
        const targets = () => box.picks.filter(item => item.key.startsWith("c:source.switch:"))
        compare(targets().length, 1)
        compare(targets()[0].key, "c:source.switch:local2")
        Store.network = {}
        compare(targets().length, 2)
        targets().find(row => row.key.endsWith(":web")).run()
        const call = Api.waiting.pop()
        compare(call.name, "SelectSource")
        compare(call.request.id, "web")
        Store.switchingTo = ""
        Store.sources = []
        box.close()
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
