pragma ComponentBehavior: Bound
import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Radio"
    visible: true
    width: 760
    height: 560
    when: windowShown
    Component { id: radio; RadioPage { anchors.fill: parent } }
    Component { id: settings; RadioRegistries { width: test.width } }
    readonly property var styles: [{tag:"kopuz"},{tag:"material"}]
    readonly property var a: ({id:"a", name:"Jazz", description:"City nights", pinned:true,
        streams:[{id:"1",name:"Live"},{id:"2",name:"Studio"},{id:"3",name:"Road"}]})
    readonly property var b: ({id:"b",name:"Morning",tags:["Folk"],fromSource:true,streams:[{id:"4",name:"Main"}]})
    function init() {
        Store.configView = {config:{reduceAnimations:true}}
        Api.waiting = []
    }
    function last(name) {
        const call = Api.waiting.filter(item => item.name === name).pop()
        verify(!!call, name)
        return call
    }
    function load(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(radio,test)
        last("GetRadioStations").done({stations:[a,b]})
        last("SearchRadio").done({stations:[a,b]})
        wait(20)
        return pane
    }
    function test_search_data() { return styles }
    function test_search(data) {
        const pane = load(data)
        compare(pane.rows.map(row => row.key),["selected","selected/a","server","server/b","directory","directory/a","directory/b"])
        for (const word of ["jazz","STUDIO","night"]) {
            pane.search = word
            verify(pane.matches(a))
            verify(!pane.matches(b))
        }
        pane.search = "folk"
        verify(pane.matches(b))
        compare(pane.rows[0].note,"radio_selected_hidden")
        pane.findStations()
        const previous = last("SearchRadio")
        pane.search = "a"
        verify(pane.reading)
        pane.tune(pane.rows[pane.rows.length-1],b.streams[0])
        verify(!Api.waiting.some(row => row.name === "SetQueue"))
        tryCompare(pane,"query","a")
        tryVerify(() => last("SearchRadio").request.query === "a")
        last("SearchRadio").done({stations:[b]})
        previous.done({stations:[a]})
        compare(pane.directory[0].id,"b")
        pane.load()
        last("GetRadioStations").fail({message:"Refused"})
        verify(pane.rows.some(row => row.key === "localError"))
        pane.findStations()
        last("SearchRadio").fail({message:"Offline"})
        compare(pane.rows[pane.rows.length-1].detail,"Offline")
    }
    function test_pin_data() { return styles }
    function test_pin(data) {
        const pane = load(data)
        const list = findChild(pane,"stations")
        findChild(list.itemAtIndex(1),"stationPin").clicked()
        compare(last("PinRadioStation").request.id,"a")
        last("PinRadioStation").fail({message:""})
        Api.waiting = []
        pane.toggle(b)
        verify(pane.pinned.has("b"))
        pane.toggle(b)
        verify(!pane.pinned.has("b"))
        compare(Api.waiting.filter(row => row.name === "PinRadioStation").length,1)
        last("PinRadioStation").done({})
        verify(!last("PinRadioStation").request.pinned)
        last("PinRadioStation").done({})
        compare(pane.pending.size,0)
        pane.toggle(a)
        verify(!pane.pinned.has("a"))
        last("PinRadioStation").fail({message:"Not saved"})
        verify(pane.pinned.has("a"))
        compare(Store.notice,"Not saved")
    }
    function test_keyboard_data() { return styles }
    function test_keyboard(data) {
        const pane = load(data)
        const list = findChild(pane,"stations")
        findChild(pane,"stationFilter").focusInput()
        keyClick(Qt.Key_Down)
        tryCompare(list,"currentIndex",1)
        keyClick(Qt.Key_Down)
        compare(list.currentIndex,3)
        keyClick(Qt.Key_Return)
        compare(last("SetQueue").request.context.radio,{stationId:"b",streamId:"4"})
        keyClick(Qt.Key_Up)
        const card = list.currentItem.item
        compare(card.station.id,"a")
        findChild(card,"moreStreams").clicked()
        verify(card.expanded)
        card.play(a.streams[2])
        compare(last("SetQueue").request.context.radio.streamId,"3")
        Store.queueContext = {radio:{stationId:"a"}}
        Store.playing = true
        Store.opening = true
        verify(card.connecting && !card.live)
        Store.opening = false
        verify(card.live)
        Store.queueContext = {}
        Store.playing = false
    }
    function test_anchor_data() { return styles }
    function test_anchor(data) {
        const pane = load(data)
        pane.directory = Array.from({length:60},(_,i) => Object.assign({},b,{id:"fm"+i}))
        const list = findChild(pane,"stations")
        tryCompare(list,"count",65)
        list.positionViewAtIndex(34,ListView.Beginning)
        wait(30)
        const first = list.itemAt(list.width/2,list.contentY+1)
        const key = first.lineKey
        const offset = first.y - list.contentY
        pane.stations = [b]
        tryCompare(list,"count",63)
        wait(30)
        const after = list.itemAt(list.width/2,list.contentY+1)
        compare(after.lineKey,key)
        fuzzyCompare(after.y - list.contentY,offset,1)
    }
    function test_registry() {
        const one = {url:"one",isDefault:true,enabled:false}
        const two = {url:"two",enabled:true}
        Store.configView = {config:{radioRegistries:[one,two]}}
        const pane = createTemporaryObject(settings,test)
        compare(pane.active,1)
        pane.add("  ")
        compare(pane.error,"radio_registry_empty_path")
        pane.add(" one ")
        compare(pane.error,"radio_registry_exists")
        pane.apply(one,true)
        last("ValidateRadioRegistry").fail({message:"Offline"})
        verify(!Api.waiting.some(row => row.name === "EditConfig"))
        Store.editRegistry(two,true)
        last("EditConfig").done({view:{config:{radioRegistries:[one]}}})
        Store.noticeAction.run()
        compare(last("EditConfig").request.edits[0].radioRegistries.put,two)
    }
}
