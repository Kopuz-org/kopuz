import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Home"
    width: 1080
    height: 780
    visible: true
    when: windowShown
    Component { id: home; HomePage { anchors.fill: parent } }
    readonly property var albums: Array.from({ length: 32 }, (_, i) =>
        ({ id: "a" + i, title: "Record " + i, genre: "Jazz", artist: "Group", year: 2000 + i }))
    readonly property var tracks: [
        { key: "t", title: "One", artist: "Solo", albumId: "a1", uid: "u", credits: [{ key: "g1", name: "Solo" }] },
        { key: "t2", title: "Two", artist: "Solo", albumId: "a1", uid: "v", credits: [{ key: "g1", name: "Solo" }] },
        { key: "t3", title: "Three", artist: "Group", uid: "w", credits: [{ key: "g2", name: "Group" }] }
    ]
    SignalSpy { id: prompt; target: Nav; signalName: "promptRequested" }
    Component { id: quickDial; QuickDial { width: 900 } }
    function test_dial_keys() {
        const dial = createTemporaryObject(quickDial, test, { items: Array.from({ length: 30 }, (_, at) => ({
            kind: "album", title: "Album " + at, item: { id: "d" + at, title: "Album " + at } })) })
        waitForRendering(dial)
        const label = () => test.Window.activeFocusItem?.label
        verify(dial.focusTile(0))
        compare(label(), "Album 0")
        keyClick(Qt.Key_Right)
        compare(label(), "Album 1")
        keyClick(Qt.Key_Left)
        keyClick(Qt.Key_Left)
        compare(label(), "Album 0")
        verify(dial.focusTile(dial.perPage))
        compare(label(), "Album " + dial.perPage)
        compare(dial.currentPage, 1)
    }
    function init() {
        Store.network = {}
        Store.downloads = new Set()
        Store.activeSource = { id: "primary" }
        Store.capabilities = { completePlayHistory: true, trackRadio: true }
        Store.track = null
        Store.favorites = {}
        Store.playlists = [{ id: "p", name: "Playlist", trackKeys: ["t"] }]
        Store.configView = { config: { reduceAnimations: true } }
        UiPrefs.load([])
        Nav.trail = []
        CatalogCache.clear()
        Api.waiting = []
        prompt.clear()
    }
    function last(method) { return Api.waiting.filter(call => call.name === method).pop() }
    function open() {
        const page = createTemporaryObject(home, test)
        tryVerify(() => !!last("GetStats"))
        return page
    }
    function fill() {
        last("GetRecentTracks").done({ items: tracks })
        last("GetAlbums").done({ albums, total: albums.length })
        last("GetRecentlyAddedAlbums").done({ albums })
        last("GetTopGenre").done({ genre: "Jazz" })
        last("GetTracks").done({ items: tracks })
        last("GetStats").done({ listenCounts: { u: 7, v: 5, w: 10 } })
        last("GetArtists").done({ artists: [] })
        if (last("GetQuickDial")) last("GetQuickDial").done({ items: [] })
    }
    Component { id: hero; HomeHero { width: 720; height: 300; album: test.albums[0] } }
    function test_heroUsesCurrentImageColors() {
        const banner = createTemporaryObject(hero, test)
        const cover = findChild(banner, "heroCover")
        UiPrefs.set("heroImage", Api.localPath(Qt.resolvedUrl("../assets/logo.png")))
        tryVerify(() => cover.ready)
        tryVerify(() => banner.request < 0)
        const request = banner.request
        Daemon.imageSeedRead(request, "#357abb")
        compare(banner.seed, "#357abb")
        UiPrefs.set("heroImage", "")
        tryCompare(banner, "request", 0)
        Daemon.imageSeedRead(request, "#ff0000")
        compare(banner.seed, "")
    }
    function test_heroContrast_data() {
        return ["kopuz","material"].reduce((rows, style) => rows.concat(["light","dark"].map(mode =>
            ({tag:style + mode, style, mode}))), [])
    }
    function test_heroContrast(data) {
        Theme.forced = data.style
        UiPrefs.saved = Object.assign({}, UiPrefs.values, {appearance:data.mode, themeSource:"desktop"})
        const banner = createTemporaryObject(hero, test)
        const cover = findChild(banner,"heroCover")
        const title = findChild(banner,"heroTitle")
        compare(cover.width, cover.height)
        verify(cover.x + cover.width < title.mapToItem(banner, 0, 0).x)
        banner.seed = "#679dec"
        verify(Theme.contrast(banner.ink, banner.ground) >= 7)
        const button = findChild(banner,"heroPlay")
        verify(Theme.contrast(button.filledColor, banner.ground) >= 4.5)
        verify(Theme.contrast(button.content, button.filledColor) >= 4.5)
        banner.width = 340
        const compact = findChild(banner,"heroCompactPlay")
        verify(compact.visible)
        verify(Theme.contrast(compact.iconColor, compact.filledColor) >= 4.5)
        verify(cover.x + cover.width < title.mapToItem(banner, 0, 0).x)
        if (cover.software) {
            cover.source = Qt.resolvedUrl("../assets/logo.png")
            tryCompare(cover, "ready", true)
            waitForRendering(banner)
            const frame = grabImage(banner)
            for (const x of [0, frame.width - 1])
                for (const y of [0, frame.height - 1])
                    compare(frame.pixel(x,y), Theme.surface)
        }
    }
    function test_browse_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_browse(data) {
        Theme.forced = data.tag
        const page = open()
        fill()
        const lib = page.library
        compare(lib.artists.map(row => row.count), [12, 10])
        compare(lib.jump.length, 2)
        compare(lib.jump[1].key, "t3")
        compare(lib.lead.artist, "Group")
        compare(lib.listen.length, 10)
        compare(lib.releases[0].year, 2031)
        compare(lib.made.length, 18)
        tryVerify(() => !!last("GetForYou"))
        last("GetForYou").done({ mix: { items: tracks } })
        tryVerify(() => !!findChild(page, "heroHeart"))
        const heart = findChild(page, "heroHeart")
        verify(heart.disabled)
        last("GetAlbumTracks").done({ items: tracks.slice(0, 2), total: 2 })
        verify(!heart.disabled)
        heart.clicked()
        verify(Store.isFavorite("t") && Store.isFavorite("t2"))
        heart.clicked()
        verify(!Store.isFavorite("t") && !Store.isFavorite("t2"))
        Store.track = tracks[0]
        verify(!page.resume)
        Store.track = tracks[2]
        verify(page.resume)
        Store.playing = true
        verify(!page.resume)
        Store.playing = false
        verify(page.resume)
        const list = findChild(findChild(page, "home.listen"), "shelfViewport")
        waitForRendering(page)
        verify(page.contentHeight > page.height)
        list.forceActiveFocus()
        keyClick(Qt.Key_Right)
        compare(list.currentIndex, 1)
        for (let i = 1; i < list.count; ++i) keyClick(Qt.Key_Right)
        compare(list.currentIndex, list.count - 1)
        tryVerify(() => list.contentX > 0)
        keyClick(Qt.Key_Return)
        verify(Nav.trail.length > 0)
        const held = list.contentX
        UiPrefs.set("listenLayout", "list")
        wait(10)
        UiPrefs.set("listenLayout", "cards")
        const again = findChild(findChild(page, "home.listen"), "shelfViewport")
        tryCompare(again, "contentX", held, 500)
        lib.askMix(true)
        last("RefreshForYou").fail({ message: "offline" })
        compare(lib.mixError, "offline")
    }
    function test_shortWindow_data() { return test_browse_data() }
    function test_shortWindow(data) {
        Theme.forced = data.tag
        compare(UiPrefs.home[0].id, "hero")
        const page = open()
        fill()
        page.anchors.fill = undefined
        page.width = 600
        page.height = 286
        const play = findChild(page, "heroPlay")
        tryVerify(() => play.visible && play.width > 0 && play.mapToItem(page, 0, play.height).y < page.height)
        compare(UiPrefs.values.homeHeroHeight, 260)
    }
    function test_edit_data() { return test_browse_data() }
    function test_edit(data) {
        Theme.forced = data.tag
        const page = open()
        fill()
        findChild(page, "customizeHome").clicked()
        verify(page.editing && page.activeFocus)
        const grip = findChild(page, "heroGrip")
        tryVerify(() => grip.visible && grip.width > 0)
        waitForRendering(page)
        page.contentY += grip.mapToItem(page, 0, 0).y - page.height / 2
        waitForRendering(page)
        mouseDrag(grip, grip.width / 2, grip.height / 2, 0, 50)
        verify(UiPrefs.values.homeHeroHeight > UiPrefs.defaults.homeHeroHeight)
        compare(UiPrefs.heroHeight(-1), 220)
        compare(UiPrefs.heroHeight(900), 800)
        UiPrefs.move(UiPrefs.homeOrderKey, UiPrefs.home, UiPrefs.home.findIndex(row => row.id === "jump"), 0)
        UiPrefs.show(UiPrefs.homeHiddenKey, "mix", false)
        UiPrefs.set("listenLayout", "list")
        compare(UiPrefs.home[0].id, "jump")
        verify(findChild(page, "home.listen").listed)
        keyClick(Qt.Key_Escape)
        verify(!page.editing)
        Store.capabilities = { discover: true, pages: [{ id: "feed" }] }
        compare(UiPrefs.home[0].id, "hero")
        verify(!UiPrefs.hidden.includes("dial"))
        UiPrefs.show(UiPrefs.homeHiddenKey, "catalog", false)
        UiPrefs.resetHome()
        compare(prompt.count, 1)
        verify(UiPrefs.hidden.includes("catalog"))
        prompt.signalArguments[0][0].done()
        verify(!UiPrefs.hidden.includes("catalog"))
        Store.capabilities = { completePlayHistory: true }
        compare(UiPrefs.home[0].id, "jump")
        verify(UiPrefs.hidden.includes("mix"))
    }
    function test_offlineAndEmpty() {
        Store.network = { offlineMode: "OFFLINE_MODE_REQUESTED" }
        const page = open()
        verify(!last("GetForYou"))
        compare(page.library.lists.length, 0)
        Store.downloads = new Set(["t"])
        compare(page.library.lists[0].id, "p")
        Store.downloads = new Set()
        for (const call of Api.waiting.slice()) {
            if (call.name === "GetAlbums") call.fail({ message: "no library" })
            else if (call.name.startsWith("Get")) call.done({})
        }
        tryVerify(() => page.empty)
        compare(page.library.failure, "no library")
        page.library.read()
        fill()
        tryVerify(() => !page.empty)
    }

    function test_mixOnlyWhenVisible() {
        UiPrefs.set("homeOrder", ["added", "listen", "releases", "mix"])
        const page = open()
        fill()
        waitForRendering(page)
        const row = findChild(page, "home.mix")
        verify(row.y > page.height)
        verify(!last("GetForYou"))
        page.contentY = row.y
        tryVerify(() => !!last("GetForYou"))
        last("GetForYou").done({ unavailable: "FOR_YOU_UNAVAILABLE_NO_LIKES" })
        verify(!row.visible)
    }

    function test_feed() {
        Store.capabilities = { discover: true, pages: [{ id: "feed" }] }
        const page = createTemporaryObject(home, test)
        tryVerify(() => !!last("GetCatalogDetail"))
        verify(!last("GetAlbums"))
        verify(!last("GetArtists"))
        verify(!last("GetStats"))
        verify(!last("GetForYou"))
        const chip = { id: "jazz", label: "Jazz" }
        last("GetCatalogDetail").done({ chips: [chip], shelves: [{ items: [{ id: "a", title: "Album" }] }] })
        compare(page.chipsAt, "dial")
        page.library.feed(chip)
        compare(last("GetCatalogDetail").request.id, "jazz")
        last("GetCatalogDetail").done({ shelves: [] })
        compare(page.library.chips.length, 1)
        page.library.feed(chip)
        compare(page.library.catalog.length, 1)
    }

    function test_dial_random_and_artist() {
        const items = Array.from({ length: 12 }, (_, at) => ({
            kind: "album", title: "Album " + at, item: { id: "d" + at, title: "Album " + at }
        }))
        const dial = createTemporaryObject(quickDial, test, { items })
        waitForRendering(dial)
        verify(!dial.showRandom)
        compare(dial.tiles.length, items.length)
        UiPrefs.set("quickDialRandom", true)
        verify(dial.showRandom)
        compare(dial.tiles.length, items.length + 1)
        compare(dial.tiles[dial.perPage - 1].kind, "random")
        compare(dial.tiles[dial.perPage - 1].title, Api.t("shuffle"))
        UiPrefs.set("quickDialRandom", false)
        verify(!dial.showRandom)
        Store.capabilities = { pages: [{ id: "FEmusic_history", label: { value: "catalog_page_history" } }] }
        verify(dial.hasCatalogHistory)
        verify(dial.showRandom)
        compare(dial.tiles[dial.perPage - 1].kind, "random")
        Api.waiting = []
        dial.playRandom()
        verify(!!last("SetQueue"))
        Store.capabilities = { randomPlaylist: "mix:random" }
        verify(!dial.hasCatalogHistory)
        verify(dial.showRandom)
        Api.waiting = []
        dial.playRandom()
        compare(last("SetQueue").request.context, { playlistRadio: { id: "mix:random" } })
        Api.waiting = []
        dial.playEntry({ kind: "artist", title: "Solo", item: { key: "art-1", name: "Solo" } })
        compare(last("SetQueue").request.context, { artistKey: "art-1" })
        Api.waiting = []
        dial.playEntry({ kind: "pin", title: "Pinned Artist", item: { kind: "artist", id: "art-2", title: "Pinned Artist" } })
        compare(last("SetQueue").request.context, { artistKey: "art-2" })
    }

    function test_hero_neutral_when_accent_and_ambient_off() {
        Theme.forced = "kopuz"
        UiPrefs.set("accent", "off")
        UiPrefs.set("ambient", "off")
        const banner = createTemporaryObject(hero, test)
        verify(!banner.tinted)
        verify(!findChild(banner, "heroTint").visible)
        compare(banner.ground, Theme.surfaceContainerLow)
        UiPrefs.set("accent", "on")
        verify(banner.tinted)
        verify(findChild(banner, "heroTint").visible)
    }
}
