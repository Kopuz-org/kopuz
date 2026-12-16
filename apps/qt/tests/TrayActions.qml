import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "DesktopTray"
    visible: true
    when: windowShown
    width: 800
    height: 600
    Component { id: main; Main {} }
    Component { id: mac; MacMenu {} }
    function init() {
        Store.configView = { config: { reduceAnimations: true, minimizeToTray: false } }
        Store.track = null
        Store.shuffle = false
        Store.loop = "LOOP_MODE_NONE"
        Store.volume = 0.6
        UiPrefs.load([])
        Api.waiting = []
    }
    function test_menu_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_menu(data) {
        Theme.forced = data.tag
        const window = createTemporaryObject(main, test)
        const tray = findChild(window, "systemTray")
        verify(!!tray)
        tray.useNative = true
        Store.configView = { config: { minimizeToTray: true, reduceAnimations: true } }
        tryVerify(() => tray.installed)
        const action = id => tray.entries.find(entry => entry.action === id)
        verify(!action("play").enabled && !action("previous").enabled && !action("next").enabled)
        Daemon.trayAction("shuffle")
        verify(action("shuffle").checked)
        Daemon.trayAction("repeat")
        compare(action("repeat").label, "repeat_queue")
        Daemon.trayAction("louder")
        fuzzyCompare(Store.volume, 0.65, 0.001)
        Daemon.trayAction("quieter")
        fuzzyCompare(Store.volume, 0.6, 0.001)
        Store.track = { key: "t", title: "Test", artist: "Clouds" }
        verify(action("play").enabled && !action("track").enabled)
        compare(tray.description, "Test · Clouds")
        UiPrefs.set("trayLyrics", true)
        Store.anchorMs = 100
        LyricTimeline.lines = LyricTimeline.prepare([{ text: "One line", startMs: 0 }])
        tryVerify(() => JSON.parse(Daemon.trayMenu).title === "One line")
        compare(tray.description, "One line\nTest · Clouds")
        window.close()
        tryVerify(() => !window.visible)
        Store.configView = { config: { minimizeToTray: false } }
        tryVerify(() => window.visible && !tray.installed)
        tryCompare(Daemon, "trayMenu", "")
        window.hide()
    }
    function test_mac_menu() {
        const window = createTemporaryObject(main, test)
        const bar = createTemporaryObject(mac, window, {window})
        compare(bar.menus[0].items[0].text, "settings")
        compare(bar.menus.length, 3)
        window.hide()
    }
}
