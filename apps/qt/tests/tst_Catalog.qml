import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Catalog"
    width: 1100
    height: 720
    visible: true
    when: windowShown
    Component { id: catalog; CatalogPage { anchors.fill: parent; itemId: "root"; kind: "CATALOG_ITEM_PAGE" } }
    Component { id: tile; CatalogTile { width: 180; modelData: test.album } }
    SignalSpy { id: confirm; target: Nav; signalName: "promptRequested" }
    SignalSpy { id: edit; target: Nav; signalName: "detailsRequested" }
    readonly property var album: ({ id: "a", title: "Test", kind: "CATALOG_ITEM_ALBUM" })
    readonly property var song: ({ key: "t", title: "Song", artist: "Artist" })
    readonly property var chip: ({ id: "new", label: "New" })
    readonly property var shelf: ({ title: "Recent", items: [album], continuation: "more" })

    function init() {
        Store.activeSource = { id: "one", name: "Music" }
        Store.capabilities = { playlistDetails: true, playlists: "PLAYLIST_CAPABILITY_REORDER" }
        Store.favorites = {}
        Store.marks = {}
        Nav.trail = []
        CatalogCache.clear()
        Api.waiting = []
        confirm.clear()
        edit.clear()
    }

    function last(name = "GetCatalogDetail") {
        const call = Api.waiting.filter(item => item.name === name).pop()
        verify(!!call, name)
        return call
    }

    function test_remoteAlbum_data() { return test_chips_data() }
    function test_remoteAlbum(data) {
        Theme.forced = data.tag
        const previous = test.height
        try {
            test.height = Theme.albumSplitHeight
            const page = createTemporaryObject(catalog, test, {kind:"CATALOG_ITEM_ALBUM"})
            last().done({ title:"Dusk", subtitle:"Duo", year:"2010", artistKey:"a",
                tracks: [Object.assign({},song,{durationMs:120000}), Object.assign({},song,{durationMs:90000})] })
            const hero = findChild(page, "catalogHero")
            tryVerify(() => page.split && hero.stacked && hero.visible)
            compare(hero.title, "Dusk")
            compare(hero.subtitle, "Duo")
            compare(hero.detail, Api.joined(["2010", "showcase_song_count", "3:30"]))
            verify(!!hero.openSubtitle)
            const cover = findChild(hero, "heroCover")
            tryCompare(cover, "width", 300)
            tryVerify(() => hero.width < page.width / 2)
            test.height = Theme.albumSplitHeight - 1
            tryVerify(() => !page.split && !hero.stacked && hero.visible)
            tryCompare(hero, "width", page.width)
            test.height = Theme.albumSplitHeight
            tryVerify(() => page.split)
            test.width = Theme.albumSplitWidth - 1
            tryVerify(() => !page.split && hero.visible)
            tryCompare(hero, "width", page.width)
            test.width = Theme.albumSplitWidth
            tryVerify(() => page.split && hero.visible)
        } finally {
            test.height = previous
            test.width = 1100
        }
    }

    function test_chips_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_chips(data) {
        Theme.forced = data.tag
        const page = createTemporaryObject(catalog, test)
        last().done({ title: "Root", shelves: [shelf], chips: [chip] })
        tryVerify(() => findChild(page, "catalogCarousel")?.visible)
        page.pick(chip)
        const late = last()
        compare(late.request.id, "new")
        compare(page.heading, "Root")
        verify(page.loading)
        page.pick(chip)
        compare(page.showing, "root")
        verify(!page.loading)
        late.done({ title: "Filtered" })
        compare(page.heading, "Root")
        page.pick(chip)
        compare(page.heading, "Filtered")
        verify(page.empty)
    }

    function test_scrollPaging() {
        const page = createTemporaryObject(catalog, test)
        last().done({ title: "Recent", tracks: Array(24).fill(song), shelves: [shelf] })
        tryVerify(() => page.contentHeight > page.height)
        page.contentY = page.contentHeight - page.height
        tryCompare(page, "paging", 0)
        compare(last().request.continuation, "more")
        last().done({ shelves: [{ items: [album] }] })
        compare(page.shelves[0].items.length, 2)
    }

    function test_paging() {
        const page = createTemporaryObject(catalog, test)
        last().done({ title: "Recent", shelves: [shelf], continuation: "next" })
        page.more(-1)
        compare(last().request.continuation, "next")
        last().fail({ message: "offline" })
        compare(page.stalled, -1)
        page.more(-1)
        last().done({ tracks: [song] })
        compare(page.tracks.length, 1)
        page.more(0)
        compare(last().request.continuation, "more")
        last().done({ shelves: [{ items: [album] }] })
        compare(page.shelves[0].items.length, 2)
        const reopened = createTemporaryObject(catalog, test)
        compare(reopened.shelves[0].items.length, 2)
        compare(reopened.tracks[0].title, "Song")
    }

    function test_fallback() {
        const page = createTemporaryObject(catalog, test, { kind: "CATALOG_ITEM_PLAYLIST" })
        last().fail({ code: 5 })
        compare(last().request.kind, "CATALOG_ITEM_ALBUM")
        last().fail({ code: 9, message: "Sign in" })
        verify(page.signIn && !page.loading)
        page.load(true)
        last().fail({ code: 5 })
        last().done({ kind: "CATALOG_ITEM_ALBUM", tracks: [song] })
        verify(!page.failure)
        compare(page.playContext.album.id, "root")
    }

    function test_cache() {
        for (let i = 0; i < 65; ++i)
            CatalogCache.put("CATALOG_ITEM_PAGE", String(i), { title: String(i) })
        compare(CatalogCache.pages.size, 64)
        verify(!CatalogCache.pages.has("CATALOG_ITEM_PAGE:0"))
        CatalogCache.put("CATALOG_ITEM_PAGE", "root", { title: "Old" }, Date.now() - 600001)
        const page = createTemporaryObject(catalog, test)
        const held = last()
        verify(page.loading)
        compare(page.heading, "Old")
        Store.activeSource = { id: "two" }
        held.done({ title: "Old response" })
        compare(CatalogCache.pages.size, 0)
        tryVerify(() => last() !== held)
        last().done({ title: "New response" })
        compare(page.heading, "New response")

        CatalogCache.clear()
        CatalogCache.put("CATALOG_ITEM_PAGE", "auth", { title: "Before" })
        Store.activeSource = { id: "two", authenticated: false, state: "SOURCE_STATE_ONLINE" }
        compare(CatalogCache.pages.size, 1)
        Store.activeSource = { id: "two", authenticated: false, state: "SOURCE_STATE_CHECKING" }
        compare(CatalogCache.pages.size, 1)
        Store.activeSource = { id: "two", authenticated: true, state: "SOURCE_STATE_ONLINE" }
        compare(CatalogCache.pages.size, 0)
        CatalogCache.put("CATALOG_ITEM_PAGE", "auth", { title: "Signed in" })
        Store.activeSource = { id: "two", authenticated: true, state: "SOURCE_STATE_AUTH_EXPIRED" }
        compare(CatalogCache.pages.size, 0)
        CatalogCache.put("CATALOG_ITEM_PAGE", "auth", { title: "Acct A" })
        Store.activeSource = { id: "two", authenticated: true, state: "SOURCE_STATE_ONLINE", detail: "acct-b" }
        compare(CatalogCache.pages.size, 0)
    }

    function test_prefetch() {
        const card = createTemporaryObject(tile, test)
        mouseMove(card, 75, 75)
        tryVerify(() => Api.waiting.some(item => item.name === "GetCatalogDetail"), 1200)
        Store.playCatalog(album)
        compare(Api.waiting.filter(item => item.name === "GetCatalogDetail").length, 1)
        last().done({ tracks: [song] })
        compare(last("SetQueue").request.context.tracks.keys, ["t"])
    }

    function test_edits() {
        const owned = { id: "p", title: "Owned", privacy: "PLAYLIST_PRIVACY_PRIVATE" }
        const saved = { id: "q", title: "Saved", actions: { saveRef: "s", saved: true } }
        Store.mark("details:p", { description: "Updated" })
        Nav.catalogPlaylistMenu(owned)[0].action()
        compare(edit.signalArguments[0][0].description, "Updated")
        Nav.catalogPlaylistMenu(owned)[1].action()
        verify(!Api.waiting.length)
        confirm.signalArguments[0][0].done()
        compare(last("DeletePlaylist").request.id, "p")
        Nav.open("CatalogPage", { kind: "CATALOG_ITEM_PLAYLIST", itemId: "q" })
        Nav.depth = 2
        compare(Nav.catalogPlaylistMenu(saved).length, 1)
        Nav.catalogPlaylistMenu(saved)[0].action()
        confirm.signalArguments[1][0].done()
        compare(last("Save").request, { itemRef: "s", saved: false })
        compare(Nav.trail.length, 1)
        last("Save").done({})
        compare(Nav.trail.length, 0)
        compare(Nav.catalogPlaylistMenu(saved).length, 0)
    }

    Component { id: details; PlaylistDetailsDialog {} }
    function test_details_data() { return test_chips_data() }
    function test_details(data) {
        Theme.forced = data.tag
        const dialog = createTemporaryObject(details, test)
        const item = {id:"p",name:"Flowers",privacy:"PLAYLIST_PRIVACY_PRIVATE"}
        dialog.start(item)
        tryCompare(dialog, "opened", true)
        const field = findChild(dialog.contentItem,"playlistDescription")
        field.text = "First\nSecond"
        dialog.save()
        const call = last("RenamePlaylist")
        compare(call.request.description, field.text)
        call.done({})
        tryCompare(dialog, "visible", false)
        dialog.start(item)
        compare(field.text, "First\nSecond")
        dialog.save()
        compare(Api.waiting.filter(c => c.name === "RenamePlaylist").length, 1)
        tryCompare(dialog, "visible", false)
        dialog.start({ id: "sidebar", name: "Road" })
        findChild(dialog.contentItem, "playlistName").text = "Road trip"
        dialog.save()
        compare(last("RenamePlaylist").request, { id: "sidebar", name: "Road trip" })
        last("RenamePlaylist").done({})
        tryCompare(dialog, "visible", false)
        dialog.start({ id: "noprivacy", name: "Notes", description: "Old notes" })
        findChild(dialog.contentItem, "playlistDescription").text = ""
        dialog.save()
        compare(last("RenamePlaylist").request, { id: "noprivacy", name: "Notes", description: "" })
        dialog.start({ id: "other", name: "Other" })
        last("RenamePlaylist").done({})
        verify(dialog.visible)
        dialog.close()
    }
    function test_tile_menu() {
        const card = createTemporaryObject(tile, test)
        verify(!card.hasMenu)
        compare(Nav.catalogMenu(card.modelData, false), [])
        Store.capabilities = {save:true}
        card.modelData = Object.assign({}, album, {actions:{saveRef:"a"}})
        verify(card.hasMenu)
        compare(Nav.catalogMenu(card.modelData, false)[0].label, "catalog_save")
    }
    function test_marks() {
        const refs = { rateRef: "t", rating: "RATING_NONE", followRef: "f", saveRef: "s" }
        Store.noteSongs([{ items: [{ track: song, actions: refs }] }])
        Store.rateItem("t", "RATING_LIKE")
        Store.saveItem("s", true)
        Store.followArtist("f", true)
        Store.removeHistory("h")
        compare(Store.marked(refs), refs)
        verify(!Store.removedHistory.has("h"))
        for (const name of ["Save", "Follow", "Rate", "RemoveFromHistory"])
            last(name).done({})
        last("GetFavorites").done({ refs: ["t"] })
        verify(Store.isFavorite("t"))
        verify(Store.marked(refs).saved && Store.marked(refs).followed && Store.removedHistory.has("h"))
        Store.setFavorite("t", false)
        last("SetFavorite").done({})
        compare(Store.marked(refs).rating, "RATING_NONE")
    }
}
