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
    Component { id: spy; SignalSpy { signalName: "moved" } }
    Component { id: slider; WavySlider { wavy: true } }


    function init() {
        Store.configView = { config: { reduceAnimations: true } }
        UiPrefs.load([])
        Theme.forced = ""
    }

    Component {
        id: action
        StateLayer {
            property int clicks: 0
            property int activations: 0
            acceptedButtons: Qt.LeftButton | Qt.RightButton
            onClicked: ++clicks
            onActivated: ++activations
        }
    }

    Component {
        id: setting
        Switch {
            label: "Test setting"
            property int changes: 0
            onToggled: value => { ++changes; checked = value }
        }
    }

    Component { id: sheet; Dialog { title: "Scaled"; width: 200 } }

    function test_dialogScale_data() { return [{tag: "small", zoom: 0.8}, {tag: "normal", zoom: 1}, {tag: "large", zoom: 1.4}] }
    function test_dialogScale(data) {
        Desktop.uiScale = data.zoom
        const popup = createTemporaryObject(sheet, test)
        popup.open()
        tryCompare(popup, "opened", true)
        for (const zoom of [data.zoom, 1.25]) {
            Desktop.uiScale = zoom
            const corner = popup.contentItem.mapToItem(popup.parent, -popup.padding, 0).x
            fuzzyCompare(corner, (popup.parent.width - popup.width * zoom) / 2, 1)
        }
        popup.close()
        tryVerify(() => !popup.visible)
        Desktop.uiScale = 1
    }

    function test_toggle_data() { return [{tag: "kopuz"}, {tag: "material"}] }
    function test_toggle(data) {
        Theme.forced = data.tag
        const toggle = createTemporaryObject(setting, test)
        const button = toggle.item
        compare(button.Accessible.name, toggle.label)
        mouseClick(button)
        compare(toggle.changes, 1)
        verify(toggle.checked && button.checked)
        button.forceActiveFocus()
        keyClick(Qt.Key_Space)
        compare(toggle.changes, 2)
        verify(!toggle.checked && !button.checked)
        toggle.checked = true
        compare(toggle.changes, 2)
        verify(button.checked)
        compare(toggle.item, button)
    }

    function test_activation() {
        const area = createTemporaryObject(action, test)
        mouseClick(area, 20, 20, Qt.LeftButton)
        compare(area.clicks, 1)
        compare(area.activations, 1)
        mouseClick(area, 20, 20, Qt.RightButton)
        compare(area.clicks, 2)
        compare(area.activations, 1)
        area.forceActiveFocus()
        keyClick(Qt.Key_Return)
        compare(area.activations, 2)
        test.forceActiveFocus()
        area.disabled = true
        mouseClick(area, 20, 20, Qt.LeftButton)
        compare(area.activations, 2)
    }

    function test_arrowKeys() {
        const view = createTemporaryObject(slider, test, { value: 0.5 })
        const moves = createTemporaryObject(spy, test, { target: view })
        view.forceActiveFocus()
        // Cocoa marks the arrows as keypad keys.
        keyClick(Qt.Key_Right, Qt.KeypadModifier)
        compare(moves.count, 1)
        verify(moves.signalArguments[0][0] > 0.5)
        keyClick(Qt.Key_Right, Qt.ControlModifier | Qt.KeypadModifier)
        compare(moves.count, 1)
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
        tryCompare(menu, "opened", false)
        tryVerify(() => menu.entries.length === 0)
        compare(menu.current, -1)
    }
}
