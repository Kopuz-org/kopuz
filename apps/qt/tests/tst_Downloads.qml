import QtQuick
import QtTest
import Kopuz

TestCase {
    id: test
    name: "Downloads"
    width: 760
    height: 560
    visible: true
    when: windowShown
    Component { id: dialog; DownloadDialog {} }
    Component { id: page; DownloadsPage { anchors.fill: parent } }
    Component { id: toggle; DownloadToggle { trackKeys: ["a"] } }
    Component { id: row; TrackRow { width: test.width; track: ({ key: "a" }) } }
    readonly property var job: ({ id: "batch", kind: "JOB_KIND_DOWNLOAD", total: 3, current: 1 })
    function init() {
        Store.configView = { config: { reduceAnimations: true } }
        Store.jobs = {}
        Store.stopping = new Set()
        Store.capabilities = { downloads: true }
        Store.downloads = new Set()
        Store.notices = []
        DownloadBatch.clear()
        Api.waiting = []
    }
    function last(name) {
        const call = Api.waiting.filter(item => item.name === name).pop()
        verify(!!call, name)
        return call
    }
    function test_batch_data() { return [{tag:"kopuz"}, {tag:"material"}] }
    function test_batch(data) {
        Theme.forced = data.tag
        const downloads = createTemporaryObject(page, test)
        const button = createTemporaryObject(toggle, test)
        const track = createTemporaryObject(row, test)
        Store.handle({jobProgress:job})
        compare(downloads.job.total, 3)
        last("GetDownloadStatuses").done({items:[{key:"a",state:"DOWNLOAD_ITEM_DOWNLOADING"}, {key:"b"}, {key:"c"}]})
        last("GetDownloads").done({})
        verify(button.disabled)
        compare(button.icon, "")
        compare(DownloadBatch.rows.length, 3)
        Store.handle({jobFinished: Object.assign({error:{message:"1 failed"}}, job)})
        last("GetDownloads").done({keys:["a","c"]})
        last("GetDownloadStatuses").done({items:[{key:"b", state:"DOWNLOAD_ITEM_FAILED"}]})
        compare(button.icon, "delete")
        verify(findChild(track, "offlineMark").visible)
        compare(DownloadBatch.done, 2)
        compare(DownloadBatch.failed.length, 1)
        compare(Store.notice, "downloads_summary")
        compare(Store.noticeAction.label, "view")
        Store.noticeAction.run()
        compare(Nav.section, "downloads")
        DownloadBatch.retry()
        compare(last("StartDownloads").request.keys, ["b"])
        last("StartDownloads").fail({message:"Refused"})
        compare(DownloadBatch.failed.length, 1)
        DownloadBatch.clear(true)
        Store.refreshDownloads()
        last("GetDownloads").done({keys:["a","c"]})
        last("GetDownloadStatuses").done({items:[{key:"b",state:"DOWNLOAD_ITEM_FAILED"}]})
        compare(DownloadBatch.rows.length, 0)
        compare(Store.failedDownloads.length, 0)
        compare(Store.downloads.size, 2)
    }
    function test_cancel() {
        Store.handle({jobProgress:job})
        last("GetDownloadStatuses").done({items:[{key:"a"},{key:"b"}]})
        last("GetDownloads").done({})
        Store.stopJob(job.id)
        Store.handle({jobFinished:job})
        last("GetDownloads").done({keys:["a"]})
        last("GetDownloadStatuses").done({})
        compare(DownloadBatch.done, 1)
        compare(DownloadBatch.rows.length, 1)
    }
    function test_fastFinish() {
        DownloadBatch.start(["a"])
        Store.handle({jobFinished: Object.assign({ok:true}, job)})
        last("GetDownloadStatuses").done({})
        last("GetDownloads").done({keys:["a"]})
        last("StartDownloads").done({jobId:"batch"})
        last("GetDownloads").done({keys:["a"]})
        last("GetDownloadStatuses").done({})
        compare(DownloadBatch.done, 1)
        compare(Store.notices[0].repeats, 1)
    }
    function test_dialog_data() { return test_batch_data() }
    function test_dialog(data) {
        Theme.forced = data.tag
        const popup = createTemporaryObject(dialog, test)
        popup.show()
        tryCompare(popup, "opened", true)
        last("GetDownloadFormats").done({formats:[{value:"opus"},{value:"flac"}]})
        compare(popup.format, "opus")
        popup.text = "First"
        popup.search()
        const previous = last("SearchDownloads")
        popup.text = "Second"
        popup.search()
        last("SearchDownloads").done({candidates:[{url:"song",title:"New"}]})
        previous.done({})
        compare(popup.candidates[0].url, "song")
        popup.format = "flac"
        popup.fetch("song",false)
        compare(last("DownloadUrl").request.format, "flac")
        last("DownloadUrl").done({})
        verify(popup.fetched.has("song"))
        popup.fetch("bad", true)
        last("DownloadUrl").fail({message:"Invalid URL"})
        compare(popup.failure, "Invalid URL")
        popup.text = "Again"
        compare(popup.failure, "")
        popup.options()
        last("GetDownloaderSettings").done({fields:[{key:"embed", label:{value:"Embed"}, value:"false", kind:{tag:"FIELD_KIND_TAG_TOGGLE"}}]})
        popup.save("embed","true")
        compare(popup.answers.embed,"true")
        last("SetDownloaderSettings").fail({message:"Managed setting"})
        compare(popup.answers.embed,"false")
        compare(Store.notice,"Managed setting")
        popup.close()
        tryCompare(popup, "opened", false)
    }
    function test_history_retry_and_batch_busy_callback() {
        const downloads = createTemporaryObject(page, test)
        last("GetDownloaderHistory").done({ entries: [{ url: "https://example.com/a", title: "Track A", format: "opus", state: "DOWNLOAD_STATE_FAILED", error: "Timeout" }] })
        waitForRendering(downloads)
        const retryBtn = findChild(downloads, "retryUrlDownload")
        verify(!!retryBtn && retryBtn.visible && !retryBtn.disabled)
        retryBtn.clicked()
        verify(retryBtn.disabled)
        retryBtn.clicked()
        compare(Api.waiting.filter(call => call.name === "DownloadUrl").length, 1)
        last("DownloadUrl").fail({ message: "Still offline" })
        verify(!retryBtn.disabled)
        compare(Store.notice, "Still offline")

        let firstDone = 0
        let busyDone = 0
        let emptyDone = 0
        DownloadBatch.start([], () => ++emptyDone)
        compare(emptyDone, 1)
        DownloadBatch.start(["a"], () => ++firstDone)
        verify(DownloadBatch.starting)
        DownloadBatch.start(["b"], () => ++busyDone)
        compare(busyDone, 1)
        last("StartDownloads").done({ jobId: "j1" })
        compare(firstDone, 1)

        const cachedRow = createTemporaryObject(row, test, { track: { key: "c", cached: true } })
        verify(findChild(cachedRow, "offlineMark").visible)
    }
}
