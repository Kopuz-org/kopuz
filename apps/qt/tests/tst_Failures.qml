import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "RequestFailures"
    visible: true
    when: windowShown
    Component { id: main; Main { visible: false } }

    function init() {
        Daemon.page = "nosetup"
        Api.waiting = []
        UiPrefs.pendingWrites.clear()
    }

    function cleanup() {
        Store.pins = []
        Store.nowPlayingScale = 1
        Store.materialTopBar = false
        Nav.position = "top"
        Theme.forced = ""
    }
    function test_preferences_data() {
        const cases = []
        for (const style of ["kopuz", "material"])
            for (const key of ["library_sort", "nav_position", "pins", "nowPlayingScale", "materialTopBar", "window"])
                cases.push({ tag: style + "-" + key, style, key })
        return cases
    }
    function test_preferences(data) {
        Theme.forced = data.style
        switch (data.key) {
        case "library_sort": Nav.setLibrarySort("songs", {sort:"TRACK_SORT_TITLE"}); break
        case "nav_position": Nav.setPosition("left"); break
        case "pins": Store.setPins([{id:"a", kind:"artist", name:"Band", title:"Band"}]); break
        case "nowPlayingScale": Store.setNowPlayingScale(1.2); break
        case "materialTopBar": Store.setMaterialTopBar(true); break
        case "window":
            const view = createTemporaryObject(main, test, {visible:true})
            view.geometryRestored = true
            view.width = 920
            tryVerify(() => UiPrefs.pendingWrites.has("window"))
            break
        }
        const writes = () => Api.waiting.filter(c => c.name === "SetFrontendPrefs" && c.request.entries[0].key === data.key)
        const first = writes().pop()
        verify(!!first)
        first.fail({message:"Disk full"})
        compare(Store.notice, "Disk full")
        compare(Store.noticeLevel, "NOTICE_LEVEL_ERROR")
        compare(Store.noticeAction.label, "retry")
        Store.noticeAction.run()
        compare(writes().length, 2)
        compare(writes().pop().request, first.request)
        writes().pop().done({})
        verify(!UiPrefs.pendingWrites.has(data.key))
    }
    function test_retry_only_current_entries() {
        UiPrefs.save({scale:105, history:false})
        Api.waiting.pop().fail({message:"Unavailable"})
        const retry = Store.noticeAction
        UiPrefs.set("scale", 110)
        Api.waiting.pop().done({})
        retry.run()
        compare(Api.waiting.pop().request.entries, [{key:"ui.history", value:"false"}])
        UiPrefs.load([])
    }
    function test_auxiliary_diagnostic() {
        Api.diagnostic("GetGenres")({code:14})
        compare(Daemon.failedRequest, "GetGenres:14")
    }
    Component { id: sound; SettingsSound {} }
    Component { id: source; SourceForm {} }
    Component { id: settings; SettingsPage {} }
    Component { id: playback; SettingsPlayback {} }
    function test_validation_data() { return [{tag:"kopuz"},{tag:"material"}] }
    function test_sound_data() { return test_validation_data() }
    function test_sound(data) {
        Theme.forced = data.tag
        const pane = createTemporaryObject(sound, test)
        for (const name of ["PreviewEqualizer","PreviewReplayGain"]) {
            pane.preview(name, {preampDb:1})
            const old = Api.waiting.pop()
            pane.preview(name, {preampDb:2})
            Api.waiting.pop().fail({message:"Rejected"})
            compare(Store.notice, "Rejected")
            old.fail({message:"Old"})
            compare(Store.notice, "Rejected")
            Store.noticeAction.run()
            const retry = Api.waiting.pop()
            compare(retry.name, name)
            compare(retry.request.preampDb, 2)
        }
    }
    function test_source_data() { return test_validation_data() }
    function test_source(data) {
        Theme.forced = data.tag
        const form = createTemporaryObject(source, test)
        form.choose({id:"folders", name:{value:"Library"}, fields:[]})
        const calls = () => Api.waiting.filter(c => c.name === "CheckSourceDraft")
        tryVerify(() => calls().length === 1)
        calls()[0].fail({message:"Offline"})
        compare(form.checkError, "Offline")
        findChild(form, "retryDraft").clicked()
        tryVerify(() => calls().length === 2)
        calls()[1].done({})
        compare(form.checkError, "")
    }
    function test_nav_read() {
        const window = createTemporaryObject(main, test)
        window.adoptGpuiNav()
        Api.waiting.pop().fail({message:"Unavailable"})
        compare(Store.notice, "Unavailable")
        Store.noticeAction.run()
        const retry = Api.waiting.pop()
        compare(retry.request.frontend, "gpui")
        retry.done({prefs:[{key:"nav", value:'{"position":"left"}'}]})
        compare(Nav.position, "left")
        window.adoptGpuiNav()
        const old = Api.waiting.pop()
        Nav.setPosition("top")
        old.done({prefs:[{key:"nav", value:'{"position":"left"}'}]})
        compare(Nav.position, "top")
    }
    function test_reconnect() {
        Daemon.connected = true
        const window = createTemporaryObject(main, test)
        function request() {
            return Api.waiting.filter(c => c.name === "GetFrontendPrefs" && c.request.frontend === "qt").pop()
        }
        const old = request()
        Daemon.connected = false
        verify(!window.setupChecked && !Nav.setupDecided)
        Daemon.connected = true
        verify(window.setupChecked)
        old.done({prefs:[{key:"setup_complete", value:"true"}]})
        verify(!Nav.setupDecided)
        request().done({prefs:[{key:"setup_complete", value:"true"}]})
        verify(Nav.setupDecided && window.setupComplete)
    }
    function test_bad_reply() {
        let called = false
        let rejected
        for (const text of ["{","null","[]","false"]) {
            Api.complete("GetTracks", 200, text, () => called = true, e => rejected = e)
            verify(!called)
            compare(rejected.code, 15)
            compare(Daemon.failedRequest, "GetTracks:15")
        }
        let retried = false
        Api.complete("GetTracks", 200, "{", null, null, () => retried = true)
        Store.noticeAction.run()
        verify(retried)
        Daemon.received("{")
        compare(Daemon.failedRequest, "Subscribe:15")
        compare(Store.noticeAction.label, "retry")
        Store.noticeAction.run()
        compare(Store.notice, "refreshing_everything")
    }
    function test_playback_error() {
        const show = key => Store.show({row:{key}, error:{message:"Unavailable"}})
        show("a")
        compare(Store.playbackError, "Unavailable")
        Store.playbackError = ""
        show("a")
        compare(Store.playbackError, "")
        show("b")
        compare(Store.playbackError, "Unavailable")
        Store.show({})
    }
    function test_settings_data() { return test_validation_data() }
    function test_settings(data) {
        Theme.forced = data.tag
        Store.configView = {config:{reduceAnimations:true}}
        const page = createTemporaryObject(settings, test, {width:799,height:600})
        verify(page.compact)
        page.width = 800
        compare(page.compact, data.tag === "material")
        const pane = createTemporaryObject(playback, test)
        const smart = findChild(pane, "smartCrossfade")
        verify(!smart.visible)
        Store.configView = {config:{crossfadeSeconds:1}}
        verify(smart.visible)
    }
    function test_retry_config() {
        Store.loadConfig()
        Api.waiting.pop().fail({message:"Busy"})
        Store.noticeAction.run()
        const request = Api.waiting.pop()
        compare(request.name, "GetConfig")
        request.done({config:{reduceAnimations:true}})
        verify(Store.config.reduceAnimations)
    }
}
