import QtQuick
import QtQuick.Controls.Basic as Controls
import QtTest
import Kopuz

TestCase {
    id: test
    name: "OverlayScrollBar"
    width: 660
    height: 480
    visible: true
    when: windowShown
    Component {
        id: sample
        ScrollPage {
            id: scroll
            width: 520
            height: 400
            topPadding: 0
            property real rows: 399
            Rectangle { implicitHeight: scroll.rows; implicitWidth: scroll.width; color: Theme.m3onSurface }
        }
    }
    Component {
        id: horizontal
        Flickable {
            width: 500
            height: 120
            contentWidth: 1500
            Controls.ScrollBar.horizontal: ThemedScrollBar {}
        }
    }
    function init() {
        Store.configView = { config: { reduceAnimations: true } }
        Desktop.hints = {}
    }
    function cleanup() {
        Store.configView = {}
        Store.playlists = []
        Api.waiting = []
        Theme.forced = ""
        UiPrefs.values = UiPrefs.defaults
        Nav.floatingInset = 0
        Desktop.hints = {}
    }

    function test_overlay_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_edges_data() {
        return [
            { tag: "kopuz", policy: "kopuz" },
            { tag: "material", policy: "material" },
            { tag: "materialGnome", desktop: "GNOME", policy: "material" },
            { tag: "materialPlasma", desktop: "KDE", policy: "material" },
            { tag: "breeze", desktop: "KDE", policy: "breeze" },
            { tag: "adwaita", desktop: "ubuntu:GNOME", policy: "adwaita" }
        ]
    }
    function test_edges(data) {
        Theme.forced = data.policy === "material" ? "material" : "kopuz"
        if (data.desktop) {
            UiPrefs.values = Object.assign({}, UiPrefs.defaults, { themeSource: "desktop" })
            Desktop.hints = { session: data.desktop }
        }
        const page = createTemporaryObject(sample, test)
        const edges = page.scrollEdges
        compare(edges.policy, data.policy)
        const divider = data.policy === "breeze" || data.policy === "adwaita"
        compare(edges.divider, divider)
        tryVerify(() => !edges.before && !edges.after)
        page.rows = 1240
        tryVerify(() => !edges.before && edges.after)
        const top = findChild(edges, "edgeStart")
        const bottom = findChild(edges, "edgeEnd")
        verify(!top.visible)
        verify(bottom.visible && bottom.gradient && bottom.height > 1)
        waitForRendering(page, 100)
        const image = grabImage(page)
        const x = Math.floor(image.width / 2)
        const inset = Math.round((divider ? 3 : data.policy === "material" ? 9 : 0) * image.height / page.height)
        const edge = image.pixel(x, image.height - 1 - inset)
        verify(Theme.contrast(edge, edges.surface) < 1.05)
        if (divider)
            verify(image.pixel(x, image.height - 1) !== edge)
        verify(Theme.contrast(image.pixel(x, Math.floor(image.height / 2)), edges.surface) > 3)
        compare(edges.headerTone, Theme.surface)
        page.contentY = 250
        tryVerify(() => edges.before && edges.after)
        compare(edges.headerTone, data.policy === "material" ? Theme.surfaceContainer : Theme.surface)
        const bar = page.Controls.ScrollBar.vertical
        edges.barInset = 60
        Nav.floatingInset = 90
        tryCompare(page, "bottomMargin", 90)
        verify(bar.topPadding >= 60 && bar.bottomPadding >= 90)
        page.contentY = page.contentHeight + page.bottomMargin - page.height
        tryVerify(() => edges.before && !edges.after)
        verify(!bottom.visible)
        verify(top.visible && top.gradient)
    }

    function test_overlay(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(sample, test)
        const bar = page.Controls.ScrollBar.vertical
        const thumb = findChild(bar, "scrollThumb")
        tryCompare(page, "contentHeight", 399)
        Desktop.hints = { alwaysShowScrollbars: true }
        verify(!bar.visible)
        page.rows = 400
        tryCompare(page, "contentHeight", 400)
        verify(!bar.visible)
        page.rows = 1200
        tryVerify(() => bar.visible && bar.contentItem.opacity === 1)
        verify(thumb.width < bar.width && thumb.height < page.height / 2)
        verify(thumb.mapToItem(page, 0, 0).y >= Theme.paneRadius)
        verify(thumb.mapToItem(page, thumb.width, 0).x < page.width)
        Desktop.hints = {}
        const narrow = thumb.width
        mouseMove(bar, bar.width / 2, bar.contentItem.y + 10)
        tryVerify(() => thumb.width > narrow)
        mouseDrag(bar, bar.width / 2, bar.contentItem.y + 10, 0, 60)
        verify(page.contentY > 0)
        mouseMove(test, 605, 420)
        page.contentY = page.contentHeight - page.height
        tryVerify(() => thumb.width === narrow)
        verify(thumb.mapToItem(page, 0, thumb.height).y <= page.height - Theme.paneRadius + 1)
        compare(bar.contentItem.opacity, 1)
        tryCompare(bar.contentItem, "opacity", 0, 2000)
        page.rows = 300
        tryVerify(() => !bar.visible)
    }

    Component { id: playlist; PlaylistPage { playlistId: "p" } }
    function test_playlist_data() { return test_overlay_data() }
    function test_playlist(data) {
        Theme.forced = data.tag
        Desktop.hints = { alwaysShowScrollbars: true }
        const items = [1, 2, 3, 4, 5].map(i => ({ key: String(i), title: "Song " + i, artist: "Band 00" }))
        Store.playlists = [{ id: "p", name: "Weekend mix", trackKeys: items.map(t => t.key) }]
        const page = createTemporaryObject(playlist, test, { width: Theme.material ? 896 : 1014, height: Theme.material ? 708 : 676 })
        Api.waiting.filter(c => c.name === "GetTracksByKeys").pop().done({ items })
        tryVerify(() => page.loaded && page.tracks.length === 5)
        waitForRendering(page)
        verify(page.bodyHeight <= page.height)
        verify(!page.Controls.ScrollBar.vertical.visible)
        page.height -= 140
        tryVerify(() => page.Controls.ScrollBar.vertical.visible)
    }

    Component {
        id: clipped
        Rectangle {
            width: 156
            height: 96
            color: Theme.surface
            Flickable {
                x: 80
                width: 76
                height: 96
                contentWidth: 200
                contentX: 68
                clip: true
                Icon { name: "album"; y: 16; size: 64; color: Theme.m3onSurface }
                Icon { name: "album"; x: 68; y: 16; size: 64; color: Theme.m3onSurface }
            }
        }
    }

    function test_clippedIcon() {
        const view = createTemporaryObject(clipped, test)
        waitForRendering(view)
        const picture = grabImage(view)
        const scale = picture.width / view.width
        compare(picture.pixel(24 * scale, 48 * scale), view.color)
        verify(picture.pixel(92 * scale, 48 * scale) !== view.color)
    }

    function test_horizontal() {
        Desktop.hints = { alwaysShowScrollbars: true }
        const shelf = createTemporaryObject(horizontal, test)
        const bar = shelf.Controls.ScrollBar.horizontal
        const thumb = findChild(bar, "scrollThumb")
        tryVerify(() => bar.visible && thumb.width > 0)
        verify(thumb.width < shelf.width && thumb.height < bar.height)
        verify(!bar.edges.before && bar.edges.after)
        shelf.contentX = 1000
        tryVerify(() => bar.edges.before && !bar.edges.after)
        shelf.contentWidth = 480
        tryVerify(() => !bar.visible)
    }
}
