import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Lyrics"
    width: 440
    height: 420
    visible: true
    when: windowShown
    Component { id: panel; LyricsView { anchors.fill: parent } }
    Component { id: single; LyricLine { width: 400; size: 28; now: 0; distance: 0; accent: "white"; paired: false } }
    function init() {
        Store.configView = { config: { reduceAnimations: true } }
        Store.track = { key: "song", durationMs: 200000 }
        Store.anchorMs = 0
        Store.playing = false
        Daemon.connected = true
        Api.waiting = []
    }
    function cleanup() {
        Theme.forced = ""
        Store.track = null
        Daemon.connected = false
        wait(1)
    }
    function calls() { return Api.waiting.filter(item => item.name === "GetLyrics") }
    function test_timing() {
        const rows = LyricTimeline.prepare([
            { startMs: 5000, text: "First" },
            { startMs: 5500, text: "Harmony", background: true, endMs: 7200 },
            { startMs: 6400, text: " " },
            { startMs: 12500, text: "Second", oppositeTurn: true }
        ])
        compare(rows.length, 5)
        verify(rows[0].interlude)
        compare(rows[3].startMs, 7200)
        compare(rows[1].endMs, 6400)
        compare(rows[1].until, 7200)
        compare(LyricTimeline.current(rows, 5800), 1)
        compare(LyricTimeline.current(rows, 7300), 3)
        compare(LyricTimeline.current(rows, 12500), 4)
        verify(!LyricTimeline.prepare([{ text: "Harmony", background: true }])[0].background)
        const line = LyricTimeline.prepare([{ chunks: [{ text: "Hey ", startMs: 0 }, { text: "you", startMs: 600 }] }])[0]
        compare(line.text, "Hey you")
        compare(LyricTimeline.cursor(line, 300), 2)
        compare(LyricTimeline.cursor(line, 775), 5.5)
        compare(LyricTimeline.cursor(line, 2000), 7)
    }
    function test_highlight_centered_data() { return [{tag: "lead", background: false}, {tag: "backing", background: true}] }
    function test_highlight_centered(data) {
        const line = { startMs: 0, until: 1000, text: "Line", chunks: [], background: data.background }
        const row = createTemporaryObject(single, test, { line })
        const words = findChild(row, "lyricText")
        const above = words.mapToItem(row, 0, 0).y
        verify(above > 0)
        fuzzyCompare(above, row.height - above - words.height, 1)
    }
    function test_missing() {
        Store.track = { key: "instrumental" }
        const view = createTemporaryObject(panel, test)
        tryVerify(() => calls().length === 1)
        calls()[0].fail({ code: 5, message: "no lyrics found" })
        compare(LyricTimeline.failure, "")
        verify(!LyricTimeline.loading)
        verify(!view.lines.length)
    }
    function test_reconnect() {
        Store.track = { kind: "TRACK_KIND_RADIO", key: "station" }
        const view = createTemporaryObject(panel, test)
        wait(2)
        compare(calls().length, 0)
        Store.track = { key: "abc" }
        tryVerify(() => calls().length === 1)
        compare(calls()[0].request.key, "abc")
        Daemon.connected = false
        Daemon.connected = true
        tryVerify(() => calls().length === 2)
        calls()[0].done({ plain: "Stale" })
        compare(LyricTimeline.plain.length, 0)
        calls()[1].fail({ message: "Failed" })
        compare(LyricTimeline.failure, "Failed")
        LyricTimeline.load(true)
        calls()[2].done({ plain: "One\nTwo", plainRomanized: ["", "Reading"] })
        compare(LyricTimeline.plain[1].romanized, "Reading")
        Store.setConfig("romanizeLyrics", true)
        wait(5)
        compare(calls().length, 3)
        Api.waiting.find(item => item.name === "EditConfig").done({ view: { config: { romanizeLyrics: true } } })
        tryVerify(() => calls().length === 4)
    }
    function test_edges_data() { return [{tag: "synced"}, {tag: "plain"}] }
    function test_edges(data) {
        const view = createTemporaryObject(panel, test)
        tryVerify(() => calls().length === 1)
        Theme.forced = "material"
        const rows = Array.from({length: 50}, (_, i) => ({ startMs: 3000 * i, text: "MMMMMMMM" }))
        calls()[0].done(data.tag === "synced" ? { synced: rows } : { plain: rows.map(row => row.text).join("\n") })
        const list = findChild(view, "lyricList")
        tryCompare(list, "count", rows.length)
        waitForRendering(list)
        view.browse()
        list.positionViewAtIndex(20, ListView.Center)
        const row = list.itemAtIndex(20)
        const words = findChild(row, "lyricText")
        tryVerify(() => words.height > 0)
        const middle = words.mapToItem(list.contentItem, 0, words.height / 2).y
        function contrast(y) {
            waitForRendering(list, 100)
            const frame = grabImage(view)
            const scan = Math.floor(y * frame.height / view.height)
            let peak = 1
            for (let x = frame.width / 4; x < frame.width * 0.75; ++x)
                peak = Math.max(peak, Theme.contrast(frame.pixel(Math.floor(x), scan), Theme.surface))
            return peak
        }
        list.contentY = middle - 60
        verify(contrast(60) > 2)
        for (const inset of [1, 8]) {
            list.contentY = middle - inset
            verify(contrast(inset) < 1.05)
            list.contentY = middle - list.height + inset
            verify(contrast(list.height - inset) < 1.05)
        }
        list.positionViewAtEnd()
        tryVerify(() => list.itemAtIndex(49)?.visible)
    }

    function test_panel_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_panel(data) {
        Theme.forced = data.tag
        const view = createTemporaryObject(panel, test)
        tryVerify(() => calls().length === 1)
        const lines = Array.from({length: 50}, (_, i) => ({ startMs: i * 3000, text: "A line " + i, oppositeTurn: i === 1 }))
        lines[10].chunks = [{ text: "Sing ", startMs: 30000 }, { text: "together", startMs: 31000 }]
        calls()[0].done({ synced: lines })
        Store.anchorMs = 30500
        const list = findChild(view, "lyricList")
        tryCompare(view, "active", 10)
        tryVerify(() => !!list.itemAtIndex(10))
        tryVerify(() => Math.abs(list.itemAtIndex(10).y - list.contentY - list.height * 0.42) < 3)
        verify(Theme.contrast(view.accent, Theme.surface) >= 4.5)
        mouseWheel(list, 100, 150, 0, -120)
        tryCompare(view, "following", false)
        const button = findChild(view, "syncLyrics")
        verify(button.visible)
        mouseClick(button)
        tryCompare(view, "following", true)
        list.itemAtIndex(10).selected()
        compare(Api.waiting.filter(item => item.name === "Seek").pop().request.positionMs, 30000)
        verify(LyricTimeline.paired)
    }
}
