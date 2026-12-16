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
        findChild(sheet.contentItem, "clear.player.next").clicked()
        compare(Commands.get("player.next").keys, ["Media Next"])
        compare(Commands.tip("player.next", "Next"), "Next")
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
}
