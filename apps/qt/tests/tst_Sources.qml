import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Sources"
    width: 760
    height: 560
    visible: true
    when: windowShown
    Component { id: button; SourceButton { compact: true } }
    Component { id: chip; OfflineChip { y: 120 } }
    Component { id: add; AddSourceDialog {} }
    Component { id: warning; HostAccessWarning { message: "Warning"; width: 380 } }
    SignalSpy { id: login; target: Store; signalName: "passwordRequested" }
    function init() {
        Store.configView = {config:{reduceAnimations:true}}
        Store.sources = Array.from({length:26},(_,i) => ({
            id:String(i), name:"Source " + i, service:{name:{value:"Library"}}, active:!i,
            state:"SOURCE_STATE_AUTH_EXPIRED", needsNetwork:true, reauth:"SIGN_IN_KIND_BROWSER"
        }))
        Store.browserAvailable = true
        Store.activeSource = Store.sources[0]
        Store.network = {internetDown:true}
        Store.switchingTo = ""
        Store.browserSource = ""
        Api.waiting = []
        login.clear()
    }
    function test_switch_data() { return [{tag:"kopuz"},{tag:"material"}] }
    function test_switch(data) {
        Theme.forced = data.tag
        const view = createTemporaryObject(button, test)
        const popup = findChild(view,"sourcePopup")
        mouseClick(view)
        tryCompare(popup, "opened", true)
        const row = findChild(popup.contentItem,"select.22")
        row.forceActiveFocus()
        tryVerify(() => row.mapToItem(popup.contentItem,0,0).y < popup.height)
        keyClick(Qt.Key_Return)
        tryCompare(popup,"opened",false)
        compare(Store.switchingTo,"22")
        const call = Api.waiting.pop()
        compare(call.name,"SelectSource")
        call.done({id:"22",signIn:"SIGN_IN_KIND_BROWSER"})
        compare(Store.browserSource,"22")
        const browser = Api.waiting.pop()
        compare(browser.name,"AuthenticateSource")
        browser.fail({message:"Cancelled"})
        compare(Store.browserSource,"")
        compare(Store.notice,"Cancelled")
        Store.selectSource("1")
        Api.waiting.pop().done({id:"1",signIn:"SIGN_IN_KIND_PASSWORD"})
        compare(login.count,1)
    }
    function test_offline() {
        const view = createTemporaryObject(button, test)
        const offline = createTemporaryObject(chip, test)
        const popup = findChild(view,"sourcePopup")
        mouseClick(view)
        tryCompare(popup,"opened",true)
        findChild(popup.contentItem,"offlineMode").clicked()
        const call = Api.waiting.pop()
        compare(call.request.offline,true)
        call.done({offlineMode:"OFFLINE_MODE_AUTOMATIC"})
        verify(offline.visible)
        Store.toggleOffline()
        compare(Api.waiting.pop().request.offline,false)
        mouseClick(view)
        tryCompare(popup,"opened",true)
        findChild(popup.contentItem,"manageSources").clicked()
        compare(Nav.settings,"sources")
        compare(Nav.section,"settings")
    }
    function test_draft() {
        const form = createTemporaryObject(add,test)
        form.choose({id:"music", name:{value:"Library"}, fields:[]})
        form.submit()
        Api.waiting.pop().done({})
        const probe = Api.waiting.pop()
        compare(probe.name, "ProbeSourceDraft")
        probe.done({folders:{folders:[]}})
        compare(form.probe[0].ok,false)
        verify(!form.busy)
        form.submit()
        Api.waiting.pop().done({})
        compare(Api.waiting.pop().name,"UpsertSource")
    }
    function test_blocked() {
        const form = createTemporaryObject(add,test)
        Store.browserAvailable = false
        form.choose({id:"browser", name:{value:"Music"}, fields:[]})
        form.submit()
        Api.waiting.pop().done({signIn:"SIGN_IN_KIND_BROWSER"})
        verify(form.blocked)
        verify(!form.canSubmit)
        compare(Api.waiting.length,0)
    }
    function test_hostAccess() {
        Store.checkBrowser()
        Api.waiting.pop().done({})
        Store.signIn(Store.activeSource)
        compare(Store.notice,"browser_sign_in_needs_host")
        compare(Store.browserSource,"")
        const callout = createTemporaryObject(warning,test)
        verify(callout.command.startsWith("flatpak override"))
    }
}
