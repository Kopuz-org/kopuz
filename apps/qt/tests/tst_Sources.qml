import QtQuick
import QtQuick.Controls.Basic as Controls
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
    Component { id: add; SourceForm {} }
    Component { id: addDialog; AddSourceDialog {} }
    Component { id: sourcesPane; SettingsSources { width: test.width; height: test.height } }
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
        findChild(callout, "copyHostCommand").clicked()
        compare(Store.notice, Api.t("qt_copied"))
    }
    function test_settings_sources_auth_and_save() {
        const expired = {
            id: "s1",
            name: "Music",
            active: true,
            authenticated: true,
            state: "SOURCE_STATE_AUTH_EXPIRED",
            reauth: "SIGN_IN_KIND_BROWSER",
            service: { name: { value: "Music" } },
            capabilities: { accounts: true, storageQuota: true },
            settings: [{ key: "host", label: { value: "Host" }, kind: { tag: "FIELD_KIND_TAG_TEXT" }, value: "old" }]
        }
        Store.sources = [expired]
        Store.activeSource = expired
        CatalogCache.put("CATALOG_ITEM_PAGE", "home", { title: "Cached" })
        Api.waiting = []

        const pane = createTemporaryObject(sourcesPane, test)
        const signOut = findChild(pane, "sourceSignOut")
        const signIn = findChild(pane, "sourceSignIn")
        verify(signOut.visible)
        verify(signIn.visible)

        Api.waiting.filter(call => call.name === "GetSourceAccounts").pop().done({ accounts: [{ id: "a1", name: "Primary", active: true }] })
        Api.waiting.filter(call => call.name === "GetStorageQuota").pop().done({ usedBytes: 10, quotaBytes: 100, remainingBytes: 90 })
        compare(pane.accounts.length, 1)
        verify(!!pane.quota)

        Api.waiting = []
        signOut.clicked()
        verify(pane.signingOut)
        verify(signOut.disabled)
        signOut.clicked()
        compare(Api.waiting.filter(call => call.name === "ClearCredentials").length, 1)
        Api.waiting.filter(call => call.name === "ClearCredentials").pop().done({})
        verify(!pane.signingOut)
        compare(pane.accounts.length, 0)
        compare(pane.quota, null)
        compare(CatalogCache.pages.size, 0)
        verify(Api.waiting.some(call => call.name === "GetSources"))

        Api.waiting = []
        const signedIn = Object.assign({}, expired, { authenticated: true, state: "SOURCE_STATE_ONLINE" })
        Store.sources = [signedIn]
        Store.activeSource = signedIn
        verify(Api.waiting.some(call => call.name === "GetStorageQuota"))
        verify(Api.waiting.some(call => call.name === "GetSourceAccounts"))

        Api.waiting = []
        pane.answers = { host: "new" }
        const save = findChild(pane, "sourceSave")
        verify(save.visible)
        save.clicked()
        verify(pane.saving)
        verify(save.disabled)
        save.clicked()
        const saves = Api.waiting.filter(call => call.name === "SetSourceSettings")
        compare(saves.length, 1)
        saves[0].done({ settings: [{ key: "host", label: { value: "Host" }, kind: { tag: "FIELD_KIND_TAG_TEXT" }, value: "new" }] })
        verify(!pane.saving)
        verify(!pane.dirty)
    }
    function test_add_source_dialog_and_probe_warning() {
        const form = createTemporaryObject(add, test)
        form.choose({ id: "srv", name: { value: "Server" }, fields: [{ key: "url", kind: { tag: "FIELD_KIND_TAG_URL" }, value: "http://bad" }] })
        form.runProbe()
        const autoProbe = Api.waiting.filter(call => call.name === "ProbeSourceDraft").pop()
        verify(!!autoProbe)
        autoProbe.done({ server: { unreachable: {} } })
        compare(form.probe[0].ok, false)
        compare(form.probed, form.revision)

        form.submit()
        Api.waiting.filter(call => call.name === "CheckSourceDraft").pop().done({})
        const submitProbe = Api.waiting.filter(call => call.name === "ProbeSourceDraft").pop()
        verify(!!submitProbe)
        submitProbe.done({ server: { unreachable: {} } })
        verify(!form.busy)
        verify(!Api.waiting.some(call => call.name === "UpsertSource"))

        form.submit()
        Api.waiting.filter(call => call.name === "CheckSourceDraft").pop().done({})
        compare(Api.waiting.pop().name, "UpsertSource")

        const dlg = createTemporaryObject(addDialog, test)
        dlg.open()
        tryCompare(dlg, "opened", true)
        const cancel = findChild(dlg.contentItem, "addSourceCancel")
        const sourceForm = findChild(dlg.contentItem, "addSourceForm")
        verify(!!cancel && !!sourceForm)
        verify(!cancel.disabled)
        compare(dlg.closePolicy, Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside)
        sourceForm.busy = true
        verify(cancel.disabled)
        compare(dlg.closePolicy, Controls.Popup.NoAutoClose)
        sourceForm.busy = false
        verify(!cancel.disabled)
        dlg.close()
    }
}
