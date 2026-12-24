import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Mini"
    when: windowShown
    visible: true
    width: 850
    height: 640
    Component { id: mini; MiniPlayer {} }
    Component { id: main; Main {} }
    SignalSpy { id: expanded; signalName: "expand" }
    function init() {
        Store.configView = { config: { reduceAnimations: true } }
        Store.track = { key: "t", title: "Test", artist: "Group", durationMs: 3700000 }
        UiPrefs.load([])
        Api.waiting = []
    }
    function test_mini_data() { return [{tag: "kopuz"}, {tag: "material"}] }
    function test_mini(data) {
        Theme.forced = data.tag
        const player = createTemporaryObject(mini, test)
        expanded.target = player
        expanded.clear()
        player.present(test.Window.window.screen)
        tryVerify(() => player.visible)
        compare(player.width, 380)
        compare(player.height, 148)
        compare(player.minimumHeight, player.maximumHeight)
        compare(player.minimumWidth, player.maximumWidth)
        const seek = findChild(player.controls, "miniSeek")
        verify(seek.remaining && seek.clocks)
        verify(seek.y + seek.height <= player.height)
        const restore = findChild(player.controls, "restorePlayer")
        verify(!restore.opacity || restore.containsMouse)
        const shuffle = findChild(player.controls, "miniShuffle")
        shuffle.clicked()
        verify(Api.waiting.some(call => call.name === "SetMode" && call.request.shuffle === Store.shuffle))
        player.requestActivate()
        tryVerify(() => player.active)
        Daemon.connected = true
        Api.waiting = []
        keyClick(Qt.Key_Right, Qt.ControlModifier)
        verify(Api.waiting.some(call => call.name === "Next"))
        keyClick(Qt.Key_Escape)
        tryCompare(expanded, "count", 1)
        restore.clicked()
        compare(expanded.count, 2)
        player.close()
        compare(expanded.count, 3)
        player.hide()
    }
    function test_fallback() {
        const window = createTemporaryObject(main, test)
        const fallback = findChild(window.contentItem, "miniFallback")
        const size = Qt.size(window.width, window.height)
        fallback.shrink()
        tryCompare(window, "width", 380)
        tryCompare(window, "height", 148)
        fallback.restore()
        tryCompare(window, "width", size.width)
        tryCompare(window, "height", size.height)
        verify(!fallback.active)
        window.hide()
    }
}
