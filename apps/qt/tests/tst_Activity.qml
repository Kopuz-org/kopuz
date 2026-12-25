import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Activity"
    width: 760
    height: 560
    visible: true
    when: windowShown
    Component { id: buttons; StatusCluster {} }
    function init() {
        UiPrefs.load([])
        Store.configView = { config: { reduceAnimations: true } }
        Store.capabilities = { scanFolders: true }
        Store.notices = []
        Store.jobs = {}
        Store.stopping = new Set()
        Store.recentJobs = []
        Api.waiting = []
    }
    function test_active_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_active(data) {
        Theme.forced = data.tag
        const cluster = createTemporaryObject(buttons, test)
        const popup = findChild(cluster, "activityPopup")
        mouseClick(findChild(cluster, "openActivity"))
        tryCompare(popup, "opened", true)
        compare(popup.entries.length, 0)
        Store.handle({jobProgress: {id:"scan", kind:"JOB_KIND_SCAN", current:1, total:6, automatic:true}})
        compare(cluster.running, 1)
        verify(popup.scanning)
        verify(popup.entries[0].automatic)
        Store.stopJob("scan")
        Store.stopJob("scan")
        verify(Store.stopping.has("scan"))
        compare(Api.waiting.filter(call => call.name === "CancelJob").length, 1)
        Store.handle({jobFinished: {id:"scan", kind:"JOB_KIND_SCAN", automatic:true, ok:true}})
        compare(cluster.running, 0)
        compare(Store.notices.length, 0)
        compare(popup.entries[0].outcome, "job_done")
        verify(popup.entries[0].expires > Date.now() + 4500)
        Store.handle({jobFinished: {id:"sync", kind:"JOB_KIND_LIBRARY_SYNC", automatic:true, error:{message:"No connection"}}})
        compare(Store.notices[0].text, "No connection")
        compare(popup.entries[1].outcome, "No connection")
        popup.close()
        tryCompare(popup, "opened", false)
    }
    function test_download_badges() {
        const cluster = createTemporaryObject(buttons, test)
        Store.capabilities = { downloads:true }
        const reply = Api.waiting.filter(call => call.name === "GetDownloadStatuses").pop()
        reply.done({items:[{key:"one"}, {key:"two",state:"DOWNLOAD_ITEM_FAILED"}]})
        compare(cluster.pending, 1)
        compare(cluster.failed, 1)
        compare(findChild(cluster,"openDownloads").tip, "downloads_status")
    }
}
