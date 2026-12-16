import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "SharedControls"
    visible: true
    when: windowShown
    width: 760
    height: 560

    Component { id: options; Menu {} }
    Component { id: slider; WavySlider { wavy: true } }


    function init() {
        Store.configView = { config: { reduceAnimations: true } }
        UiPrefs.load([])
        Theme.forced = ""
    }

    function test_reduced_motion() {
        Store.configView = { config: { uiStyle: "UI_STYLE_MATERIAL3" } }
        const view = createTemporaryObject(slider, test)
        UiPrefs.set("motion", "reduced")
        tryCompare(view, "amplitude", 0)
        compare(Theme.anim.defaultSpatial, 0)
        verify(Theme.anim.effects > 0)
        UiPrefs.set("motion", "off")
        compare(Theme.anim.effects, 0)
    }

    function test_menu_keyboard_wrap() {
        const menu = createTemporaryObject(options, test, { entries: [
            { label: "First" }, { divider: true }, { label: "Last" }, { label: "Locked", disabled: true }
        ] })
        menu.open()
        tryVerify(() => menu.opened)
        keyClick(Qt.Key_Up)
        compare(menu.current, 2)
        keyClick(Qt.Key_Down)
        compare(menu.current, 0)
        menu.close()
    }
}
