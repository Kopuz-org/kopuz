import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Navigation"
    width: 1200
    height: 720
    visible: true
    when: windowShown
    Component { id: top; TopBar { width:test.width } }
    Component { id: left; KopuzSidebar { width:220; height:test.height } }
    Component { id: rail; NavRail { height:test.height } }
    SignalSpy { id: refresh; target:Store; signalName:"pagesRefreshed" }
    function init() {
        Store.configView = {config:{reduceAnimations:true}}
        Store.capabilities = {discover:true}
        Store.materialTopBar = false
        UiPrefs.load([])
        Nav.position = "top"
        Nav.section = "home"
        Nav.trail = []
        Nav.previousSections = []
        Nav.ahead = []
        Nav.sidebarHidden = false
        Api.waiting = []
    }
    function test_move_data() {
        return [
            {tag:"kopuz", group:"topDestinations", component:top},
            {tag:"material", group:"topDestinations", component:top},
            {tag:"sidebar", group:"sidebarDestinations", component:left},
            {tag:"rail", group:"railDestinations", component:rail}
        ]
    }
    function test_move(data) {
        Theme.forced = ["material","rail"].includes(data.tag) ? "material" : "kopuz"
        const view = createTemporaryObject(data.component,test)
        const strip = findChild(view,data.group)
        verify(strip.activeFocusOnTab)
        strip.forceActiveFocus()
        const home = findChild(strip,"nav.home")
        const library = findChild(strip,"nav.library")
        const discover = findChild(strip,"nav.discover")
        tryVerify(() => home.focusTarget.activeFocus)
        verify(!home.focusTarget.activeFocusOnTab)
        keyClick(strip.vertical ? Qt.Key_Down : Qt.Key_Right)
        verify(library.focusTarget.activeFocus)
        keyClick(strip.vertical ? Qt.Key_Down : Qt.Key_Right)
        verify(discover.focusTarget.activeFocus)
        compare(Nav.section,"home")
        keyClick(Qt.Key_Return)
        compare(Nav.section,"discover")
        verify(discover.selected)
    }
    function test_destinations() {
        UiPrefs.show("hiddenNav", "downloads", true)
        UiPrefs.show("hiddenNav", "stats", true)
        const toolbar = createTemporaryObject(top, test)
        const sidebar = createTemporaryObject(rail, test)
        for (const host of [toolbar, sidebar])
            for (const name of ["downloads", "stats"])
                verify(!!findChild(host, "nav." + name))
    }
    function test_selected() {
        Nav.section = "library"
        Nav.libraryTab = "favorites"
        verify(Nav.selected("favorites"))
        Nav.customizeMenu().find(item => item.label === "favorites").action()
        verify(Nav.selected("library"))
        Nav.section = "radio"
        UiPrefs.show("hiddenNav","radio",false)
        verify(Nav.selected("discover"))
        Nav.section = "home"
        Nav.open("ArtistPage",{})
        verify(Nav.selected("home"))
        Nav.section = "settings"
        verify(Nav.selected("library"))
        Store.capabilities = {discover:true,artists:"ARTIST_PRESENTATION_REMOTE"}
        verify(Nav.selected("discover"))
    }
    function test_toolbar() {
        Nav.position = "left"
        Store.materialTopBar = true
        const view = createTemporaryObject(top,test)
        const dock = findChild(view,"toggleDock")
        dock.clicked()
        compare(Nav.pane, "queue")
        Nav.pane = "lyrics"
        verify(dock.checked)
        dock.clicked()
        compare(Nav.pane, "")
        const history = findChild(view,"historyBack")
        verify(history.disabled)
        Nav.go("radio")
        verify(!history.disabled)
        history.clicked()
        verify(!findChild(view,"historyForward").disabled)
        findChild(view,"refreshPages").clicked()
        compare(refresh.count,1)
        compare(Store.notice,"refreshing_everything")
        Nav.sidebarHidden = true
        verify(!Nav.railVisible)
        Store.materialTopBar = false
        verify(Nav.railVisible)
        verify(!Nav.hasBar)
    }
}
