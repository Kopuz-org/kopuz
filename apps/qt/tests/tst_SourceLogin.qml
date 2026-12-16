import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "SourceLogin"
    width: 760
    height: 560
    visible: true
    when: windowShown
    Component { id: settings; SettingsSources { width:test.width } }
    function test_prefill() {
        const pane = createTemporaryObject(settings,test)
        function serverList(value) {
            Store.sources = [Object.assign({},server,{settings:[{key:"directories",value,kind:{tag:"FIELD_KIND_TAG_DIRECTORIES"}}]})]
        }
        serverList('["/Jazz"]')
        compare(pane.answers.directories,'["/Jazz"]')
        verify(!pane.dirty)
        pane.answers = {directories:'["/Other"]'}
        serverList('["/Records"]')
        compare(pane.answers.directories,'["/Other"]')
        verify(pane.dirty)
        serverList('["/Other"]')
        verify(!pane.dirty)
    }
    Component { id: form; SourceLogin {} }
    Component { id: add; AddSourceDialog {} }
    readonly property var styles: [{tag:"kopuz"},{tag:"material"}]
    readonly property var server: ({id:"demo", name:"Music", service:{id:"service"}})
    function init() {
        Store.activeSource = server
        Store.browserAvailable = true
        Store.browserSource = ""
        Api.waiting = []
    }
    function last(name) {
        const call = Api.waiting.filter(item => item.name === name).pop()
        verify(!!call, name)
        return call
    }
    function test_password_data() { return styles }
    function test_password(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(form,test)
        Store.signIn(Object.assign({},server,{signIn:"SIGN_IN_KIND_PASSWORD"}))
        tryCompare(pane,"opened",true)
        const user = findChild(pane.contentItem,"loginUser")
        const pass = findChild(pane.contentItem,"loginPassword")
        pane.submit()
        verify(pane.missingUser && pane.missingPassword)
        user.text = "user"
        pane.submit()
        verify(!pane.missingUser && pane.missingPassword)
        verify(!Api.waiting.some(call => call.name === "LoginSource"))
        pass.text = "example"
        pane.submit()
        verify(pane.busy)
        last("LoginSource").fail({message:"Refused"})
        verify(!pane.busy && pane.visible)
        compare(pane.error,"Refused")
        pane.close()
        tryCompare(pane,"visible",false)
        compare(pass.text,"")
        compare(user.text,"")
    }
    function test_browser_data() { return styles }
    function test_browser(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(form,test)
        const draft = createTemporaryObject(add,test)
        draft.choose({id:"service",name:{value:"Music"}})
        draft.save(draft.draft(),{signIn:"SIGN_IN_KIND_BROWSER"})
        last("UpsertSource").done(server)
        last("GetBrowserSessions").done({sessions:[{browser:"Test",profile:"Music"}]})
        tryCompare(pane,"opened",true)
        verify(pane.choosing)
        verify(!Api.waiting.some(call => ["ImportBrowserSession","AuthenticateSource"].includes(call.name)))
        mouseClick(findChild(pane.contentItem,"loginSubmit"))
        compare(last("AuthenticateSource").request.id,"demo")
        tryCompare(pane,"visible",false)
    }
}
