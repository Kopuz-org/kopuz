import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Notices"
    visible: true
    width: 760
    height: 560
    when: windowShown
    Component { id: toast; Toast {} }
    Component { id: tray; Tray { window: test } }
    function test_shuffle_start() {
        Api.waiting = []
        Store.playTracks([{key:"a"},{key:"b"}], null, true)
        verify(!("startIndex" in Api.waiting[0].request))
        Store.playTracks([{key:"a"},{key:"b"}], 1, true)
        compare(Api.waiting[1].request.startIndex, 1)
    }
    function test_unmute_from_zero() {
        Store.setVolume(0.7)
        Store.setVolume(0.3)
        Store.setVolume(0, true)
        Store.toggleMute()
        verify(Store.volume > 0 && !Store.muted)
        Store.setVolume(1)
    }
    function init() {
        UiPrefs.load([])
        Api.waiting = []
        Store.notices = []
        Store.unreadNotices = 0
        Store.track = null
        Store.configView = { config: { reduceAnimations: true } }
    }
    function test_repeat_data() { return [{ tag: "kopuz" }, { tag: "material" }] }
    function test_repeat(data) {
        Theme.forced = data.tag
        const stack = createTemporaryObject(toast, test)
        Store.raise("Same")
        Store.raise("Other")
        Store.raise("Same")
        compare(stack.records.length, 2)
        compare(stack.records[0].repeats, 2)
        compare(Store.notices[0].repeats, 2)
        compare(Store.unreadNotices, 2)
        verify(Nav.noticesMenu()[2].label.startsWith("×2"))
        compare(Store.unreadNotices, 0)
        stack.dismiss(stack.records[0])
        compare(stack.records.length, 1)
        for (let i = 0; i < 105; ++i) Store.raise("Message " + i)
        compare(Store.notices.length, 100)
        compare(Store.notices[0].text, "Message 104")
        const menu = Nav.noticesMenu()
        compare(menu.length, 102)
        menu[0].action()
        compare(Store.notices.length, 0)
    }
    function test_mutedJobsAndErrors() {
        const stack = createTemporaryObject(toast, test)
        UiPrefs.set("mutedJobs", ["JOB_KIND_SCAN"])
        UiPrefs.set("errors", false)
        Store.handle({jobFinished: {id: 1, kind: "JOB_KIND_SCAN", ok: true}})
        Store.raise("Failure", "NOTICE_LEVEL_ERROR")
        compare(Store.notices.length, 2)
        compare(stack.records.length, 0)
    }
    function test_retractAndExpire() {
        const stack = createTemporaryObject(toast, test)
        Api.failed("Gone", 14)
        Store.raise("Other", "NOTICE_LEVEL_ERROR", { timeout: 1 })
        Store.raise("Temporary", "NOTICE_LEVEL_INFO", { timeout: 25 })
        tryVerify(() => stack.records.length === 2)
        compare(stack.records[0].text, "Other")
        Store.notices = []
        Daemon.connected = true
        compare(stack.records.length, 1)
        Daemon.connected = false
        Store.handle({notice: {code: "spotify_pairing", message: "Ready"}})
        compare(stack.records[0].action.label, "cancel")
        Store.handle({notice: {code: "spotify_pairing_done"}})
        compare(stack.records.length, 1)
        compare(Store.notices.length, 0)
    }
    function test_trackChange() {
        const stack = createTemporaryObject(toast, test)
        const systemTray = createTemporaryObject(tray, test)
        UiPrefs.set("trackToast", "app")
        Store.track = { key: "t", title: "First", artist: "The Artist" }
        compare(stack.records[0].kind, "track")
        compare(stack.records[0].text, "First · The Artist")
        UiPrefs.set("trackToast", "desktop")
        Store.track = { key: "next", title: "Second", artist: "Artist" }
        verify(!systemTray.installed)
        compare(Daemon.desktopNotice, { title: "Second", artist: "Artist" })
    }
    function test_queueAndFavoriteUndo() {
        Store.queueLength = 1
        Store.playTracks([{key:"a"}], 0)
        Api.waiting.pop().done({})
        compare(Store.notice, "queue_replaced")
        compare(Store.noticeAction.timeout, 6000)
        Store.noticeAction.run()
        compare(Api.waiting.pop().request, { undoReplace: {} })
        Store.favorites = { a: true, b: true }
        Store.setFavorites(["a", "a", "b", "c"], false)
        const edits = Api.waiting.filter(job => job.name === "SetFavorite")
        compare(edits.length, 2)
        edits[0].done({})
        edits[1].done({})
        compare(Store.notice, "unfavorited_count")
        Store.noticeAction.run()
        compare(Store.favorites, { a: true, b: true })
    }
}
