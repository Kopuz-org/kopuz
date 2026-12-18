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
    function test_reopen_data() {
        const rows = []
        for (const { tag } of test_menu_data()) {
            rows.push({tag:tag + "-system", style:tag, extended:false})
            if (Qt.ExpandedClientAreaHint !== undefined && Qt.NoTitleBarBackgroundHint !== undefined)
                rows.push({tag:tag + "-extended", style:tag, extended:true})
        }
        return rows
    }
    function test_reopen(data) {
        Theme.forced = data.style
        const window = createTemporaryObject(main, test, {desktopHints:{macTitlebar:data.extended}})
        findChild(window, "systemTray").useNative = true
        compare(window.minimumWidth, 720)
        compare(window.minimumHeight, 480)
        compare(window.width, 1350)
        compare(window.height, 800)
        compare(window.trafficLights, data.extended ? 80 : 0)
        if (data.extended) {
            verify(window.flags & Qt.ExpandedClientAreaHint)
            verify(window.flags & Qt.NoTitleBarBackgroundHint)
        }
        window.showFullScreen()
        tryCompare(window, "trafficLights", 0)
        window.showNormal()
        for (const tray of [false, true]) {
            Store.configView = { config: { minimizeToTray: tray, reduceAnimations: true } }
            window.close()
            tryVerify(() => !window.visible)
            window.reopen()
            tryVerify(() => window.visible)
        }
        window.hide()
    }
    function test_validation_data() { return test_menu_data() }
    function test_validation(data) {
        Theme.forced = data.tag
        Store.configView = {config:{reduceAnimations:true}}
        const window = createTemporaryObject(main, test)
        Store.capabilities = {playlists:"PLAYLIST_CAPABILITY_REORDER"}
        for (const kind of ["playlist", "folder", "playlist_link"]) {
            if (kind === "playlist") Nav.newPlaylist([])
            else if (kind === "folder") Nav.newPlaylistFolder(null)
            else Nav.importPlaylist("link")
            const prompt = findChild(window, "namePrompt")
            tryCompare(prompt, "opened", true)
            const field = findChild(prompt.contentItem, "promptField")
            field.text = "   "
            prompt.accept()
            const label = findChild(prompt.contentItem, "nameRequired")
            verify(prompt.opened && label.visible)
            compare(label.text, kind === "playlist_link" ? "playlist_link_required" : kind + "_name_required")
            field.text = "Flowers"
            verify(!label.visible)
            prompt.accept()
            tryVerify(() => !findChild(window, "namePrompt"))
        }
        window.hide()
    }
    Component { id: options; Menu {} }
    function test_focus_data() { return test_menu_data() }
    function test_focus(data) {
        Theme.forced = data.tag
        Daemon.connected = true
        Store.track = {key:"a", title:"A"}
        const window = createTemporaryObject(main, test)
        window.showNormal()
        const cover = findChild(window, "playerCover")
        cover.forceActiveFocus(Qt.TabFocusReason)
        tryVerify(() => cover.activeFocus)
        const ring = findChild(cover, "focusRing")
        wheelInput.inputMode(window, "keys")
        verify(ring.visible)
        wheelInput.inputMode(window, "mouse")
        verify(cover.activeFocus && !ring.visible)
        wheelInput.inputMode(window, "keys")
        verify(ring.visible)
        const menu = createTemporaryObject(options, window.contentItem)
        const initial = menu.rowHeight
        wheelInput.inputMode(window, "touch")
        verify(!ring.visible && menu.rowHeight > initial)
        menu.open()
        tryCompare(menu, "width", 240)
        menu.close()
        window.hide()
    }
    function test_flight_data() { return test_menu_data() }
    function test_flight(data) {
        Theme.forced = data.tag
        Daemon.connected = true
        Nav.nowPlaying = false
        Store.track = {key:"a", title:"Orchid"}
        Store.configView = {config:{}}
        const window = createTemporaryObject(main, test)
        window.showNormal()
        const loader = findChild(window, "nowPlayingLoader")
        const bar = findChild(window, "playerInfo").coverSlot
        tryVerify(() => bar.width > 0)
        const inFlight = () => loader.item?.flying
        const check = () => {
            tryVerify(inFlight, 1000)
            const hero = findChild(window, "heroArtwork")
            compare(hero.parent, findChild(window, "scene"))
            verify(hero.frame.width > bar.width && hero.frame.width < hero.width)
            compare(bar.opacity, 0)
        }
        findChild(window, "playerCover").activated()
        check()
        // tryCompare considers near-opaque frames equal to 1 while the cover is still flying.
        tryVerify(() => loader.opacity === 1 && !inFlight())
        compare(bar.opacity, 1)
        compare(findChild(window, "heroArtwork").parent, findChild(window, "sheetCover"))
        loader.item.close()
        check()
        tryCompare(loader, "active", false)
        UiPrefs.set("motion", "reduced")
        Nav.nowPlaying = true
        tryVerify(() => !!loader.item)
        verify(!loader.item.flying)
        compare(bar.opacity, 1)
        tryCompare(loader, "opacity", 1)
        Nav.nowPlaying = false
        tryCompare(loader, "active", false)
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
