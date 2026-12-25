import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "SettingsIndex"
    width: 900
    height: 560
    visible: true
    when: windowShown
    Component { id: palette; Palette {} }
    Component { id: settings; SettingsPage { width: test.width; height: test.height } }
    function init() {
        Store.configView = {config: {reduceAnimations:true}}
        UiPrefs.load([])
        Nav.settings = "general"
        Nav.section = "home"
        SettingsIndex.target = null
    }
    function test_search_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_search(data) {
        Theme.forced = data.tag
        const box = createTemporaryObject(palette, test)
        box.show("palette_current_track_first")
        tryCompare(box, "opened", true)
        const hit = box.picks.find(row => row.key === "s:interface:palette_current_track_first")
        verify(!!hit)
        box.activate(hit)
        tryCompare(Nav, "section", "settings")
        const page = createTemporaryObject(settings, test)
        tryCompare(SettingsIndex, "target", null)
        const pane = findChild(page, "settingsPane").item
        compare(page.category, "interface")
        compare(pane.flash.parent.title, hit.label)
        tryVerify(() => pane.contentY > 0)
        waitForRendering(page)
        const y = pane.flash.parent.mapToItem(pane,0,0).y
        verify(y >= 0 && y + pane.flash.parent.height <= pane.height, [y, pane.flash.parent.height, pane.height, pane.contentY].join(", "))
        SettingsIndex.open("lyrics", "romanize_lyrics")
        tryCompare(SettingsIndex, "target", null)
        compare(findChild(page, "settingsPane").item.flash.parent.title, "romanize_lyrics")
    }
    function test_namedRows_data() { return test_search_data() }
    function test_namedRows(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(settings, test)
        const missed = []
        for (const section of SettingsIndex.categories) {
            if (["account","plugins","integrations","sources"].includes(section.id)) continue
            page.category = section.id
            const pane = findChild(page,"settingsPane").item
            const labels = new Set(SettingsIndex.labels[section.id])
            for (const row of pane.matches("", section))
                if (row.target instanceof SettingRow && (row.target.setting || row.target.preference || row.target.lockKey) && !labels.has(row.label))
                    missed.push(row.label)
        }
        compare(missed, [])
    }
}
