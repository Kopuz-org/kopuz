import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Playhead"
    when: windowShown
    Component { id: component; Playhead {} }
    property var head
    property real furthest: 0
    Connections {
        target: test.head
        function onMsChanged() { test.furthest = Math.max(test.furthest, test.head.ms) }
    }

    function init() {
        Store.track = { key: "t", title: "Song", durationMs: 240000 }
        Store.playing = true
        Store.opening = false
        Store.speed = 1
        Store.clockSet = true
        Store.clockOffset = 0
        Api.waiting = []
        Store.handle({ position: { positionMs: 1000, atMs: Date.now() - 59000, playing: true } })
        head = createTemporaryObject(component, test)
        fuzzyCompare(head.ms, 60000, 200)
        furthest = 0
    }
    function cleanup() { Store.playing = false }

    function test_update_does_not_jump_ahead_data() {
        return [
            { tag: "event", at: 60000, run: () => Store.handle({ position: { positionMs: 60000, atMs: Date.now(), playing: true } }) },
            { tag: "state", at: 60000, run: () => Store.show({ nowMs: Date.now(), phase: "PHASE_PLAYING", row: Store.track,
                position: { ms: 60000, atMs: Date.now(), playing: true } }) },
            { tag: "seek", at: 90000, run: () => Store.seek(90000) },
            { tag: "speed", at: 60000, run: () => Store.setSpeed(1) }
        ]
    }
    function test_update_does_not_jump_ahead(data) {
        data.run()
        verify(furthest < data.at + 500, "went to " + furthest)
        fuzzyCompare(Store.positionMs(), data.at, 500)
    }
}
