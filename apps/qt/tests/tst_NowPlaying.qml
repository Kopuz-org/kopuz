import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "NowPlaying"
    visible: true
    when: windowShown
    width: 1200
    height: 1100
    Component { id: sheet; NowPlaying { width: 1200; height: 760 } }
    function init() {
        Store.configView = { config: { reduceAnimations: true } }
        Store.track = { key: "t", title: "Long title ".repeat(20), album: "Night", albumId: "album",
            artist: "Clouds", credits: [{ key: "a", name: "Clouds" }], bitrate: 192, durationMs: 200000 }
        Store.queueContext = { playlist: { id: "p" } }
        Store.playlists = [{ id: "p", name: "Weekend" }]
        Store.capabilities = { dontRecommend: true }
        Store.favorites = {}
        Plugins.panels = []
        UiPrefs.load([])
        Nav.nowPlaying = true
        Api.waiting = []
    }
    function cleanup() {
        Nav.nowPlaying = false
        Plugins.panels = []
        Store.track = null
    }
    function test_layout_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_layout(data) {
        Theme.forced = data.tag
        const player = createTemporaryObject(sheet, test)
        const stage = findChild(player, "sheetStage")
        const panel = findChild(player, "sheetPanel")
        const volume = findChild(player, "sheetVolume")
        const cover = findChild(player, "sheetCover")
        for (const [w, h] of [[1200, 760], [760, 560], [760, 1060]]) {
            player.width = w
            player.height = h
            wait(30)
            verify(cover.width > 0)
            const artist = findChild(player, "sheetArtist")
            tryVerify(() => artist.mapToItem(stage, artist.width, 0).x > stage.width * 0.3)
            tryVerify(() => findChild(player, "sheetSeek").height < Theme.toolbarButton * 2)
            verify(volume.visible)
            tryVerify(() => volume.y + volume.height <= stage.height + 1)
            compare(player.stacked, h > w * 1.2)
            tryVerify(() => player.stacked ? stage.y + stage.height < panel.y : stage.x + stage.width < panel.x)
        }
        compare(findChild(player, "sheetTitle").maximumLineCount, 2)
        compare(player.stats, "bitrate_kbps")
        verify(findChild(player, "sheetOrigin").text.includes("Weekend"))
        verify(!findChild(player, "sheetDislike").disabled)
        Store.favorites = { t: true }
        verify(findChild(player, "sheetDislike").disabled)
        verify(player.menu().some(action => action.icon === "unfold"))
        verify(player.menu().some(action => action.icon === "timer"))
        compare(player.menu().some(action => action.label === "player_on_other_display"), Application.screens.length > 1)
        findChild(player, "foldPanel").clicked()
        tryVerify(() => !panel.visible)
        verify(UiPrefs.values.sheetFolded)
        findChild(player, "revealPanel").clicked()
        tryVerify(() => panel.visible)
        Nav.togglePane("queue")
        compare(player.side, "queue")
        verify(Nav.playerPaneOpen("queue"))
        Plugins.panels = [{ plugin: "plugin", id: "panel", title: "Notes", places: ["PANEL_PLACE_NOW_PLAYING"] }]
        const tabs = findChild(panel, "dockTabs")
        tabs.chosen(tabs.options[2].value)
        compare(player.side, "panels")
        tryVerify(() => Api.waiting.some(call => call.name === "RenderPluginPanel" && call.request.trackKey === "t"))
        Plugins.panels = []
        compare(player.side, "queue")
        Store.configView = { config: { fullscreenUsePlayerBar: true } }
        verify(!volume.visible)
        Store.track = { key: "new", title: "Next" }
        compare(findChild(player, "sheetTitle").text, "Next")
    }

    function test_multiple_credited_artist_links() {
        Nav.trail = []
        Nav.nowPlaying = true
        Store.capabilities = { artists: "ARTIST_PRESENTATION_LOCAL" }
        Store.track = {
            key: "collab",
            title: "Duet",
            album: "Split",
            albumId: "alb",
            artist: "First, Second",
            credits: [
                { key: "art-1", name: "First" },
                { key: "art-2", name: "Second" }
            ],
            durationMs: 180000
        }
        const player = createTemporaryObject(sheet, test)
        waitForRendering(player)
        const artistRow = findChild(player, "sheetArtist")
        verify(!!artistRow)
        compare(artistRow.text, "First, Second")
        const secondLink = findChild(artistRow, "artistLink.1")
        verify(!!secondLink)
        mouseClick(secondLink)
        verify(!Nav.nowPlaying)
        compare(Nav.trail.length, 1)
        compare(Nav.trail[0].page, "ArtistPage")
        compare(Nav.trail[0].properties.artistKey, "art-2")
        compare(Nav.trail[0].properties.name, "Second")

        const entries = Nav.trackMenu(Store.track)
        const goArtist = entries.find(e => e.label === "go_to_artist")
        verify(!!goArtist && !!goArtist.submenu)
    }
}
