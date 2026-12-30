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
        Daemon.connected = false
        Daemon.connected = true
        Store.clockSet = false
        Store.show(state("t", 7, { ms: 1000, atMs: Date.now() - 59000, playing: true }))
        Api.waiting = []
        head = createTemporaryObject(component, test)
        fuzzyCompare(head.ms, 60000, 200)
        furthest = 0
    }
    function cleanup() {
        Daemon.connected = false
        Store.show({})
    }
    function state(key, token, position) {
        return { nowMs: Date.now(), phase: "PHASE_PLAYING", intent: { committed: { token } },
            row: { key, title: key, durationMs: 240000 }, position }
    }
    function test_late_position_of_the_last_song_is_ignored() {
        Store.show(state("next", 8, { ms: 0, atMs: Date.now(), playing: true }))
        Store.handle({ position: { token: 7, positionMs: 180000, atMs: Date.now(), playing: false } })
        verify(head.ms < 1000, "stuck at " + head.ms)
        verify(Store.anchorPlaying)
        const reads = Api.waiting.filter(item => item.name === "GetPlayerState")
        compare(reads.length, 1)
        reads[0].done(state("next", 8, { ms: 300, atMs: Date.now(), playing: true }))
        Store.handle({ position: { token: 8, positionMs: 90000, atMs: Date.now(), playing: true } })
        fuzzyCompare(head.ms, 90000, 200)
    }
    function test_late_reply_does_not_bring_the_last_song_back() {
        const next = Object.assign(state("next", 8, { ms: 0, atMs: Date.now(), playing: true }), { rev: 5 })
        const old = state("t", 7, { ms: 180000, atMs: Date.now(), playing: false })
        Store.show(next)
        Store.show(Object.assign({}, old, { rev: 4, nowMs: next.nowMs + 50 }))
        Store.show(Object.assign({}, old, { rev: 5, nowMs: next.nowMs - 50 }))
        compare(Store.track.key, "next")
        verify(head.ms < 1000, "stuck at " + head.ms)
        Store.show(Object.assign({}, old, { rev: 6, nowMs: next.nowMs - 1 }))
        compare(Store.track.key, "t")
    }
    function test_outgoing_song_keeps_its_position_while_fading() {
        const fading = state("t", 8, { ms: 60000, atMs: Date.now(), playing: true })
        fading.fading = { fromToken: 7, row: fading.row }
        Store.show(fading)
        Store.handle({ position: { token: 7, positionMs: 100000, atMs: Date.now(), playing: true } })
        fuzzyCompare(head.ms, 100000, 200)
    }

    function test_update_does_not_jump_ahead_data() {
        return [
            { tag: "event", at: 60000, run: () => Store.handle({ position: { token: 7, positionMs: 60000, atMs: Date.now(), playing: true } }) },
            { tag: "state", at: 60000, run: () => Store.show(state("t", 7, { ms: 60000, atMs: Date.now(), playing: true })) },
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
