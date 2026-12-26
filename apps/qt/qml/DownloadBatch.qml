pragma Singleton
import QtQuick
import Kopuz

QtObject {
    readonly property var job: Object.values(Store.jobs).find(item => item.kind === "JOB_KIND_DOWNLOAD") || null
    property string batchId: ""
    property var rows: []
    property var finished: null
    property bool announced: false
    property bool starting: false
    readonly property var failed: rows.filter(item => item.state === "DOWNLOAD_ITEM_FAILED")
    readonly property int done: rows.filter(item => item.state === "done").length
    readonly property string summary: Api.t("downloads_summary", { done, failed: failed.length })

    function clear(dismiss = false) {
        batchId = ""
        finished = null
        rows = []
        announced = dismiss
        Store.downloadStatuses = []
        Store.downloading = new Set()
    }
    function begin(id) {
        if (batchId === id) return
        clear()
        batchId = id
    }
    function start(keys, callback) {
        if (!keys.length || starting) {
            if (callback) callback()
            return
        }
        const source = Store.sourceId
        starting = true
        Api.call("StartDownloads", { keys }, reply => {
            starting = false
            if (source === Store.sourceId) {
                begin(reply.jobId || "")
                const byKey = new Map(rows.map(row => [row.key, row]))
                rows = keys.map(key => byKey.get(key) || { key })
                Store.refreshDownloads()
            }
            if (callback) callback()
        }, error => {
            starting = false
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
            if (callback) callback()
        })
    }
    function remove(keys, callback) {
        if (!keys.length) {
            if (callback) callback()
            return
        }
        const source = Store.sourceId
        const failed = []
        let problem
        let pending = keys.length
        function complete(key, error) {
            if (error) {
                problem = error
                failed.push(key)
            }
            if (--pending) return
            if (source === Store.sourceId) {
                Store.refreshDownloads()
                if (failed.length)
                    Store.retryError(problem, () => {
                        if (source === Store.sourceId) remove(failed)
                    })
            }
            if (callback) callback()
        }
        for (const key of keys)
            Api.call("RemoveDownload", { key }, () => complete(key), error => complete(key, error))
    }
    function retry() {
        start(failed.map(item => item.key))
    }
    function update(items) {
        if (announced) return
        // Finished keys disappear from the status RPC. Only stored copies count after a stop.
        const byKey = new Map(items.map(item => [item.key, item]))
        const next = []
        for (const row of rows) {
            if (byKey.has(row.key)) {
                next.push(byKey.get(row.key))
                byKey.delete(row.key)
            } else if (row.state === "DOWNLOAD_ITEM_FAILED") {
                next.push(row)
            } else if (!finished || Store.downloads.has(row.key) || finished.ok) {
                next.push({ key: row.key, state: "done" })
            }
        }
        rows = next.concat([...byKey.values()])
        if (!finished || starting) return
        announced = true
        const reason = finished.error?.message
        const message = rows.length ? summary : reason || Api.t("job_stopped")
        Store.raise(message, reason ? "NOTICE_LEVEL_ERROR" : "NOTICE_LEVEL_INFO",
                    { label: Api.t("view"), run: () => Nav.go("downloads") }, finished.kind)
    }
}
