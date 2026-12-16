pragma ComponentBehavior: Bound
import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Pictures"
    width: 900
    height: 600
    visible: true
    when: windowShown
    property var entries: []
    property var file: null
    readonly property var song: ({ title: "Morn/ing", artist: "The Trio", key: "t", artwork: { target: { track: "t" } } })
    readonly property var styles: [{tag:"kopuz"},{tag:"material"}]
    Connections {
        target: Nav
        function onMenuRequested(entries, point) { test.entries = entries }
        function onFileRequested(spec) { test.file = spec }
    }
    function init() {
        entries = []
        file = null
    }
    function cleanup() { Theme.forced = "" }
    function click(item, x, y, image) {
        entries = []
        mouseClick(item, x, y, Qt.RightButton)
        compare(entries[0]?.label, "play")
        compare(entries.length, image ? 4 : 1)
        if (image) {
            verify(entries[1].divider)
            compare(entries[2].label, "copy_image")
            compare(entries[3].label, "save_image")
            entries[3].action()
            verify(file.save)
            compare(file.name, "The Trio - Morning.png")
        }
    }
    function load(cover) {
        cover.source = Qt.resolvedUrl("../assets/logo.png")
        tryCompare(cover, "ready", true)
        waitForRendering(cover)
    }
    Component {
        id: rowFactory
        TrackRow {
            id: row
            width: test.width
            track: test.song
            onMenu: (x, y) => Nav.menu([{label:"play"}], row, x, y)
        }
    }
    TrackTable { id: table; available: test.width; fixed: true }
    function visibleChild(item, name) {
        if (!item.visible) return null
        if (item.objectName === name) return item
        for (const child of item.children) {
            const found = visibleChild(child, name)
            if (found) return found
        }
        return null
    }
    function test_rows_data() {
        return styles.reduce((rows, style) => rows.concat([false,true].map(cells =>
            ({tag:style.tag + cells, style:style.tag, cells}))), [])
    }
    function test_rows(data) {
        Theme.forced = data.style
        const row = createTemporaryObject(rowFactory, test, {table: data.cells ? table : null})
        waitForRendering(row)
        const art = visibleChild(row, "rowThumbnail")
        verify(!!art)
        click(art, art.width / 2, art.height / 2, false)
        load(art)
        click(art, art.width / 2, art.height / 2, true)
        click(row, row.width / 2, row.height / 2, false)
        mouseMove(row, row.width / 3, row.height / 2)
        const more = visibleChild(row, "trackActions")
        tryCompare(more, "opacity", 1)
        entries = []
        mouseClick(more)
        compare(entries.length, 1)
        mouseMove(test, 100, 420)
        row.keyed = true
        verify(row.hovered)
        if (!data.cells) verify(findChild(row, "playOverlay").visible)
    }
    Component {
        id: tileFactory
        Tile {
            id: tile
            title: test.song.title
            subtitle: test.song.artist
            artwork: test.song.artwork
            onMenu: (x, y) => Nav.menu([{label:"play"}], tile, x, y)
        }
    }
    function test_tile_data() { return styles }
    function test_tile(data) {
        Theme.forced = data.tag
        const tile = createTemporaryObject(tileFactory, test)
        const art = findChild(tile, "tileThumbnail")
        load(art)
        click(art, art.width / 2, art.height / 2, true)
        click(art, 1, 1, false)
        tile.forceActiveFocus()
        verify(tile.focusedCard)
        tile.menu(55, 55)
        compare(entries.length, 1)
    }
    Component {
        id: heroFactory
        Hero {
            width: test.width
            title: test.song.title
            subtitle: test.song.artist
            artwork: test.song.artwork
            coverMenu: () => [{label:"play"}]
            clearCover: () => Nav.removeArtwork({album:"one"})
        }
    }
    function test_detail_data() { return styles }
    function test_detail(data) {
        Theme.forced = data.tag
        const hero = createTemporaryObject(heroFactory, test)
        const hit = findChild(hero, "heroCover")
        const remove = findChild(hero, "removeArtwork")
        verify(!remove.visible)
        load(hit.parent)
        click(hit, hit.width / 2, hit.height / 2, true)
        verify(remove.visible)
        hero.round = true
        click(hit, 20, 20, false)
        hero.clearCover = null
        verify(!remove.visible)
    }
    function test_name() {
        compare(Nav.imageFileName("  ./?"), Api.t("mac_artwork") + ".png")
        compare(Nav.imageFileName("海".repeat(90)), "海".repeat(66) + ".png")
        compare(Nav.imageMenu(null, "Missing").length, 0)
    }
}
