import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "RequestFailures"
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
