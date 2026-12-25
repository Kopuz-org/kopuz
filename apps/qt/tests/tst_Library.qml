import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Library"
    width: 1080
    height: 720
    visible: true
    when: windowShown
    Component { id: library; LibraryPage { anchors.fill: parent } }
    Component { id: filters; LibraryFilters { width: test.width } }

    function init() {
        Api.waiting = []
        Nav.section = "library"
        Nav.libraryTab = "songs"
        Nav.libraryFilters = {}
        Nav.previousSections = []
        Nav.ahead = []
        Nav.trail = []
        Nav.depth = 1
        UiPrefs.load([])
        Store.activeSource = { id: "local", authenticated: true }
        Store.capabilities = { scanFolders: true }
        Store.network = {}
        Store.automaticSyncs = {}
    }

    function test_filter_history() {
        const bar = createTemporaryObject(filters, test)
        const field = findChild(bar, "libraryFilter")
        field.text = "  Band  "
        compare(Nav.libraryFilters.search, undefined)
        tryCompare(bar, "search", "Band")
        compare(Nav.previousSections.length, 0)
        bar.update("genre", "Folk")
        bar.update("decade", 1990)
        bar.update("downloaded", true)
        bar.update("favorite", true)
        compare(bar.trackFilter, { search: "Band", genre: "Folk", yearFrom: 1990, yearTo: 1999, favorite: true, downloaded: true })
        compare(bar.common, { search: "Band", genre: "Folk", yearFrom: 1990, yearTo: 1999 })
        Nav.back()
        verify(!bar.trackFilter.favorite)
        Nav.forward()
        verify(bar.trackFilter.favorite)
        bar.clear()
        compare(bar.trackFilter, {})
        compare(field.text, "")
        Nav.back()
        compare(field.text, "Band")
        compare(bar.title("folder", "C:\\Music\\Soul\\"), "Soul")
        bar.options("genre", ["Jazz"])[0].action()
        verify(!bar.trackFilter.genre)
    }

    function test_views_data() {
        return [{ tag: "kopuz", look: "kopuz" }, { tag: "material", look: "material" }]
    }
    function test_views(data) {
        Theme.forced = data.look
        const page = createTemporaryObject(library, test)
        verify(page)
        page.cycle(1)
        compare(page.tab, "albums")
        page.cycle(-1)
        compare(page.tab, "songs")
        page.sortMenu().find(item => item.label === "duration").action()
        compare(page.songFilter.sortFields[0].field, "TRACK_SORT_FIELD_DURATION")
        page.sortMenu().find(item => item.label === "sort_descending").action()
        verify(page.songFilter.reverse)
        Nav.libraryView("favorites", {})
        verify(page.songFilter.favorite)
        compare(page.songFilter.sort, "TRACK_SORT_UNSPECIFIED")
        compare(page.empty.title, "no_favorites")
        Store.capabilities = { favoritesPlaylist: "radio", favoritesSync: "FAVORITES_SYNC_PAGINATED" }
        compare(page.syncKind, "JOB_KIND_FAVORITES_SYNC")
        Store.jobs = { first: { kind: page.syncKind, current: 1, total: 3 } }
        compare(page.job.current, 1)
        Store.jobs = {}
        page.play(0, true)
        const request = Api.waiting.filter(call => call.name === "SetQueue").pop().request
        verify(request.shuffle && request.context.filter.favorite)
        const radio = findChild(page, "favoritesRadio")
        verify(radio.visible)
        radio.clicked()
        compare(Api.waiting.filter(call => call.name === "SetQueue").pop().request.context.playlistRadio.id, "radio")
        Store.activeSource = { anonymous: true }
        compare(page.empty.title, "source_anon_favorites")
        Store.activeSource = { authenticated: false }
        compare(page.empty.title, "library_empty_signed_out")
        Store.network = { offlineMode: "OFFLINE_MODE_REQUESTED" }
        compare(page.empty.title, "library_empty_offline")
        Nav.libraryView("songs", {})
        Store.network = {}
        Store.activeSource = { id: "remote", authenticated: true }
        Store.capabilities = { sync: true }
        Store.syncOnce("JOB_KIND_LIBRARY_SYNC")
        Store.syncOnce("JOB_KIND_LIBRARY_SYNC")
        compare(Api.waiting.filter(call => call.name === "StartJob").length, 1)
        Store.capabilities = { sync: true, albums: "ALBUM_PRESENTATION_REMOTE" }
        Nav.libraryView("playlists", {})
        compare(page.syncKind, "JOB_KIND_PLAYLIST_SYNC")
        compare(Api.waiting.filter(call => call.name === "StartJob").pop().request.kind, "JOB_KIND_PLAYLIST_SYNC")
    }
}
