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
        Store.setMaterialTopBar(false)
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
        keyClick(Qt.Key_End)
        compare(strip.current, strip.count - 1)
        keyClick(Qt.Key_Home)
        compare(strip.current, 0)
        verify(home.focusTarget.activeFocus)
        keyClick(strip.vertical ? Qt.Key_Down : Qt.Key_Right)
        verify(library.focusTarget.activeFocus)
        keyClick(strip.vertical ? Qt.Key_Down : Qt.Key_Right)
        verify(discover.focusTarget.activeFocus)
        keyClick(Qt.Key_Space)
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
    Component {
        id: list
        PagedList {
            width: 480
            height: 240
            call: "GetTracks"
            items: reply => reply.items
            delegate: Item { width: 450; height: 50 }
        }
    }
    Component {
        id: grid
        PagedGrid {
            width: 480
            height: 240
            call: "GetAlbums"
            items: reply => reply.items
            delegate: Item { width: 200; height: 200 }
        }
    }
    function test_boundaries_data() {
        return [{tag:"songs", view:list}, {tag:"albums", view:grid}]
    }
    function test_boundaries(data) {
        const view = createTemporaryObject(data.view, test)
        function deliver(offset) {
            const call = Api.waiting.filter(c => c.name === view.call).pop()
            compare(call.request.page.offset, offset)
            call.done({total:120, items:Array.from({length:40}, (_, i) => ({key:String(offset + i)}))})
        }
        deliver(0)
        tryCompare(view, "count", 40)
        view.forceActiveFocus()
        keyClick(Qt.Key_End)
        deliver(40)
        deliver(80)
        tryCompare(view, "currentIndex", 119)
        keyClick(Qt.Key_Home)
        compare(view.currentIndex, 0)
    }
    Component {
        id: segments
        Segmented {
            options: [{value:0,label:"A"}, {value:1,label:"B"}, {value:2,label:"C"}]
            value: 0
            onChosen: choice => value = choice
        }
    }
    function test_radio() {
        const view = createTemporaryObject(segments, test)
        const first = view.nextItemInFocusChain()
        first.forceActiveFocus(Qt.TabFocusReason)
        keyClick(Qt.Key_End)
        compare(view.value, 0)
        keyClick(Qt.Key_Space)
        compare(view.value, 2)
        keyClick(Qt.Key_Home)
        keyClick(Qt.Key_Right)
        keyClick(Qt.Key_Return)
        compare(view.value, 1)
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
        Store.setMaterialTopBar(true)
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
        Store.setMaterialTopBar(false)
        verify(Nav.railVisible)
        verify(!Nav.hasBar)
    }
}
