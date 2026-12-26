import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "PlayerControls"
    width: 1300
    height: 720
    visible: true
    when: windowShown
    Component { id: bar; PlayerBar { anchors.bottom: parent.bottom; width: 1200 } }
    Component { id: seek; SeekRow { width: 520; y: 120 } }
    Component { id: volume; VolumeControl { x: 30; y: 40 } }
    readonly property var song: ({ key: "t", title: "Test", albumId: "a", album: "Album",
        artist: "Band", credits: [{ key: "b", name: "Band" }], durationMs: 3700000, seekable: true })
    function init() {
        Store.configView = { config: { reduceAnimations: true, volumeScrollStep: 0.05 } }
        Store.show({ row: song, phase: "PHASE_PAUSED", intent: { committed: { token: 42 } }, position: { ms: 10000 }, volume: 0.6 })
        UiPrefs.load([])
        Api.waiting = []
    }
    function last(method) { return Api.waiting.filter(call => call.name === method).pop() }
    function test_overflow() {
        Store.capabilities = {dontRecommend:true}
        const player = createTemporaryObject(bar, test)
        const entries = player.menu().filter(item => !["lyrics", "up_next"].includes(item.label))
        compare(entries.slice(0, 3).map(item => item.label), ["dont_recommend", "share", "mini_player"])
        verify(!entries.some(item => item.icon === "timer"))
        Store.speed = 1
        compare(Nav.playbackMenu(false)[0].label, "playback_speed")
        Store.speed = 1.5
        verify(Nav.playbackMenu(false)[0].label.includes("1.5"))
        UiPrefs.load([{key:"ui.queueWidth", value:"100"}, {key:"ui.lyricsWidth", value:"700"}])
        compare(UiPrefs.values.queueWidth, 280)
        compare(UiPrefs.values.lyricsWidth, 600)
    }
    function test_optimistic() {
        Store.toggle()
        verify(Store.playing)
        last("Toggle").fail({ message: "Refused" })
        verify(!Store.playing)
        compare(Store.notice, "Refused")
        verify(!!last("GetPlayerState"))
        Store.toggle()
        const previous = last("Toggle")
        Store.toggle()
        previous.fail({ message: "late" })
        verify(!Store.playing)
        verify(Store.playingAlbum("a") && Store.playingArtist("b"))
        verify(!Store.playingArtist("Band"))
    }
    function test_layout_data() {
        const cases = []
        for (const style of ["kopuz", "material"])
            for (const size of ["small", "normal", "large"])
                cases.push({ tag: style + size, style, size })
        return cases
    }
    function test_layout(data) {
        Theme.forced = data.style
        UiPrefs.set("playerSize", data.size)
        Store.queueContext = { genre: { name: "Folk" } }
        const player = createTemporaryObject(bar, test)
        const info = findChild(player, "playerInfo")
        compare(info.sourceLink.name, "Folk")
        const center = findChild(player, "playerCenter")
        const end = findChild(player, "playerUtilities")
        for (const width of [1280, 980, 820, 760]) {
            player.width = width
            waitForRendering(player)
            compare(player.stacked, width < 820)
            verify(info.width > 0 && end.x >= info.x + info.width)
            verify(player.stacked ? center.y + center.height <= info.y : center.x + center.width <= end.x)
            verify(info.y >= 0 && info.y + info.height <= player.height)
            if (!player.showLyrics) verify(player.menu().some(action => action.icon === "lyrics"))
            if (!player.showQueue) verify(player.menu().some(action => action.icon === "queue"))
        }
        Store.track = null
        verify(findChild(player, "playerFavorite").disabled)
    }
    function test_seek_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_seek(data) {
        Theme.forced = data.tag
        const row = createTemporaryObject(seek, test)
        const slider = findChild(row, "seekSlider")
        compare(row.trailing, "1:01:40")
        const clock = findChild(row, "toggleRemaining")
        clock.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(row.trailing, "-1:01:30")
        slider.forceActiveFocus()
        keyClick(Qt.Key_Right)
        compare(last("Seek").request.positionMs, 15000)
        keyClick(Qt.Key_PageUp)
        compare(last("Seek").request.positionMs, 65000)
        keyClick(Qt.Key_Home)
        compare(last("Seek").request.positionMs, 0)
        keyClick(Qt.Key_End)
        compare(last("Seek").request.positionMs, 3700000)
        const ranges = [{ start: 5, end: 12, total: 100 }, { start: 123, end: 200, total: 1000 }, { start: 50, end: 60 }]
        Store.handle({ buffered: { token: 1, ranges } })
        compare(Store.buffered.length, 0)
        Store.handle({ buffered: { token: 42, ranges } })
        compare(row.visualRanges(Store.buffered, 0.04), [{ start: 0.04, end: 0.2 }])
        Store.show({ intent: { loading: { token: 99 } }, row: song })
        verify(slider.disabled && slider.scanning)
    }
    function test_quick_data() { return test_seek_data() }
    function test_quick(data) {
        Theme.forced = data.tag
        const player = createTemporaryObject(bar, test)
        const button = findChild(player, "quickButton")
        const popup = findChild(player, "quickControls")
        const panel = findChild(popup.contentItem, "quickPanel")
        verify(!button.visible)
        const controls = ["STATUS", "BUTTON", "METER", "CHOICE", "SLIDER", "TOGGLE"].map((kind, i) => ({
            key: String(i), label: kind, quick: true, text: "On", value: 0.6,
            kind: { tag: "PANEL_CONTROL_TAG_" + kind, min: 0, max: 1, step: 0.05, options: [{ value: "On", label: { value: "On" } }] }
        }))
        const section = { key: "section", controls: controls.concat([{ quick: false }]) }
        const groups = panel.quickGroups([{ id: "p", name: { value: "Plugin" }, sections: [section] }])
        compare(groups[0].sections[0].controls.length, 6)
        panel.list = groups
        tryVerify(() => button.visible)
        const count = Nav.openPopups
        Nav.pane = "queue"
        button.clicked()
        tryCompare(popup, "opened", true)
        compare(Nav.pane, "")
        compare(Nav.openPopups, count + 1)
        tryVerify(() => panel.implicitHeight > 0)
        panel.act(groups[0], section, controls[4], 0.4)
        compare(last("ActOnIntegration").request, { id: "p", section: "section", control: "4", value: 0.4, text: "" })
        Nav.togglePane("lyrics")
        tryCompare(popup, "visible", false)
        compare(Nav.openPopups, count)
        const picker = findChild(player, "outputPicker")
        Store.show({ output: { id: "speaker", name: "Speaker", kind: "OUTPUT_KIND_WIRED" } })
        picker.show(button, false)
        tryCompare(picker, "opened", true)
        compare(Nav.pane, "")
        button.clicked()
        tryCompare(picker, "visible", false)
        tryCompare(popup, "opened", true)
        picker.show(button, false)
        tryCompare(popup, "visible", false)
        tryCompare(picker, "opened", true)
        Nav.togglePane("queue")
        tryCompare(picker, "visible", false)
        button.clicked()
        tryCompare(popup, "opened", true)
        panel.list = []
        tryVerify(() => !popup.visible && !button.visible)
        compare(Nav.openPopups, count)
        compare(Nav.pane, "")
    }

    function test_vanished() {
        Plugins.actions = []
        ignoreWarning("Panel action unavailable p button")
        Plugins.runPanel("p", "button", {})
        verify(!last("RunPluginAction"))
    }

    function test_volume_data() { return test_seek_data() }
    function test_volume(data) {
        Theme.forced = data.tag
        const control = createTemporaryObject(volume, test)
        const mute = findChild(control, "mute")
        const level = findChild(control, "volumeSlider")
        waitForRendering(control)
        mute.clicked()
        verify(Store.muted)
        compare(Store.volume, 0.6)
        mouseWheel(mute, mute.width / 2, mute.height / 2, 0, 120, Qt.NoButton)
        fuzzyCompare(Store.volume, 0.65, 0.0001)
        verify(!Store.muted)
        mouseWheel(level, level.width / 2, level.height / 2, 0, -120, Qt.NoButton)
        fuzzyCompare(Store.volume, 0.6, 0.0001)
        Store.configView = { config: { volumeScrollStep: 0 } }
        mouseWheel(mute, mute.width / 2, mute.height / 2, 0, 120, Qt.NoButton)
        fuzzyCompare(Store.volume, 0.6, 0.0001)
        mute.clicked()
        mouseClick(level, level.width / 4, level.height / 2)
        verify(!Store.muted)
        fuzzyCompare(Store.volume, 0.25, 0.02)
    }

    function test_utility_overflow_and_folded_volume() {
        Theme.forced = "material"
        Daemon.connected = true
        Store.show({ row: song, phase: "PHASE_PAUSED", output: { id: "speaker", name: "Speaker", kind: "OUTPUT_KIND_WIRED" }, volume: 0.6 })
        Store.capabilities = { externalDevices: true }
        Plugins.panels = [{ id: "p", plugin: "plug", title: "Panel", places: ["PANEL_PLACE_NOW_PLAYING"] }]
        try {
            const player = createTemporaryObject(bar, test)
            const popup = findChild(player, "quickControls")
            const panel = findChild(popup.contentItem, "quickPanel")
            panel.list = [{ id: "p", name: { value: "Plugin" }, sections: [{ key: "s", controls: [{ key: "c", label: "Toggle", quick: true, kind: { tag: "PANEL_CONTROL_TAG_TOGGLE" } }] }] }]
            player.width = 820
            waitForRendering(player)
            const center = findChild(player, "playerCenter")
            const end = findChild(player, "playerUtilities")
            verify(!player.stacked)
            verify(center.x + center.width <= end.x)
            verify(player.menu().some(entry => entry.icon === "extension" || entry.icon === "tune" || entry.icon === "lyrics"))
            const poll = findChild(panel, "integrationPollTimer")
            verify(!poll.running)
            panel.list = [{ id: "p", name: { value: "Plugin" }, sections: [{ key: "s", controls: [{ key: "m", label: "Meter", quick: true, kind: { tag: "PANEL_CONTROL_TAG_METER" } }] }] }]
            compare(poll.interval, 200)
            Nav.nowPlaying = true
            verify(player.occluded)
            Nav.nowPlaying = false
            verify(!player.occluded)
        } finally {
            Plugins.panels = []
            Store.output = null
            Daemon.connected = false
            Nav.nowPlaying = false
            Theme.forced = ""
        }
        const folded = createTemporaryObject(volume, test, { folded: true })
        const mute = findChild(folded, "mute")
        const pop = findChild(folded, "volumePopover")
        waitForRendering(folded)
        verify(!findChild(folded, "volumeSlider").visible)
        mute.clicked()
        tryCompare(pop, "opened", true)
        verify(!Store.muted)
        findChild(pop.contentItem, "popoverMute").clicked()
        verify(Store.muted)
        folded.folded = false
        tryCompare(pop, "visible", false)
    }
}
