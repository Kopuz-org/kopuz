import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "QueueEdits"
    width: 940
    height: 700
    visible: true
    when: windowShown
    readonly property var songs: [
        { key: "a", title: "First", durationMs: 1200 },
        { key: "b", title: "Second", durationMs: 800 },
        { key: "c", title: "Third", durationMs: 900 }
    ]
    Component { id: queue; QueuePane { x: 540; width: 400; height: test.height } }
    Component { id: rows; TrackColumn { width: 510; tracks: test.songs } }
    function init() {
        UiPrefs.load([])
        Store.queueIndex = 1
        Store.queueContext = { genre: { name: "Jazz" } }
        QueueState.pending = []
        QueueState.tracks = []
        QueueState.debounce.stop()
        Api.waiting = []
    }
    function last(name = "EditQueue") {
        return Api.waiting.filter(item => item.name === name).pop()
    }
    function answer(items) {
        last("GetQueue").done({ items: items.map((track, index) => ({ index, track })), total: items.length })
    }
    function filled() {
        const pane = createTemporaryObject(queue, test)
        answer(songs)
        waitForRendering(pane)
        return pane
    }
    Component {
        id: dock
        SidePane { kind: "panels"; width: 400; height: 660; available: 1300; otherWidth: 0 }
    }
    function test_tabs_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_tabs(data) {
        Theme.forced = data.tag
        Store.track = songs[0]
        Plugins.panels = ["A", "B"].map(id => ({ id, plugin: "plugin", title: id, places: ["PANEL_PLACE_NOW_PLAYING"] }))
        Nav.openDock("panels")
        const panel = createTemporaryObject(dock, test)
        const tabs = findChild(panel, "dockTabs")
        compare(tabs.options.length, 4)
        compare(findChild(tabs, "dockSegments").visible, Theme.material)
        compare(!!findChild(tabs, "dockChip.queue"), !Theme.material)
        const first = last("RenderPluginPanel")
        compare(first.request.id, "A")
        tabs.chosen(tabs.options[3].value)
        const second = last("RenderPluginPanel")
        compare(second.request.id, "B")
        second.done({ blocks: [] })
        first.done({ blocks: [{ text: "Stale" }] })
        Store.track = songs[1]
        compare(last("RenderPluginPanel").request.trackKey, "b")
        compare(last("RenderPluginPanel").request.id, "B")
        tabs.forceActiveFocus()
        keyClick(Qt.Key_Escape)
        compare(Nav.pane, "")
        Nav.openDock()
        compare(Nav.pane, "panels")
        Nav.pane = ""
        Theme.forced = ""
        Plugins.panels = []
        Store.track = null
    }

    function test_move() {
        const pane = filled()
        compare(QueueState.duration, 2900)
        compare(QueueState.origin.label, "Jazz")
        QueueState.move(0, 2)
        compare(QueueState.current, 0)
        compare(pane.entries.map(row => row.key), ["b", "c", "a"])
        QueueState.move(0, 1)
        compare(QueueState.current, 1)
        compare(last().request.move, { from: 0, to: 2 })
        last().done({})
        compare(last().request.move, { from: 0, to: 1 })
        last().fail({ message: "Refused" })
        compare(Store.notice, "Refused")
        verify(QueueState.loading)
        answer(songs)
        compare(pane.entries, songs)
    }
    function test_undo() {
        const pane = filled()
        QueueState.remove(0)
        compare(QueueState.current, 0)
        compare(pane.total, 2)
        last().done({})
        Store.noticeAction.run()
        compare(last().request.insert, { index: 0, keys: ["a"] })
        last().done({})
        compare(QueueState.current, 1)
        compare(pane.entries, songs)
        QueueState.clear()
        compare(pane.total, 2)
        last().done({})
        Store.noticeAction.run()
        compare(last().request.replaceUpcoming, { keys: ["c"] })
        last().done({})
        compare(pane.entries, songs)
    }
    function test_keyboard_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_keyboard(data) {
        Theme.forced = data.tag
        const pane = filled()
        const list = findChild(pane, "queueList")
        list.forceActiveFocus()
        list.currentIndex = 0
        keyClick(Qt.Key_Down)
        compare(list.currentIndex, 1)
        keyClick(Qt.Key_Down, Qt.AltModifier)
        compare(list.currentIndex, 2)
        compare(last().request.move, { from: 1, to: 2 })
        last().done({})
        keyClick(Qt.Key_Return)
        compare(last().request.jump.index, 2)
        last().done({})
        const before = Api.waiting.length
        keyClick(Qt.Key_Backspace)
        compare(Api.waiting.length, before)
        keyClick(Qt.Key_Up)
        keyClick(Qt.Key_Backspace)
        compare(last().request.remove.index, 1)
        last().done({})
        compare(pane.total, 2)
    }
    function test_keeps_place() {
        const pane = createTemporaryObject(queue, test)
        answer(Array.from({ length: 80 }, (_, at) => ({ key: "k" + at, title: "Song " + at, durationMs: 1000 })))
        waitForRendering(pane)
        const list = findChild(pane, "queueList")
        pane.following = false
        list.currentIndex = 30
        list.contentY = 1500
        QueueState.remove(31)
        compare(list.contentY, 1500)
        compare(list.currentIndex, 30)
        compare(pane.total, 79)
        QueueState.remove(4)
        compare(list.currentIndex, 29, "the same song stays picked")
    }
    function test_reorder() {
        const pane = filled()
        const list = findChild(pane, "queueList")
        const first = list.itemAtIndex(0)
        const dest = list.itemAtIndex(2)
        const end = dest.mapToItem(first, dest.width / 2, dest.height * 0.8)
        mouseDrag(first, 150, 25, end.x - 150, end.y - 25, Qt.LeftButton)
        tryVerify(() => !!last(), 800)
        compare(last().request.move, { from: 0, to: 2 })
        last().done({})
    }

    function test_playlist_drag() {
        const source = createTemporaryObject(rows, test)
        let result = null
        source.reorder = (from, to) => result = [from, to]
        waitForRendering(source)
        mouseDrag(source, 150, 25, 0, source.height - 30, Qt.LeftButton)
        compare(result, [0, 2])
        source.reorder = null
        result = null
        mouseDrag(source, 150, 25, 0, source.height - 30, Qt.LeftButton)
        compare(result, null)
    }

    Component {
        id: destination
        Item {
            x: 550
            width: 300
            height: 100
            PlaylistDrop { playlist: ({ id: "p", name: "Mix", trackKeys: [] }) }
        }
    }
    function test_playlist_drop() {
        const source = createTemporaryObject(rows, test)
        const dest = createTemporaryObject(destination, test)
        Store.capabilities = { playlists: "PLAYLIST_CAPABILITY_NONE" }
        waitForRendering(dest)
        mouseDrag(source, 150, 25, 490, 0, Qt.LeftButton)
        verify(!last("AddPlaylistTracks"))
        Store.capabilities = { playlists: "PLAYLIST_CAPABILITY_REORDER" }
        mouseDrag(source, 150, 25, 490, 0, Qt.LeftButton)
        tryVerify(() => !!last("AddPlaylistTracks"))
        compare(last("AddPlaylistTracks").request, { id: "p", keys: ["a"] })
    }

    function test_empty_drop() {
        Store.queueIndex = -1
        const pane = createTemporaryObject(queue, test)
        answer([])
        const source = createTemporaryObject(rows, test)
        waitForRendering(source)
        mouseDrag(source, 150, 25, 600, 300, Qt.LeftButton)
        tryVerify(() => !!last(), 800)
        compare(last().request.insert, { index: 0, keys: ["a"] })
        last().done({})
    }

    function test_drag_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_drag(data) {
        Theme.forced = data.tag
        const pane = filled()
        const source = createTemporaryObject(rows, test)
        waitForRendering(source)
        source.selection.click(0, Qt.ControlModifier)
        source.selection.click(1, Qt.ControlModifier)
        const list = findChild(pane, "queueList")
        const dest = list.itemAtIndex(1)
        verify(dest)
        const at = dest.mapToItem(source, dest.width / 2, dest.height * 0.8)
        mouseDrag(source, 150, 25, at.x - 150, at.y - 25, Qt.LeftButton)
        tryVerify(() => !!last(), 800)
        compare(last().request.insert, { index: 2, keys: ["a", "b"] })
        last().done({})
        compare(pane.entries.map(item => item.key), ["a", "b", "a", "b", "c"])
    }

    function test_autoplay_and_summary() {
        Store.configView = { config: { autoplayRadio: false } }
        Store.queueIndex = -1
        const pane = filled()
        const summary = findChild(pane, "queueSummary")
        verify(!!summary && summary.disabled)
        verify(!summary.text.startsWith("0/"))
        Store.queueIndex = 1
        QueueState.current = 1
        verify(!summary.disabled)
        verify(summary.text.startsWith("2/3"))
        const autoplay = findChild(pane, "queueAutoplay")
        verify(!!autoplay && !autoplay.selected && autoplay.enabled)
        autoplay.clicked()
        const edit = last("EditConfig")
        compare(edit.request.edits, [{ autoplayRadio: true }])
        verify(autoplay.selected)
        edit.done({ view: { config: { autoplayRadio: true } }, outcomes: [{ applied: {} }] })
        Store.configView = { config: { autoplayRadio: true }, locks: [{ key: "SETTING_KEY_AUTOPLAY_RADIO", envVar: "KOPUZ_CONFIG_AUTOPLAY_RADIO" }] }
        verify(!autoplay.enabled)
    }
}
