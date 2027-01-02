import QtQuick
import QtQuick.Layouts
import QtTest
import Kopuz

TestCase {
    id: test
    name: "ShelfInput"
    width: 820
    height: 540
    visible: true
    when: windowShown
    Component {
        id: sample
        ScrollPage {
            anchors.fill: parent
            topPadding: 0
            property alias shelf: shelf
            Shelf {
                id: shelf
                title: "Albums"
                Layout.fillWidth: true
                model: 20
                delegate: Tile { title: "Album" }
            }
            Item { implicitHeight: test.height * 2 }
        }
    }
    Component {
        id: home
        ScrollPage {
            anchors.fill: parent
            topPadding: 0
            QuickDial {
                objectName: "dial"
                items: Array.from({ length: 36 }, (_, i) => ({ title: "Record " + i, kind: "album", item: { id: String(i) } }))
            }
            Item { implicitHeight: test.height * 2 }
        }
    }

    function test_dial_data() { return test_routing_data() }
    function test_dial(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(home, test)
        const dial = findChild(page, "dial")
        const list = findChild(dial, "shelfViewport")
        waitForRendering(page)
        verify(dial.pageCount > 1)
        const start = list.contentX
        findChild(dial, "shelfForward").clicked()
        compare(dial.currentPage, 1)
        findChild(dial, "shelfBack").clicked()
        compare(list.contentX, start)
        mouseWheel(list, list.width / 2, list.height / 2, 0, -120, Qt.NoButton)
        compare(page.contentY, page.wheel.step)
        compare(list.contentX, start)
        page.contentY = 0
        wheelInput.send(list, Qt.point(-25, 1), Qt.point(-50, 2), Qt.ScrollBegin, Qt.NoModifier)
        compare(list.contentX, start + 25)
        wheelInput.send(list, Qt.point(0, 0), Qt.point(0, 0), Qt.ScrollEnd, Qt.NoModifier)
        compare(page.contentY, 0)
    }

    function init() {
        UiPrefs.load([])
        Store.configView = { config: { reduceAnimations: true } }
    }
    function test_routing_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_routing(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(sample, test)
        const shelf = page.shelf
        const list = shelf.viewport
        waitForRendering(page)
        const start = list.contentX
        verify(page.wheel.step > 0)
        mouseWheel(list, list.width / 2, list.height / 2, 0, -120, Qt.NoButton)
        compare(page.contentY, page.wheel.step)
        compare(list.contentX, start)
        const y = page.contentY
        mouseWheel(list, list.width / 2, list.height / 2, 0, -120, Qt.NoButton, Qt.ShiftModifier)
        compare(list.contentX, start + list.wheel.step)
        compare(page.contentY, y)
        const x = list.contentX
        function pixel(dx, dy, phase) {
            wheelInput.send(list, Qt.point(dx, dy), Qt.point(dx * 2, dy * 2), phase, Qt.NoModifier)
        }
        pixel(-18, -1, Qt.ScrollBegin)
        compare(list.contentX, x + 18)
        pixel(-2, -10, Qt.ScrollUpdate)
        pixel(-10, -1, Qt.ScrollMomentum)
        pixel(0, 0, Qt.ScrollEnd)
        compare(list.contentX, x + 30)
        compare(page.contentY, y)
        pixel(-1, -8, Qt.ScrollBegin)
        pixel(-22, -2, Qt.ScrollUpdate)
        pixel(-4, -7, Qt.ScrollMomentum)
        pixel(0, 0, Qt.ScrollEnd)
        compare(page.contentY, y + 17)
        compare(list.contentX, x + 30)
        wheelInput.send(list, Qt.point(-13, 0), Qt.point(0, 0), Qt.NoScrollPhase, Qt.NoModifier)
        compare(list.contentX, x + 43)
        mouseWheel(list, list.width / 2, list.height / 2, 0, -60, Qt.NoButton)
        compare(page.contentY, y + 17 + page.wheel.step / 2)
        compare(list.contentX, x + 43)
        shelf.showPage(0)
        compare(list.contentX, start)
        findChild(shelf, "shelfForward").clicked()
        compare(list.contentX, start + shelf.pageStep)
        findChild(shelf, "shelfBack").clicked()
        compare(list.contentX, start)
    }

    Component { id: popupMenu; Menu {} }
    function test_popupBlocksBackgroundScroll() {
        const page = createTemporaryObject(sample, test)
        const menu = createTemporaryObject(popupMenu, test)
        waitForRendering(page)
        function flick(phase) { wheelInput.send(page, Qt.point(0, -20), Qt.point(0, -40), phase, Qt.NoModifier) }
        flick(Qt.ScrollBegin)
        const before = page.contentY
        menu.entries = [{ label: "One", action: () => {} }, { label: "Two", action: () => {} }]
        menu.open()
        tryVerify(() => Nav.openPopups > 0)
        mouseWheel(page, page.width / 2, page.height / 2, 0, -120, Qt.NoButton)
        compare(page.contentY, before)
        menu.close()
        tryVerify(() => Nav.openPopups === 0)
        flick(Qt.ScrollMomentum)
        compare(page.contentY, before)
        flick(Qt.ScrollBegin)
        flick(Qt.ScrollMomentum)
        compare(page.contentY, before + 40)
        mouseWheel(page, page.width / 2, page.height / 2, 0, -120, Qt.NoButton)
        verify(page.contentY > before)
    }

    function test_waylandKineticCoast() {
        if (Qt.platform.os === "osx")
            return
        Store.configView = { config: { reduceAnimations: false } }
        const page = createTemporaryObject(sample, test)
        waitForRendering(page)
        // Wayland touchpads send ScrollBegin/ScrollUpdate/ScrollEnd with no native ScrollMomentum.
        wheelInput.send(page, Qt.point(0, -24), Qt.point(0, -48), Qt.ScrollBegin, Qt.NoModifier)
        for (let i = 0; i < 4; ++i) {
            wait(16)
            wheelInput.send(page, Qt.point(0, -24), Qt.point(0, -48), Qt.ScrollUpdate, Qt.NoModifier)
        }
        const atRelease = page.contentY
        compare(atRelease, 120)
        wait(16)
        wheelInput.send(page, Qt.point(0, 0), Qt.point(0, 0), Qt.ScrollEnd, Qt.NoModifier)
        tryVerify(() => page.contentY > atRelease + 80, 1200)

        // A new ScrollBegin halts any active kinetic coast immediately.
        const midCoast = page.contentY
        wheelInput.send(page, Qt.point(0, -10), Qt.point(0, -20), Qt.ScrollBegin, Qt.NoModifier)
        wait(120)
        wheelInput.send(page, Qt.point(0, 0), Qt.point(0, 0), Qt.ScrollEnd, Qt.NoModifier)
        // Waiting >70ms with fingers still before ScrollEnd must not coast.
        const stoppedAt = page.contentY
        compare(stoppedAt, midCoast + 10)
        wait(200)
        compare(page.contentY, stoppedAt)
    }

    function test_waylandMouseOnTouchpadSeat() {
        const page = createTemporaryObject(sample, test)
        page.wheel.wayland = true
        waitForRendering(page)
        // On Wayland laptops, a physical mouse wheel arrives on the TouchPad-typed seat device with
        // NoScrollPhase, pixelDelta=(0,-15), angleDelta=(0,-120). It must scroll by step, not 15px.
        wheelInput.sendWaylandMouse(page, Qt.point(0, -15), Qt.point(0, -120))
        compare(page.contentY, page.wheel.step)
    }

    function test_rapidNotchesStayLinear() {
        Store.configView = { config: { reduceAnimations: false } }
        const page = createTemporaryObject(sample, test)
        waitForRendering(page)
        for (let i = 0; i < 5; ++i)
            mouseWheel(page, page.width / 2, page.height / 2, 0, -120, Qt.NoButton)
        tryCompare(page, "contentY", page.wheel.step * 5)
        wait(200)
        compare(page.contentY, page.wheel.step * 5)
    }

    function test_sensitivity_data() { return [{ tag: "half", percent: 50 }, { tag: "double", percent: 200 }] }
    function test_sensitivity(data) {
        UiPrefs.load([{ key: "ui.scrollSensitivity", value: String(data.percent) }])
        const page = createTemporaryObject(sample, test)
        waitForRendering(page)
        const factor = data.percent / 100
        mouseWheel(page, page.width / 2, page.height / 2, 0, -120, Qt.NoButton)
        compare(page.contentY, page.wheel.step * factor)
        page.contentY = 0
        wheelInput.send(page, Qt.point(0, -20), Qt.point(0, -40), Qt.ScrollBegin, Qt.NoModifier)
        compare(page.contentY, 20 * factor)
        wheelInput.send(page, Qt.point(0, 0), Qt.point(0, 0), Qt.ScrollEnd, Qt.NoModifier)
    }
}
