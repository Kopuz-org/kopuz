pragma ComponentBehavior: Bound
import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "PageHistory"
    when: windowShown
    Component { id: shell; Main {} }
    readonly property var styles: [{tag:"kopuz"},{tag:"material"}]
    function open(data) {
        Theme.forced = data.tag
        Daemon.page = "nosetup,nav:top,home"
        Daemon.connected = true
        Store.configView = {config:{reduceAnimations:true}}
        Store.activeSource = {name:"Library",id:"a"}
        Nav.trail = []
        Nav.previousSections = []
        Nav.ahead = []
        Nav.pane = ""
        Nav.section = "home"
        UiPrefs.saved = Object.assign({},UiPrefs.defaults,{panel:false,pageWidth:"standard",tipsClosed:true})
        const win = createTemporaryObject(shell,test)
        wait(30)
        return win
    }
    function cleanup() {
        Daemon.connected = false
        Daemon.page = ""
        Theme.forced = ""
        Store.switchingTo = ""
        Store.activeSource = null
        Store.configView = {config:{}}
        Api.waiting = []
        UiPrefs.load([])
    }
    function test_cache_data() { return styles }
    function test_cache(data) {
        const win = open(data)
        const host = findChild(win.contentItem,"pageHost")
        const home = host.currentItem
        Nav.open("GenrePage",{genre:"Jazz"})
        const genre = host.currentItem
        verify(genre !== home)
        compare(Nav.depth,2)
        genre.contentHeight = 4000
        genre.contentY = 270
        Nav.go("radio")
        const radio = host.currentItem
        Nav.back()
        compare(host.currentItem,genre)
        compare(genre.contentY,270)
        Nav.back()
        compare(host.currentItem,home)
        Nav.forward()
        compare(host.currentItem,genre)
        Nav.forward()
        compare(host.currentItem,radio)
        for (let i=0; i<8; ++i) Nav.open("GenrePage",{genre:"genre"+i})
        compare(host.recent.length,8)
        verify(host.recent.every(loader => loader.item !== radio))
        Nav.back()
        compare(host.currentItem.genre,"genre6")
    }
    function test_cachedInputs() {
        const win = open({tag:"kopuz"})
        const host = findChild(win.contentItem,"pageHost")
        Nav.go("search")
        Nav.query = "bird"
        const search = host.currentItem
        compare(search.text,"bird")
        Nav.go("settings")
        host.currentItem.category = "interface"
        Nav.back()
        compare(host.currentItem,search)
        compare(host.currentItem.text,"bird")
        Nav.settings = "account"
        Nav.go("settings")
        compare(host.currentItem.category,"account")
    }
    function test_switch_data() { return styles }
    function test_switch(data) {
        const win = open(data)
        const host = findChild(win.contentItem,"pageHost")
        const pages = findChild(host,"pageHostPages")
        Nav.go("downloads")
        const downloads = host.currentItem
        Nav.go("settings")
        const settings = host.currentItem
        Nav.go("radio")
        const radio = host.currentItem
        Store.switchingTo = "b"
        verify(host.frozen && !radio.enabled)
        tryCompare(host, "snapshot", true)
        compare(pages.opacity, 0)
        Store.activeSource = {name:"Library",id:"b"}
        Store.switchingTo = ""
        Api.initialReads = 1
        wait(100)
        verify(host.frozen)
        verify(host.currentItem !== radio)
        verify(host.selected.visible)
        compare(pages.opacity, 0)
        Api.initialReads = 0
        tryVerify(() => !host.frozen)
        compare(pages.opacity, 1)
        verify(host.currentItem.enabled)
        Nav.go("settings")
        compare(host.currentItem,settings)
        Store.activeSource = {name:"Library",id:"c"}
        verify(!host.frozen)
        compare(pages.opacity, 1)
        compare(host.currentItem,settings)
        Nav.go("downloads")
        compare(host.currentItem,downloads)
        Nav.go("radio")
        Store.switchingTo = "d"
        verify(host.frozen)
        Store.sourceSwitchFailed()
        verify(!host.frozen)
        compare(pages.opacity, 1)
        host.freeze(true)
        tryVerify(() => !host.frozen,2000)
        compare(pages.opacity, 1)
    }
    function test_motion() {
        const win = open({tag:"material"})
        Store.configView = {config:{}}
        const host = findChild(win.contentItem,"pageHost")
        const pages = findChild(host,"pageHostPages")
        const cover = findChild(host,"pageHostCover")
        Nav.go("radio")
        Nav.open("GenrePage",{genre:"Blues"})
        Nav.back()
        tryCompare(host.selected,"opacity",1)
        Store.switchingTo = "b"
        tryCompare(host, "snapshot", true)
        compare(pages.opacity, 0)
        Store.activeSource = {id:"b",name:"Studio"}
        Store.switchingTo = ""
        Api.initialReads = 1
        wait(100)
        // New page loads behind the frozen snapshot without painting through it.
        verify(host.snapshot)
        compare(pages.opacity, 0)
        compare(cover.opacity, 1)
        let overlapped = false
        const checkOverlap = () => {
            if (host.snapshot && cover.opacity > 0 && pages.opacity > 0)
                overlapped = true
        }
        cover.opacityChanged.connect(checkOverlap)
        pages.opacityChanged.connect(checkOverlap)
        Api.initialReads = 0
        tryVerify(() => !host.frozen)
        cover.opacityChanged.disconnect(checkOverlap)
        pages.opacityChanged.disconnect(checkOverlap)
        verify(!overlapped)
        verify(host.selected.visible && host.selected.enabled)
        compare(host.selected.opacity,1)
        compare(pages.opacity,1)
        verify(!host.snapshot)
    }
    function test_margin_data() { return styles }
    function test_margin(data) {
        const win = open(data)
        win.width = 1600
        const page = findChild(win.contentItem,"pageSurface")
        const host = findChild(page,"pageHost")
        Nav.open("GenrePage",{genre:"Jazz"})
        const genre = host.currentItem
        genre.contentHeight = 4000
        tryVerify(() => host.width < page.width)
        mouseWheel(page,20,page.height/2,0,-120,Qt.NoButton)
        tryCompare(genre,"contentY",genre.wheel.step)
        mouseWheel(page,page.width-20,page.height/2,0,-120,Qt.NoButton)
        tryCompare(genre,"contentY",genre.wheel.step * 2)
        win.width = win.minimumWidth
        Nav.pane = "queue"
        const scrim = findChild(page,"paneScrim")
        tryVerify(() => scrim.visible)
        verify(page.visible && !host.enabled)
        const dock = findChild(page,"dockSurface.queue")
        verify(dock.visible && dock.width < page.width)
        mouseClick(scrim,20,scrim.height/2)
        tryCompare(Nav,"pane","")
        verify(host.enabled)
    }
}
