import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Shortcuts"
    width: 900
    height: 630
    visible: true
    when: windowShown
    Component { id: editor; ShortcutsSheet {} }
    Component { id: main; Main {} }
    Component { id: settings; SettingsPage { width: test.width; height: test.height } }
    function init() {
        UiPrefs.load([])
        Store.configView = { config: { reduceAnimations: true } }
        Nav.shortcutQuery = ""
        Api.waiting = []
    }
    function test_editor_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_editor(data) {
        Theme.forced = data.tag
        const sheet = createTemporaryObject(editor, test)
        sheet.open()
        tryCompare(sheet, "opened", true)
        tryCompare(sheet, "current", "player.toggle")
        const dirty = () => findChild(sheet.contentItem, "dirty.player.next").visible
        verify(!dirty())
        keyClick(Qt.Key_Down)
        compare(sheet.current, "player.next")
        keyClick(Qt.Key_Return)
        compare(sheet.recording, "player.next")
        keyClick(Qt.Key_Left, Qt.ControlModifier)
        verify(sheet.conflict)
        compare(sheet.conflict.owner.id, "player.previous")
        compare(Commands.owner("Ctrl+Left", "").id, "player.previous")
        findChild(sheet.contentItem, "reassign").clicked()
        compare(Commands.owner("Ctrl+Left", "").id, "player.next")
        tryVerify(() => findChild(sheet.contentItem, "clear.player.next")?.visible)
        verify(dirty())
        findChild(sheet.contentItem, "clear.player.next").clicked()
        compare(Commands.get("player.next").keys, ["Media Next"])
        compare(Commands.tip("player.next", "Next"), "Next")
        const reset = findChild(sheet.contentItem, "reset.player.next")
        verify(reset.visible)
        reset.clicked()
        tryVerify(() => !dirty())
        compare(Commands.get("player.next").keys, ["Ctrl+Right", "Media Next"])
        Commands.reset("player.previous")
        compare(Commands.owner("Ctrl+Left", "").id, "player.previous")
        sheet.close()
    }
    function test_restoreWithoutDuplicates() {
        Commands.bindShortcut("player.next", "Ctrl+Left")
        Commands.reset("player.previous")
        compare(Commands.owner("Ctrl+Left", "").id, "player.previous")
        verify(!Commands.get("player.next").keys.includes("Ctrl+Left"))
    }
    Component { id: reference; ShortcutReference {} }
    function test_reference_data() { return test_editor_data() }
    function test_reference(data) {
        Theme.forced = data.tag
        const sheet = createTemporaryObject(reference, test)
        Commands.bindShortcut("player.next", "F8")
        sheet.open()
        tryCompare(sheet, "opened", true)
        const rows = sheet.groups.reduce((items, group) => items.concat(group.commands), [])
        compare(rows.length, Commands.list.filter(cmd => cmd.keys.length).length)
        compare(rows.find(cmd => cmd.id === "player.next").keys[0], "F8")
        verify(!findChild(sheet, "command.player.next"))
        sheet.close()
    }
    function test_fixed() {
        for (const id of ["player.toggle", "nav.back", "nav.forward", "app.palette"]) {
            const key = Commands.get(id).keys[0]
            Commands.bindShortcut(id, "F8")
            Commands.bindShortcut("player.next", key)
            compare(Commands.owner(key, "").id, id)
        }
        UiPrefs.set("shortcuts", { "nav.back": [], "player.previous": ["Ctrl+K"] })
        compare(Commands.get("nav.back").keys[0], "Alt+Left")
        compare(Commands.get("player.previous").keys.length, 0)
        const sheet = createTemporaryObject(editor, test)
        sheet.open()
        tryCompare(sheet, "opened", true)
        sheet.record(0)
        compare(sheet.recording, "")
        sheet.record(1)
        sheet.take("Space")
        verify(sheet.conflict.owner.fixed)
        verify(!findChild(sheet.contentItem, "reassign").visible)
        sheet.close()
    }
    function test_touch() {
        Desktop.touchNavigation = true
        const page = createTemporaryObject(settings, test)
        findChild(page, "settingsSearch").text = Api.t("mac_next_song")
        verify(!page.entries.some(entry => entry.shortcutQuery))
        verify(!SettingsIndex.entries.some(entry => entry.label === Api.t("shortcuts_editor_hint")))
        Desktop.touchNavigation = false
    }
    function test_live() {
        Store.handle({frontendPrefsChanged:{frontend:"other", keys:["ui.shortcuts"]}})
        Store.handle({frontendPrefsChanged:{frontend:"qt", keys:["ui.scale"]}})
        compare(Api.waiting.length, 0)
        const change = {frontendPrefsChanged:{frontend:"qt", keys:["ui.shortcuts"]}}
        Store.handle(change)
        const first = Api.waiting.pop()
        Store.handle(change)
        const last = Api.waiting.pop()
        compare(last.name, "GetFrontendPrefs")
        last.done({prefs:[{key:"ui.shortcuts", value:'{"player.next":["F8"]}'}]})
        first.done({prefs:[]})
        compare(Commands.get("player.next").keys, ["F8"])
        Store.handle(change)
        Api.waiting.pop().done({})
        compare(Commands.get("player.next").keys, ["Ctrl+Right", "Media Next"])
    }
    function test_chord() {
        compare(Commands.keyLabel("Ctrl+Shift+K, Alt+Left"), Qt.platform.os === "osx" ? "⇧⌘K ⌥←" : "Ctrl+Shift+K Alt+←")
        compare(Commands.keyLabel("Ctrl+,"), Qt.platform.os === "osx" ? "⌘," : "Ctrl+,")
        compare(Commands.keyLabel("PgUp"), "PgUp")
    }
    function test_filter() {
        const page = createTemporaryObject(settings, test)
        findChild(page,"settingsSearch").text = Api.t("mac_next_song")
        const hit = page.entries.find(entry => entry.shortcutQuery)
        verify(hit)
        page.choose(hit)
        const sheet = createTemporaryObject(editor, test)
        sheet.open()
        tryCompare(sheet, "opened", true)
        compare(sheet.groups.length, 1)
        compare(sheet.groups[0].commands.length, 1)
        compare(sheet.current, "player.next")
        keyClick(Qt.Key_Return)
        keyClick(Qt.Key_Escape)
        compare(sheet.recording, "")
        verify(sheet.opened)
        sheet.close()
    }
    function test_zoom() {
        Nav.nowPlaying = false
        compare(UiPrefs.values.scale, 100)
        Commands.run("view.zoom_in")
        compare(UiPrefs.values.scale, 110)
        Commands.run("view.zoom_in")
        compare(UiPrefs.values.scale, 125)
        Commands.run("view.zoom_out")
        compare(UiPrefs.values.scale, 110)
        Commands.run("view.zoom_reset")
        compare(UiPrefs.values.scale, 100)
        Nav.nowPlaying = true
        Commands.run("view.zoom_in")
        verify(Store.nowPlayingScale > 1)
        Commands.run("view.zoom_reset")
        compare(Store.nowPlayingScale, 1)
        Nav.nowPlaying = false
    }
    function test_rebinding_keeps_keys_working() {
        Daemon.page = "nosetup"
        Daemon.connected = true
        const window = createTemporaryObject(main, test)
        window.requestActivate()
        tryVerify(() => window.active)
        const next = () => {
            Api.waiting = []
            keyClick(Qt.Key_Right, Qt.ControlModifier)
            return Api.waiting.filter(call => call.name === "Next").length
        }
        compare(next(), 1)
        Commands.bindShortcut("player.stop", "F8")
        // The replaced shortcuts are deleted on the next turn of the event loop.
        wait(0)
        compare(next(), 1)
        Daemon.connected = false
    }
    function test_mini_player_takes_over_keys() {
        Daemon.page = "nosetup"
        Daemon.connected = true
        const window = createTemporaryObject(main, test)
        Nav.mini = true
        const mini = findChild(window.contentItem, "miniWindow").item
        mini.requestActivate()
        tryVerify(() => mini.active && !window.visible)
        Api.waiting = []
        keyClick(Qt.Key_Right, Qt.ControlModifier)
        compare(Api.waiting.filter(call => call.name === "Next").length, 1)
        Nav.mini = false
        tryVerify(() => window.visible)
        Daemon.connected = false
    }
    function test_typing_guards() {
        for (const id of ["player.volume_up", "player.volume_down", "player.shuffle", "player.repeat", "player.favorite"])
            compare(Commands.get(id).typing, false, id)
    }
}
