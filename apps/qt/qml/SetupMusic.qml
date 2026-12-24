pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: music
    signal connected()
    signal restored()
    property var permanent: null
    property bool created: false
    property string previous: ""
    property var added: null
    readonly property var active: Store.activeSource
    readonly property bool canPass: !!active && !!(active.authenticated || active.anonymous)
        && (!active.capabilities?.scanFolders || Store.scanRoots.length > 0) && hasTracks
    property bool hasTracks: false
    property int libraryRead: 0
    property bool busy: false
    property bool connecting: false
    property bool slow: false
    property string error: ""
    property int revision: 0

    readonly property bool ready: !!(added?.authenticated || added?.anonymous)
    readonly property string blocker: {
        if (!added) return ""
        if (Store.network.internetDown && !added.worksOffline) return "network"
        if (added.state === "SOURCE_STATE_AUTH_EXPIRED") return "expired"
        if (!ready) return "login"
        if (added.state === "SOURCE_STATE_OFFLINE") return "offline"
        return ""
    }
    readonly property string status: {
        if (error) return error
        if (blocker === "network") return Api.t("error_network_down")
        if (blocker === "expired") return Api.t("playback_sign_in_again")
        if (blocker === "login") return Api.t("first_run_waiting_sign_in")
        if (blocker === "offline") return Api.t("onboarding_probe_unreachable", {url:added.detail || added.name})
        if (slow) return added?.detail ? Api.t("onboarding_connect_slow") + " " + added.detail
            : Api.t("onboarding_connect_slow_no_address")
        return Api.t("connecting")
    }

    property Timer delay: Timer {
        interval: 20000
        onTriggered: music.slow = true
    }
    property Connections changes: Connections {
        target: Store
        function onActiveSourceChanged() {
            if (!music.added || music.active?.id !== music.added.id || music.busy) return
            music.added = music.active
            if (music.connecting) music.advance()
        }
        function onJobFinished(job) {
            if (music.filling && music.kinds.includes(job.kind)) music.refreshSoon.restart()
        }
    }

    function checkLibrary() {
        const id = active?.id
        const check = ++libraryRead
        hasTracks = false
        if (!id) return
        Api.call("GetTracks", {page:{limit:1}}, reply => {
            if (music && music.libraryRead === check && music.active?.id === id) music.hasTracks = Number(reply.total) > 0
        }, Api.diagnostic("GetTracks"))
    }
    function choose(service) {
        permanent = Store.sources.find(source => source.permanent && source.service?.id === service.id) || null
        error = ""
    }
    function failed(reason) {
        busy = false
        error = reason.message || Api.t("library_read_failed")
    }
    function save(request) {
        if (busy || added) return
        busy = true
        error = ""
        previous = active?.id || ""
        const existingIds = Store.sources.map(source => source.id)
        const mine = ++revision
        Api.call("GetJobs", {}, reply => {
            if (!music || mine !== music.revision) return
            music.baseline = new Set((reply.jobs || []).map(job => job.id))
            const existing = music.permanent
            Api.call(existing ? "SetSourceSettings" : "UpsertSource",
                existing ? {id:existing.id, values:request.values} : request, source => {
                if (!music || mine !== music.revision) return
                music.created = !existing && !source.permanent && !existingIds.includes(source.id) && source.id !== music.previous
                music.added = source
                music.activate()
            }, music.failed)
        }, failed)
    }
    function activate() {
        busy = true
        error = ""
        slow = false
        delay.restart()
        const mine = revision
        function selected(source) {
            if (!music || mine !== music.revision) return
            music.busy = false
            music.connecting = true
            music.added = source
            Store.reload()
            if (!music.ready || music.blocker === "expired") Store.signIn(source)
            else if (!music.advance()) music.validate()
        }
        if (active?.id === added.id) selected(added)
        else Api.call("SelectSource", {id:added.id}, selected, failed)
    }
    function validate() {
        if (!added) return
        slow = false
        error = ""
        delay.restart()
        const mine = revision
        Api.call("ValidateSource", {id:added.id}, reply => {
            if (!music || mine !== music.revision || !music.connecting) return
            music.added = Object.assign({}, music.added, {state:reply.state})
            music.advance()
            Store.loadSources()
        }, reason => {
            if (music && mine === music.revision && music.connecting) music.failed(reason)
        })
    }
    function advance() {
        if (!connecting || blocker || added?.state !== "SOURCE_STATE_ONLINE") return false
        connecting = false
        delay.stop()
        slow = false
        error = ""
        connected()
        beginFill()
        return true
    }

    readonly property var kinds: added?.capabilities?.scanFolders ? ["JOB_KIND_SCAN"]
        : added?.capabilities?.sync ? ["JOB_KIND_LIBRARY_SYNC","JOB_KIND_PLAYLIST_SYNC","JOB_KIND_FAVORITES_SYNC"] : []
    property var baseline: new Set()
    property var running: []
    property var outcome: null
    property bool filling: false
    readonly property real progress: !running.length || running.some(row => !Number(row.total)) ? -1
        : running.reduce((sum,row) => sum + Math.min(1, (row.current || 0) / row.total), 0) / running.length
    readonly property string summary: outcome
        ? Api.t("onboarding_ready_summary", {tracks:outcome.tracks, albums:outcome.albums})
        : added ? Api.t("first_run_sync_hint") : Api.t("onboarding_ready_no_source", { page: Api.t("sources") })
    property Timer refreshSoon: Timer {
        interval: 800
        onTriggered: if (music.filling && !music.polling) music.inspect(false)
    }
    property bool polling: false
    function beginFill(retry = false) {
        outcome = null
        running = []
        filling = true
        inspect(true, retry)
    }
    function inspect(start, retry = false) {
        const mine = revision
        polling = true
        Api.call("GetJobs", {}, reply => {
            if (!music || mine !== music.revision) return
            const jobs = reply.jobs || []
            if (retry) music.baseline = new Set(jobs.map(job => job.id))
            const recent = jobs.filter(job => music.kinds.includes(job.kind) && !music.baseline.has(job.id))
            if (!recent.length && start && music.kinds.length) {
                music.launch()
                return
            }
            music.polling = false
            music.running = recent.filter(job => job.state === "JOB_STATE_RUNNING")
            if (music.running.length) music.refreshSoon.restart()
            else music.count(recent.every(job => job.state === "JOB_STATE_FINISHED"))
        }, () => {
            if (music && mine === music.revision) music.count(false)
        })
    }
    function launch() {
        const mine = revision
        let pending = kinds.length
        let failed = false
        function next(ok) {
            if (!music || mine !== music.revision) return
            if (!ok) failed = true
            if (--pending) return
            if (failed) music.count(false)
            else music.inspect(false)
        }
        for (const kind of kinds)
            Api.call("StartJob", {kind}, reply => {
                if (!music || mine !== music.revision) return
                music.baseline.delete(reply.jobId)
                next(true)
            }, () => next(false))
    }
    function count(ok) {
        const mine = revision
        filling = polling = false
        running = []
        const totals = {ok, tracks:0, albums:0}
        let pending = 2
        function settle(key, reply) {
            if (!music || mine !== music.revision) return
            if (!reply) totals.ok = false
            totals[key] = reply?.total || 0
            if (!--pending) music.outcome = totals
        }
        for (const [call,key] of [["GetTracks","tracks"],["GetAlbums","albums"]])
            Api.call(call, {page:{limit:1}}, reply => settle(key,reply), () => settle(key,null))
    }

    function undo() {
        if (busy || !added) return
        ++revision
        delay.stop()
        refreshSoon.stop()
        connecting = filling = polling = slow = false
        busy = true
        error = ""
        const source = added
        const original = permanent
        function restoredSource() {
            Store.reload()
            if (!music) return
            if (music.created) Store.raise(Api.t("onboarding_source_removed", {name:source.name}))
            music.added = music.outcome = null
            music.busy = music.created = false
            music.restored()
        }
        function remove() {
            if (original && original.id === source.id) {
                const values = [{key:"directories", value:JSON.stringify(Store.folderPaths(original))}]
                Api.call("SetSourceSettings", {id:source.id,values}, restoredSource, music.failed)
            } else if (music.created)
                Api.call("DeleteSource", {id:source.id}, restoredSource, music.failed)
            else restoredSource()
        }
        if (previous && previous !== source.id)
            Api.call("SelectSource", {id:previous}, remove, failed)
        else remove()
    }
}
