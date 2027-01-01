import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Snow"
    width: 1350
    height: 800
    visible: true
    when: windowShown
    Component { id: snow; Snow { width: 1350; height: 800 } }

    function init() {
        Store.configView = { config: {} }
        UiPrefs.load([])
    }
    function fallenFor(seconds) {
        const layer = createTemporaryObject(snow, test)
        for (let frame = 0; frame < seconds * 60; ++frame)
            layer.step(1 / 60, null)
        return layer
    }

    function test_days() {
        const layer = createTemporaryObject(snow, test)
        verify(layer.festive(new Date(2026, 11, 24)) && layer.festive(new Date(2026, 11, 25)))
        verify(!layer.festive(new Date(2026, 11, 23)) && !layer.festive(new Date(2026, 11, 26)))
        verify(!layer.festive(new Date(2026, 10, 24)))
    }
    function test_once_per_launch() {
        const layer = createTemporaryObject(snow, test)
        layer.start(new Date(2026, 11, 26))
        verify(!layer.falling)
        layer.start(new Date(2026, 11, 25))
        verify(!layer.falling)
    }
    function test_wanted_data() {
        return [{ tag: "on", snow: true, still: false, falls: true }, { tag: "off", snow: false, still: false, falls: false },
            { tag: "still", snow: true, still: true, falls: false }]
    }
    function test_wanted(data) {
        UiPrefs.set("snow", data.snow)
        Store.configView = { config: { reduceAnimations: data.still } }
        const layer = createTemporaryObject(snow, test)
        layer.start(new Date(2026, 11, 25))
        compare(layer.falling, data.falls)
    }
    function test_amount_and_end() {
        verify(fallenFor(0.5).flakes.length < 10)
        const layer = fallenFor(8)
        verify(layer.flakes.length > 60 && layer.flakes.length <= layer.most * 1.5)
        layer.falling = true
        for (let frame = 0; frame < 25 * 60; ++frame)
            layer.step(1 / 60, null)
        verify(!layer.falling)
    }
    function test_turned_off_fades() {
        const layer = fallenFor(6)
        layer.falling = true
        UiPrefs.set("snow", false)
        for (let frame = 0; frame < 60; ++frame)
            layer.step(1 / 60, null)
        compare(layer.fade, 0)
        verify(!layer.falling)
    }
    function test_pointer_pushes_aside() {
        const layer = createTemporaryObject(snow, test)
        const by = layer.stir({ x: 510, y: 400 }, { x: 500, y: 400, vx: 0, vy: 0 })
        verify(by.x > 0)
        compare(layer.stir({ x: 900, y: 400 }, { x: 500, y: 400, vx: 0, vy: 0 }).x, 0)
    }
}
