import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Output"
    width: 1000
    height: 620
    visible: true
    when: windowShown
    Component { id: bar; PlayerBar { anchors.bottom: parent.bottom; width: test.width } }
    Component { id: settings; SettingsPlayback { width: test.width; height: test.height } }
    readonly property var pairs: [{ tag: "kopuz" }, { tag: "material" }]
    readonly property var wired: ({ id: "usb", kind: "OUTPUT_KIND_WIRED", name: "Headphones", exclusive: true })
    function last(method) { return Api.waiting.filter(call => call.name === method).pop() }
    function init() {
        Daemon.connected = true
        Store.configView = { config: { reduceAnimations: true } }
        Store.activeSource = null
        Store.capabilities = {}
        Hub.status = null
        Store.show({})
        Api.waiting = []
    }
    function cleanup() {
        Daemon.connected = false
        Store.show({})
        Hub.status = null
        Store.activeSource = null
        Store.capabilities = {}
        Store.pendingConfigEdits = 0
    }
    function test_default_data() { return pairs }
    function test_default(data) {
        Theme.forced = data.tag
        const player = createTemporaryObject(bar, test)
        const button = findChild(player, "audioOutput")
        const picker = findChild(player, "outputPicker")
        verify(!button.visible)
        Store.show({output: wired})
        compare(button.icon, "headphones")
        verify(!picker.wireless)
        Store.show({output: {kind: "OUTPUT_KIND_AIR_PLAY", name: "Office", systemDefault: true}})
        verify(button.visible && picker.wireless)
        compare(button.icon, "airplay")
        button.clicked()
        tryCompare(picker, "opened", true)
        verify(picker.outputs.loading)
        last("GetOutputDevices").fail({ message: "Failed" })
        compare(picker.outputs.failure, "Failed")
        findChild(picker.contentItem, "retryRoutes").clicked()
        last("GetOutputDevices").done({ devices: [wired] })
        compare(findChild(picker.contentItem, "defaultRoute").subtitle, "Office")
        findChild(picker.contentItem, "route.usb").clicked()
        tryCompare(picker, "visible", false)
        compare(last("EditConfig").request.edits, [{outputDevice: {value: "usb"}}])
        compare(Store.config.outputDevice, "usb")
    }
    function test_external_data() { return pairs }
    function test_external(data) {
        Theme.forced = data.tag
        const player = createTemporaryObject(bar, test)
        const button = findChild(player, "playOn")
        const picker = findChild(player, "outputPicker")
        Store.activeSource = {id: "first"}
        Store.capabilities = {externalDevices: true}
        verify(!button.visible)
        Store.activeSource = {id: "first", authenticated: true}
        tryCompare(button, "visible", true)
        wait(10)
        button.clicked()
        tryCompare(picker, "opened", true)
        const previous = last("GetExternalDevices")
        compare(previous.request.sourceId, "first")
        Store.activeSource = {id: "second", authenticated: true}
        tryVerify(() => last("GetExternalDevices") !== previous)
        previous.done({devices: [wired]})
        compare(picker.targets.length, 0)
        last("GetExternalDevices").fail({message: "Disconnected"})
        compare(picker.failure, "Disconnected")
        findChild(picker.contentItem, "retryRoutes").clicked()
        const device = {name: "Living room", id: "app", kind: "Computer"}
        last("GetExternalDevices").done({devices: [device]})
        const row = findChild(picker.contentItem, "route.app")
        compare(row.subtitle, "Computer")
        row.clicked()
        verify(row.highlighted)
        compare(last("SelectExternalDevice").request, {sourceId:"second", deviceId:"app"})
        last("SelectExternalDevice").done({})
        verify(row.highlighted && picker.reading && picker.opened)
        last("GetExternalDevices").done({devices: [Object.assign({active:true}, device)]})
        compare(picker.selected, "app")
        findChild(picker.contentItem, "defaultRoute").clicked()
        compare(picker.selected, "")
        verify(picker.opened)
        last("SelectExternalDevice").fail({message: "Unavailable"})
        compare(Store.notice, "Unavailable")
        last("GetExternalDevices").done({devices: [device]})
        compare(picker.selected, "")
        verify(picker.opened)
        Store.capabilities = {}
        tryCompare(picker, "visible", false)
        Store.configView = {config: {hubRemoteControlEnabled: true}}
        Hub.status = {signedIn: true}
        verify(!button.visible)
        Store.configView = {config: {hubPublicRemoteControlEnabled: true}}
        verify(button.visible)
        Store.activeSource = null
        button.clicked()
        compare(last("GetExternalDevices").request, {sourceId: ""})
        Hub.status = null
        tryCompare(picker, "visible", false)
    }
    function test_pairing_data() { return pairs }
    function test_pairing(data) {
        Theme.forced = data.tag
        Store.show({output: wired})
        const player = createTemporaryObject(bar, test)
        const picker = findChild(player, "outputPicker")
        const button = findChild(player, "playOn")
        verify(button.visible)
        button.clicked()
        tryCompare(picker, "opened", true)
        const device = {name: "Living room", id: "tv", pairing: true, output: "OUTPUT_KIND_AIR_PLAY"}
        last("GetExternalDevices").done({devices: [device]})
        const row = findChild(picker.contentItem, "route.tv")
        const pin = findChild(picker.contentItem, "pairCode")
        const submit = findChild(picker.contentItem, "submitPair")
        compare(row.subtitle, "output_pair_required")
        row.clicked()
        verify(picker.pending && submit.disabled)
        compare(last("PairExternalDevice").request, {deviceId: "tv"})
        last("PairExternalDevice").done({})
        verify(pin.visible && submit.disabled)
        keyClick(Qt.Key_A)
        compare(pin.text, "")
        for (const digit of [Qt.Key_0, Qt.Key_0, Qt.Key_4, Qt.Key_2]) keyClick(digit)
        compare(pin.text, "0042")
        keyClick(Qt.Key_Return)
        compare(last("PairExternalDevice").request, {deviceId: "tv", code: "0042"})
        last("PairExternalDevice").fail({message: "Incorrect code"})
        compare(picker.pairError, "Incorrect code")
        verify(!last("SelectExternalDevice"))
        submit.clicked()
        compare(last("PairExternalDevice").request, {deviceId: "tv"})
        last("PairExternalDevice").done({})
        compare(pin.text, "")
        pin.text = "0001"
        submit.clicked()
        const pending = last("PairExternalDevice")
        findChild(picker.contentItem, "cancelPair").clicked()
        pending.done({})
        verify(!last("SelectExternalDevice"))
        row.clicked()
        last("PairExternalDevice").done({})
        pin.text = "0002"
        submit.clicked()
        last("PairExternalDevice").done({})
        compare(last("SelectExternalDevice").request, {sourceId: "", deviceId: "tv"})
        last("SelectExternalDevice").fail({message: "Pair again"})
        last("GetExternalDevices").done({devices: [device]})
        findChild(picker.contentItem, "route.tv").clicked()
        last("PairExternalDevice").fail({message: "Could not start"})
        compare(picker.pairError, "Could not start")
        submit.clicked()
        compare(last("PairExternalDevice").request, {deviceId: "tv"})
        const start = last("PairExternalDevice")
        keyClick(Qt.Key_Escape)
        tryCompare(picker, "visible", false)
        start.done({})
        compare(picker.pairing, null)
        compare(Api.waiting.filter(call => call.name === "SelectExternalDevice").length, 1)
    }
    function test_missing() {
        Store.configView = {config: {outputDevice: "usb"}}
        const view = createTemporaryObject(settings, test)
        last("GetOutputDevices").done({})
        verify(view.outputs.options[1].disabled)
        verify(!view.outputs.exclusive)
        view.outputs.refresh()
        last("GetOutputDevices").done({devices:[wired]})
        verify(view.outputs.exclusive)
        Store.configView = {config: {exclusiveOutput: true}}
        verify(view.outputs.exclusive)
        Store.configView = {config: {}}
        verify(!view.outputs.exclusive)
    }
}
