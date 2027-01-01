import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Settings"
    width: 1100
    height: 720
    visible: true
    when: windowShown
    Component { id: settings; SettingsPage { width: test.width; height: test.height } }
    Component { id: language; SettingsGeneral { width: test.width; height: test.height } }
    Component { id: banner; StatusBanner { width: test.width } }
    Component { id: choice; SettingChoice { width: 720; setting: "test"; options: [{value:1,label:"First"}] } }
    Component { id: slider; SettingSlider { width: 720; value: 0.1; from:0; to:0.5; step:0.01; setting:"volumeScrollStep"; onCommitted: next => Store.queueSetting(setting, next) } }
    SignalSpy { id: prompt; target: Nav; signalName: "promptRequested" }
    Component { id: integration; IntegrationCard { width: 600 } }
    function test_integration_switch() {
        const field = (key, tag, value) => ({ key, value, kind: { tag }, label: { value: key } })
        const card = createTemporaryObject(integration, test, { integration: { id: "x",
            fields: [field("on", "FIELD_KIND_TAG_TOGGLE", "false"), field("host", "FIELD_KIND_TAG_TEXT", "a")] } })
        const calls = () => Api.waiting.filter(call => call.name === "SetIntegrationSettings")
        Api.waiting = []
        card.commit("on", "true")
        compare(calls().length, 1)
        compare(calls()[0].request.values, [{ key: "on", value: "true" }])
        card.commit("on", "false")
        compare(card.answers.on, "true", "a save under way holds the card")
        calls()[0].done({ fields: [field("on", "FIELD_KIND_TAG_TOGGLE", "true"), field("host", "FIELD_KIND_TAG_TEXT", "a")] })
        compare(card.answers.on, "true")
        verify(!card.dirty)
        card.stage("host", "b")
        card.commit("on", "false")
        compare(calls().length, 1)
        card.answers = card.saved
        card.commit("on", "false")
        calls()[1].fail({ message: "Refused" })
        compare(card.answers.on, "true")
        compare(Store.notice, "Refused")
    }
    function init() {
        UiPrefs.load([])
        Store.configView = {config:{reduceAnimations:true, language:"auto", syncIntervalMinutes:90}}
        Store.capabilities = {scanFolders:true}
        Store.update = {}
        Store.updateRequested = false
        Store.pendingConfigEdits = 0
        Store.configTimer.stop()
        Store.delayedConfig = {}
        Nav.manualUpdateVersion = ""
        Api.waiting = []
        Nav.settings = "interface"
        prompt.clear()
    }
    function test_unavailable() {
        Store.configView = {}
        const view = createTemporaryObject(settings,test)
        const error = findChild(view,"settingsUnavailable")
        verify(error.visible)
        verify(!findChild(view,"settingsPane").active)
        error.action()
        const call = Api.waiting.pop()
        compare(call.name, "GetConfig")
        call.done({config:{},locks:[{managedFile:"a"},{envVar:"b"},{dropIn:"c"},{envVar:"d"}]})
        compare(view.lockNotices.length, 3)
        compare(view.locks.length, 4)
        verify(findChild(view,"settingsLocks").visible)
        verify(!error.visible)
    }
    function test_choice() {
        const view = createTemporaryObject(choice,test)
        compare(findChild(view,"choice").text, "choose")
        verify(!view.stacked)
        view.width = 380
        verify(view.stacked)
        Store.setConfig("test", 1)
        compare(findChild(view,"choice").text,"First")
        verify(!view.saved)
        Api.waiting.pop().done({outcomes:[{applied:{}}]})
        verify(view.saved)
    }
    function test_slider() {
        const view = createTemporaryObject(slider,test)
        compare(view.snap(1.2),0.5)
        compare(view.snap(0.031),0.02)
        findChild(view,"increase").clicked()
        compare(Store.volumeStep,0.11)
        view.commit(0.5)
        compare(Store.volumeStep,0.5)
        verify(!Api.waiting.some(call => call.name === "EditConfig"))
        tryVerify(() => Api.waiting.some(call => call.name === "EditConfig"))
        compare(Api.waiting.pop().request.edits[0].volumeScrollStep,0.5)
    }
    function test_navigation_data() { return [{tag:"kopuz"},{tag:"material"}] }
    function test_navigation(data) {
        Theme.forced = data.tag
        const view = createTemporaryObject(settings,test)
        const rail = findChild(view,"settingsRail")
        tryVerify(() => rail.count > 2 && rail.height > 0)
        waitForRendering(rail)
        rail.forceActiveFocus()
        tryCompare(rail, "currentIndex", 1)
        const selected = rail.currentItem.background
        verify(selected.radius > 0)
        compare(selected.topLeftRadius, selected.bottomRightRadius)
        if (Theme.kopuz) compare(selected.topLeftRadius, Theme.rounding.normal)
        keyClick(Qt.Key_Down)
        compare(rail.currentIndex, 2)
        keyClick(Qt.Key_Return)
        compare(view.category,"playback")
        view.category = "interface"
        const group = findChild(view,"interfaceGroup.interface_player")
        const options = findChild(view, "historyLimit").options
        compare(options.map(item => item.value), [3, 5, 10, 20])
        group.collapsed = true
        verify(!group.expanded)
        const search = findChild(view,"settingsSearch")
        search.text = "interface_player_volume"
        tryVerify(() => group.expanded)
        verify(!findChild(group,"resetSection").visible)
        const entry = view.entries.find(item => item.label === "interface_player_volume")
        verify(entry)
        view.choose(entry)
        verify(group.expanded)
        UiPrefs.set("shuffle", false)
        UiPrefs.set("density", "compact")
        group.requestReset()
        verify(!UiPrefs.values.shuffle)
        prompt.signalArguments[0][0].done()
        verify(UiPrefs.values.shuffle)
        compare(UiPrefs.values.density,"compact")
        findChild(view,"resetInterface").clicked()
        compare(UiPrefs.values.density,"compact")
        prompt.signalArguments[1][0].done()
        compare(UiPrefs.values.density,UiPrefs.defaults.density)
        search.text = "prefer_local_lyrics_description"
        tryVerify(() => view.entries.some(item => item.label === "prefer_local_lyrics"))
        search.text = ""
    }
    Component { id: advanced; SettingsAdvanced { width:test.width; height:test.height } }
    SignalSpy { id: copy; target:Nav; signalName:"copyRequested" }
    function test_copyBuildInfo() {
        const view = createTemporaryObject(advanced,test)
        findChild(view,"copyBuildInfo").clicked()
        compare(copy.signalArguments[0][0], Daemon.buildInfo())
        compare(Store.notice, "playback_details_copied")
    }
    function test_log_collection() {
        const view = createTemporaryObject(advanced,test)
        Store.setConfig("logCollectionEnabled", false)
        compare(Api.waiting.pop().request.edits, [{logCollectionEnabled:{value:false}}])
        compare(Store.config.logCollectionEnabled, false)
        findChild(view,"logCollectionUrl").committed(" https://logs.example ")
        compare(Api.waiting.pop().request.edits, [{logCollectionUrl:"https://logs.example"}])
    }
    function test_languageAndCache() {
        const view = createTemporaryObject(language,test)
        compare(findChild(view,"settingsLanguage").current.label,"language_auto")
        const times = findChild(view,"syncInterval").options.map(option => option.value)
        verify([90,720,10080].every(value => times.includes(value)))
        view.cache = {usedBytes:3000}
        findChild(view,"clearCache").clicked()
        verify(!Api.waiting.some(call => call.name === "ClearOfflineCache"))
        prompt.signalArguments[0][0].done()
        compare(Api.waiting.pop().name,"ClearOfflineCache")
    }
    function test_integration_disconnect() {
        const pluginCard = createTemporaryObject(integration, test, {
            integration: { id: "plugin:secret", configured: true, connect: "CONNECT_KIND_NONE", fields: [] }
        })
        const disconnect = findChild(pluginCard, "integrationDisconnect")
        verify(disconnect.visible)
        verify(!disconnect.disabled)
        disconnect.clicked()
        verify(pluginCard.saving)
        verify(disconnect.disabled)
        disconnect.clicked()
        const clearCalls = Api.waiting.filter(call => call.name === "ClearIntegration")
        compare(clearCalls.length, 1)
        compare(clearCalls[0].request.id, "plugin:secret")
        clearCalls[0].done({})
        verify(!pluginCard.saving)

        const webCard = createTemporaryObject(integration, test, {
            integration: { id: "lastfm", configured: true, connect: "CONNECT_KIND_WEB_SIGN_IN", fields: [] }
        })
        const webDisconnect = findChild(webCard, "integrationDisconnect")
        const webConnect = findChild(webCard, "integrationConnect")
        verify(webDisconnect.visible && webConnect.visible)
        webConnect.clicked()
        verify(webCard.saving)
        verify(webDisconnect.disabled && webConnect.disabled)
        Api.waiting.filter(call => call.name === "AuthenticateIntegration").pop().done({})
        verify(!webCard.saving)
    }
    function test_manual_update_and_failed_ui() {
        Store.configView = { config: { reduceAnimations: true, autoCheckUpdates: false } }
        const view = createTemporaryObject(language, test)
        const strips = createTemporaryObject(banner, test)
        const install = findChild(view, "updateInstall")
        const release = findChild(view, "updateRelease")
        const check = findChild(view, "updateCheck")
        const strip = findChild(strips, "updateStrip")

        const offer = { version: "2.5.0", installable: true, releaseUrl: "https://example.com/2.5.0" }
        Store.update = { failed: offer }
        verify(install.visible)
        compare(install.text, Api.t("update_retry"))
        verify(release.visible)
        verify(check.visible)
        install.clicked()
        compare(Api.waiting.filter(call => call.name === "InstallUpdate").length, 1)
        Store.updateRequested = false

        Store.update = { available: offer }
        verify(install.visible)
        compare(install.text, Api.t("update_install"))
        verify(release.visible)
        verify(!check.visible)

        Store.update = {}
        verify(!strip.visible)
        check.clicked()
        verify(view.checking)
        const upToDate = Api.waiting.filter(call => call.name === "CheckForUpdate").pop()
        verify(!!upToDate)
        upToDate.done({})
        verify(!view.checking)
        compare(Store.notice, Api.t("mac_up_to_date"))
        verify(!strip.visible)

        check.clicked()
        const found = Api.waiting.filter(call => call.name === "CheckForUpdate").pop()
        found.done({ available: offer })
        verify(!view.checking)
        compare(Nav.manualUpdateVersion, "2.5.0")
        verify(strip.visible)
    }
}
