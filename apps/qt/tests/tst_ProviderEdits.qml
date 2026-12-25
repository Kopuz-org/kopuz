import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "ProviderEdits"
    width: 820
    height: 600
    visible: true
    when: windowShown
    Component { id: playback; SettingsPlayback { width:test.width; height:test.height } }
    Component { id: plugins; SettingsIntegrations { width:test.width; height:test.height } }
    Component { id: field; SchemaField { width: test.width } }
    readonly property var pairs: [{tag:"kopuz"},{tag:"material"}]
    function last(method) { return Api.waiting.filter(call => call.name === method).pop() }
    function spec(value) {
        return {key:"provider", label:{value:"Provider"}, kind:{tag:"FIELD_KIND_TAG_TEXT"}, value}
    }
    function init() {
        Store.configView = {config:{reduceAnimations:true}}
        Api.waiting = []
    }
    function test_artwork_data() { return pairs }
    function test_artwork(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(playback, test)
        verify(ArtworkSettings.loading)
        last("GetArtworkSettings").fail({message:"Offline"})
        const failure = findChild(pane, "artworkFailure")
        compare(failure.detail, "Offline")
        verify(failure.visible)
        failure.action()
        last("GetArtworkSettings").done({fields:[spec("A")]})
        const input = findChild(pane, "field.provider")
        verify(!!input)
        input.focusInput()
        keyClick(Qt.Key_End)
        keyClick(Qt.Key_B)
        verify(!last("SetArtworkSettings"))
        keyClick(Qt.Key_Return)
        const first = last("SetArtworkSettings")
        compare(first.request.values, [{key:"provider", value:"Ab"}])
        first.fail({message:"Rejected"})
        compare(input.text, "A")
        compare(Store.notice, "Rejected")
        const stale = Store.noticeAction
        input.focusInput()
        keyClick(Qt.Key_End)
        keyClick(Qt.Key_C)
        pane.forceActiveFocus()
        const second = last("SetArtworkSettings")
        compare(second.request.values[0].value, "Ac")
        stale.run()
        ArtworkSettings.save("provider","next")
        verify(last("SetArtworkSettings") === second)
        second.done({fields:[spec("Ac")]})
        compare(input.text, "next")
        last("SetArtworkSettings").fail({message:"Refused"})
        compare(findChild(pane, "field.provider"), input)
        compare(input.text, "Ac")
        Store.noticeAction.run()
        compare(input.text, "next")
        const retry = last("SetArtworkSettings")
        compare(retry.request.values, [{key:"provider", value:"next"}])
        retry.done({fields:[spec("next")]})
    }
    function test_plugins_data() { return pairs }
    function test_plugins(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(plugins,test)
        last("GetIntegrations").fail({message:"Offline"})
        const failure = findChild(pane,"integrationsFailed")
        verify(failure.visible && failure.detail === "Offline")
        failure.action()
        const secret = {key:"token",kind:{tag:"FIELD_KIND_TAG_SECRET"},label:{value:"Secret"},value:"ignored"}
        const integration = {id:"plugin:example", configured:true, name:{value:"Example"}, fields:[spec("A"), secret]}
        last("GetIntegrations").done({integrations:[integration]})
        compare(findChild(pane,"field.token").text, "")
        verify(findChild(pane,"saved.token").visible)
        const input = findChild(pane,"field.provider")
        input.focusInput()
        keyClick(Qt.Key_End)
        keyClick(Qt.Key_B)
        compare(input.text, "Ab")
        verify(pane.editing)
        verify(!last("SetIntegrationSettings"))
        const old = last("GetIntegrations")
        pane.load()
        compare(old, last("GetIntegrations"))
        const host = findChild(pane, "integration." + integration.id)
        verify(!!host)
        host.run("SetIntegrationSettings", {id:integration.id, values:[{key:"provider",value:"Ab"}]})
        last("SetIntegrationSettings").fail({message:"Denied"})
        compare(input.text,"Ab")
        compare(Store.notice,"Denied")
        host.stage("provider","B")
        host.run("SetIntegrationSettings", {id:integration.id, values:[{key:"provider",value:"B"}]})
        last("SetIntegrationSettings").done({fields:[spec("B"), secret]})
        verify(!pane.editing)
        verify(last("GetIntegrations") !== old)
    }
    function test_radio() {
        const radio = createTemporaryObject(field,test,{value:"one",field:{key:"format",label:{value:"Format"},
            kind:{tag:"FIELD_KIND_TAG_RADIO",options:[{label:{value:"One"},value:"one"},{label:{value:"Two"},value:"two"}]}}})
        radio.changed.connect(value => radio.value = value)
        verify(findChild(radio,"option.one").selected)
        findChild(radio,"option.two").clicked()
        compare(radio.value, "two")
    }
}
