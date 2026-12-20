pragma ComponentBehavior: Bound
import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Sectioned"
    width: 1200
    height: 720
    visible: true
    when: windowShown
    Component { id: sidebar; KopuzSidebar { width:220; height:400 } }
    Component { id: app; Main {} }

    function init() {
        Daemon.page = "nosetup,nav:left,home"
        Daemon.connected = true
        Theme.forced = ""
        Store.configView = {config:{uiStyle:"UI_STYLE_VAXRY", reduceAnimations:true}}
        Store.capabilities = {discover:true}
        Store.setMaterialTopBar(false)
        UiPrefs.load([])
        Nav.position = "top"
        Nav.section = "home"
        Nav.trail = []
        Nav.pane = ""
        Nav.previousSections = []
        Nav.sidebarHidden = false
    }
    function cleanup() {
        Daemon.connected = false
        Daemon.page = ""
        Store.configView = {config:{}}
        Api.waiting = []
        Theme.forced = ""
        UiPrefs.load([])
    }
    function test_facet() {
        const view = createTemporaryObject(sidebar,test)
        verify(Theme.sectioned && !Theme.material)
        verify(Nav.railVisible && !Nav.hasBar)
        compare(Nav.position,"top")
        const strip = findChild(view,"sidebarDestinations")
        strip.forceActiveFocus()
        tryVerify(() => findChild(strip,"nav.home").focusTarget.activeFocus)
        for (let i=0; i<4; ++i) keyClick(Qt.Key_Down)
        verify(findChild(strip,"nav.albums").focusTarget.activeFocus)
        keyClick(Qt.Key_Return)
        compare(Nav.libraryTab,"albums")
        Nav.open("ArtistPage",{artistKey:"a"})
        verify(Nav.selected("artists") && !Nav.selected("albums"))
        Nav.open("PlaylistPage",{playlistId:"b"})
        verify(Nav.selected("playlists"))
        Nav.go("home")
        Nav.open("AlbumPage",{albumId:"c"})
        verify(Nav.selected("home"))
        compare(UiPrefs.playerHeight(1300),64)
        Store.configView = {config:{uiStyle:"UI_STYLE_NORMAL"}}
        verify(!Theme.sectioned && Nav.hasBar && !Nav.railVisible)
        verify(UiPrefs.playerHeight(1300) > 64)
    }
    function test_direction_data() {
        return [{tag:"kopuz"},{tag:"material"},{tag:"vaxry"}]
    }
    function test_direction(data) {
        Theme.forced = data.tag
        UiPrefs.saved = Object.assign({},UiPrefs.defaults,{panel:false,queueSide:"right",tipsClosed:true})
        const win = createTemporaryObject(app,test)
        win.width = 1480
        Nav.pane = "queue"
        const rail = findChild(win.contentItem,Theme.material ? "navigationRail" : "navigationSidebar")
        const page = findChild(win.contentItem,"pageSurface")
        const queue = findChild(win.contentItem,"dockSurface.queue")
        function left(a,b) { return a.mapToItem(win.contentItem,0,0).x < b.mapToItem(win.contentItem,0,0).x }
        tryVerify(() => rail.visible && left(rail,page) && left(page,queue))
        for (const language of ["ar","he"]) {
            Store.configView = {config:{language,reduceAnimations:true}}
            tryVerify(() => left(queue,page) && left(page,rail))
        }
        Store.configView = {config:{language:"en",reduceAnimations:true}}
        tryVerify(() => left(rail,page) && left(page,queue))
    }
}
