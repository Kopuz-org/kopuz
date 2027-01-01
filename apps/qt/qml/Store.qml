pragma Singleton
import QtQuick
import Kopuz

Item {
    id: store
    visible: false

    readonly property bool connected: Daemon.connected
    property var track: null
    property bool playing: false
    property int toggleSerial: 0
    property bool opening: false
    property var playbackToken: null
    /** During a crossfade the outgoing song stays on screen, so positions carry its token. */
    property var visibleToken: null
    property real stateRevision: 0
    property real stateAt: 0
    property bool catchingUp: false
    property var buffered: []
    readonly property bool canSeek: !!track && !opening && durationMs > 0 && track.seekable !== false
    readonly property string shuffleLabel: Api.t(shuffle ? "shuffle_on" : "shuffle_off")
    readonly property string repeatLabel: Api.t(loop === "LOOP_MODE_QUEUE" ? "repeat_queue"
        : loop === "LOOP_MODE_TRACK" ? "repeat_track" : "repeat_off")
    readonly property real volumeStep: UiPrefs.values.wheelVolumeOff ? 0 : config.volumeScrollStep ?? 0.05
    property bool external: false
    property string externalDevice
    property real volume: 1
    property bool muted: false
    property bool shuffle: false
    property string loop: "LOOP_MODE_NONE"
    property var queueContext: ({})
    property int queueIndex: -1
    property int queueLength: 0
    property real queueRevision: 0
    property real queueEpoch: 0
    property real speed: 1
    property real latencyMs: 0
    property var output: null

    property var sources: []
    property var activeSource: null
    property var capabilities: ({})
    readonly property bool canDiscover: !!capabilities.discover || !!capabilities.completePlayHistory
        || (capabilities.pages || []).some(page => page.landing)
    property var playlists: []
    property var favorites: ({})
    property var askedArtwork: ({})
    property var generations: ({})
    property var network: ({})
    property var jobs: ({})
    property var stopping: new Set()
    function stopJob(id) {
        if (stopping.has(id) || !jobs[id]) return
        stopping = new Set(stopping).add(id)
        Api.call("CancelJob", { id }, null, error => {
            releaseJob(id)
            raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }
    function releaseJob(id) {
        if (!stopping.has(id)) return
        const next = new Set(stopping)
        next.delete(id)
        stopping = next
    }
    property var recentJobs: []
    function jobName(kind) {
        return UiPrefs.jobKinds.find(item => item.id === kind)?.label || Api.t("activity")
    }
    function rememberJob(job) {
        const outcome = job.error?.message || Api.t(job.ok ? "job_done" : "job_stopped")
        const entry = Object.assign({ outcome, expires: Date.now() + 5000 }, job)
        recentJobs = recentJobs.filter(item => item.id !== job.id).concat([entry])
        expireJobs.schedule()
    }
    Timer {
        id: expireJobs
        function schedule() {
            if (!store.recentJobs.length) return
            interval = Math.max(1, store.recentJobs[0].expires - Date.now())
            restart()
        }
        onTriggered: {
            store.recentJobs = store.recentJobs.filter(item => item.expires > Date.now())
            schedule()
        }
    }
    signal jobFinished(var job)
    signal uploaded(string sourceId)
    readonly property bool offlineReads: offline && !!activeSource && !activeSource.worksOffline
    property var downloads: new Set()
    property var downloading: new Set()
    property var downloadStatuses: []
    readonly property var failedDownloads: downloadStatuses.filter(item => item.state === "DOWNLOAD_ITEM_FAILED")
    property int downloadRead: 0

    function refreshDownloads() {
        const mine = ++downloadRead
        if (!capabilities.downloads) {
            downloads = new Set()
            downloading = new Set()
            downloadStatuses = []
            return
        }
        let stored = false
        let statuses = false
        function merge() {
            if (mine === downloadRead && stored && statuses)
                DownloadBatch.update(downloadStatuses)
        }
        Api.call("GetDownloads", {}, reply => {
            if (mine !== downloadRead) return
            downloads = new Set(reply.keys || [])
            stored = true
            merge()
        }, error => {
            if (mine !== downloadRead) return
            stored = true
            merge()
            retryError(error, store.refreshDownloads)
        })
        Api.call("GetDownloadStatuses", {}, reply => {
            if (mine !== downloadRead) return
            downloadStatuses = DownloadBatch.announced && !DownloadBatch.batchId ? [] : reply.items || []
            downloading = new Set(downloadStatuses.filter(item => item.state !== "DOWNLOAD_ITEM_FAILED").map(item => item.key))
            statuses = true
            merge()
        }, error => {
            if (mine !== downloadRead) return
            statuses = true
            merge()
            retryError(error, store.refreshDownloads)
        })
    }
    onCapabilitiesChanged: refreshDownloads()
    Timer {
        id: downloadRefresh
        interval: 500
        onTriggered: store.refreshDownloads()
    }
    property var configView: ({})
    property var delayedConfig: ({})
    readonly property var config: Object.assign({}, configView.config || {}, delayedConfig)
    signal configSaved(string name)
    property Timer configTimer: Timer {
        interval: 600
        onTriggered: store.flushConfig()
    }
    function queueSetting(name, value) {
        delayedConfig = Object.assign({}, delayedConfig, { [name]: value })
        configTimer.restart()
    }
    function flushConfig() {
        configTimer.stop()
        const changes = delayedConfig
        if (!Object.keys(changes).length) return
        writeConfig(changes)
        delayedConfig = {}
    }
    property var update: ({})
    property bool updateRequested: false
    signal restartRequested()
    onUpdateChanged: {
        if (update.failed)
            updateRequested = false
        if (update.ready !== undefined && updateRequested) {
            updateRequested = false
            restartRequested()
        }
    }
    function installUpdate() {
        if (updateRequested) return
        updateRequested = true
        Api.call("InstallUpdate", { appPid: Daemon.pid() }, null, error => {
            updateRequested = false
            raise(error.message, "NOTICE_LEVEL_ERROR")
            Api.call("GetUpdateStatus", {}, reply => update = reply, Api.diagnostic("GetUpdateStatus"))
        })
    }

    property string playbackError: ""
    property string lastPlaybackError: ""
    function showError(error) {
        const source = activeSource?.name || Application.displayName
        const keys = {
            ERROR_CODE_SOURCE_AUTH_EXPIRED: "playback_error_session_expired",
            ERROR_CODE_SOURCE_CHALLENGED: "playback_error_challenged",
            ERROR_CODE_SOURCE_REFUSED: "playback_error_refused",
            ERROR_CODE_SOURCE_UNREACHABLE: "playback_error_unreachable",
            ERROR_CODE_ITEM_UNAVAILABLE: "playback_error_unavailable"
        }
        const key = keys[error?.code]
        const message = key ? Api.t(key, { source }) : error?.message || ""
        if (lastPlaybackError !== message) {
            lastPlaybackError = message
            playbackError = message
        }
    }


    property real anchorMs: 0
    property real anchorAt: 0
    property bool anchorPlaying: false
    property real clockOffset: 0

    property string notice: ""
    property string noticeLevel: "NOTICE_LEVEL_INFO"
    signal toastRequested(var record)
    signal retracted(string kind)

    readonly property real durationMs: track && track.durationMs ? track.durationMs : 0

    /** The position goes last: whoever follows it reads the other two. */
    function setAnchor(ms, at, playing) {
        anchorAt = at
        anchorPlaying = playing
        anchorMs = ms
    }

    property bool clockSet: false
    function positionMs() {
        let ms = anchorMs
        if (anchorPlaying)
            ms += Math.max(0, (Date.now() + clockOffset - anchorAt) * (speed > 0 ? speed : 1))
        return durationMs > 0 ? Math.min(ms, durationMs) : ms
    }

    function generation(table) {
        return generations[table] || 0
    }

    function playingAlbum(id) { return !!id && track?.albumId === id }
    function playingArtist(key) { return !!key && !!track?.credits?.some(credit => credit.key === key) }

    function isFavorite(key) {
        return favorites[key] === true
    }

    property var notices: []
    property int unreadNotices: 0
    property var noticeAction: null
    function raise(text, level, action, kind = "") {
        notice = text
        noticeLevel = level || "NOTICE_LEVEL_INFO"
        noticeAction = action || null
        const previous = notices.find(item => item.text === text)
        const record = { text, level: noticeLevel, at: Date.now(), kind, repeats: (previous?.repeats || 0) + 1 }
        notices = [record].concat(notices.filter(item => item.text !== text)).slice(0, 100)
        unreadNotices = Math.min(notices.length, unreadNotices + 1)
        if ((record.level !== "NOTICE_LEVEL_ERROR" || UiPrefs.values.errors) && !UiPrefs.values.mutedJobs.includes(kind))
            toastRequested(Object.assign({ action: noticeAction }, record))
    }
    function raiseUndo(text, run) {
        raise(text, "NOTICE_LEVEL_INFO", { label: Api.t("undo"), timeout: 6000, run })
    }
    function retryError(error, retry) {
        raise(error.message || Api.t("settings_read_failed"), "NOTICE_LEVEL_ERROR",
            { label: Api.t("retry"), run: retry })
    }
    function retract(kind) {
        notices = notices.filter(item => item.kind !== kind)
        unreadNotices = Math.min(unreadNotices, notices.length)
        retracted(kind)
    }

    Connections {
        target: Daemon
        function onReceived(json) {
            const event = Api.decode(json)
            if (!event || !Object.keys(event).length) {
                Daemon.reportFailure("Subscribe", 15)
                store.retryError({}, store.refreshPages)
                return
            }
            store.handle(event)
        }
        function onConnectedChanged() {
            store.stateRevision = store.stateAt = 0
            store.catchingUp = false
            if (Daemon.connected) {
                store.retract("daemon_gone")
                store.reload()
            } else {
                store.setAnchor(store.positionMs(), store.anchorAt, false)
                store.playing = false
                store.opening = false
                store.switchingTo = ""
                store.pendingSource = ""
                store.browserSource = ""
                store.jobs = {}
                store.stopping = new Set()
                store.pendingConfigEdits = 0
                store.configTimer.stop()
                store.delayedConfig = {}
                ++store.prefsSerial
                store.prefsInFlight = false
                store.prefsWaiters = []
            }
        }
        function onBaseChanged() {
            if (Daemon.connected)
                store.reload()
        }
    }

    Connections {
        target: Api
        function onFailed(message, code) {
            store.raise(message, "NOTICE_LEVEL_ERROR", null, code === 14 ? "daemon_gone" : "")
        }
    }

    function handle(event) {
        if (event.playerState) {
            show(event.playerState)
        } else if (event.buffered) {
            if (playbackToken !== null && event.buffered.token === playbackToken)
                buffered = event.buffered.ranges || []
        } else if (event.position) {
            if ((event.position.token || 0) === visibleToken)
                setAnchor(event.position.positionMs || 0, event.position.atMs || 0, !!event.position.playing)
            else
                catchUp()
        } else if (event.queueChanged) {
            if (event.queueChanged.rev !== queueRevision)
                queueRevision = event.queueChanged.rev
        } else if (event.libraryInvalidated) {
            const table = event.libraryInvalidated.table
            bump([table])
            if (capabilities.downloads && table === "TABLE_TRACKS" && !downloadRefresh.running)
                downloadRefresh.start()
            if (table === "TABLE_FAVORITES")
                loadFavorites()
            else if (table === "TABLE_PLAYLISTS" || table === "TABLE_FOLDERS")
                loadPlaylists()
            else if (table === "TABLE_SERVERS")
                loadSources()
        } else if (event.sourceStatus) {
            loadSources()
        } else if (event.frontendPrefsChanged) {
            const change = event.frontendPrefsChanged
            if (change.frontend === "qt" && change.keys?.includes("ui.shortcuts"))
                UiPrefs.refreshShortcuts()
        } else if (event.configChanged) {
            loadSources()
            if (!pendingConfigEdits)
                loadConfig()
        } else if (event.jobProgress) {
            const next = Object.assign({}, jobs)
            if (event.jobProgress.kind === "JOB_KIND_DOWNLOAD") {
                if (DownloadBatch.batchId !== event.jobProgress.id) {
                    DownloadBatch.begin(event.jobProgress.id)
                    refreshDownloads()
                } else if (!downloadRefresh.running) {
                    downloadRefresh.start()
                }
            }
            next[event.jobProgress.id] = event.jobProgress
            jobs = next
        } else if (event.jobFinished) {
            const next = Object.assign({}, jobs)
            delete next[event.jobFinished.id]
            jobs = next
            const job = event.jobFinished
            rememberJob(job)
            releaseJob(job.id)
            jobFinished(job)
            if (job.kind === "JOB_KIND_DOWNLOAD" && capabilities.downloads) {
                downloadRefresh.stop()
                DownloadBatch.begin(job.id)
                DownloadBatch.finished = job
                refreshDownloads()
                return
            }
            const kind = UiPrefs.jobKinds.find(item => item.id === job.kind)
            if (kind && (!job.automatic || !job.ok))
                raise(job.error?.message || Api.t(job.ok ? "job_finished" : "job_failed", { job: kind.label }),
                      job.ok ? "NOTICE_LEVEL_INFO" : "NOTICE_LEVEL_ERROR", null, job.kind)
        } else if (event.notice) {
            const { code, message, level } = event.notice
            if (code === "spotify_pairing_done") {
                retract("spotify_pairing")
                return
            }
            const label = Api.t(code)
            const text = message || (label === code ? Api.t("error_code_internal", { detail: code.replace(/_/g, " ") }) : label)
            const action = code === "spotify_pairing" ? { label: Api.t("cancel"), run: () => Api.call("Stop", {}) } : null
            raise(text, level, action, code)
        } else if (event.update) {
            update = event.update
        } else if (event.networkStatus) {
            network = event.networkStatus
        } else if (event.resync !== undefined) {
            reload()
        }
    }

    function catchUp() {
        if (catchingUp)
            return
        catchingUp = true
        Api.call("GetPlayerState", {}, state => {
            store.catchingUp = false
            store.show(state)
        }, error => {
            store.catchingUp = false
            Api.diagnostic("GetPlayerState")(error)
        })
    }

    function show(state) {
        const revision = state.rev || 0
        if (revision < stateRevision || revision === stateRevision && state.nowMs < stateAt)
            return
        stateRevision = revision
        stateAt = state.nowMs || 0
        const token = state.intent?.loading?.token ?? state.intent?.committed?.token ?? null
        visibleToken = state.fading ? state.fading.fromToken || 0 : token
        const row = state.fading?.row || state.row || null
        if (row?.key !== track?.key || token !== playbackToken)
            playbackError = lastPlaybackError = ""
        showError(state.error)
        const offset = (state.nowMs || 0) - Date.now()
        if (!clockSet || offset > clockOffset || clockOffset - offset > 1000) {
            clockOffset = offset
            clockSet = true
        }
        const anchor = state.position || {}
        setAnchor(anchor.ms || 0, anchor.atMs || 0, !!anchor.playing)
        if ((state.external !== undefined) !== external)
            external = state.external !== undefined
        opening = !!state.intent?.loading
        playbackToken = token
        const nextBuffered = state.buffered || []
        if (nextBuffered.length !== buffered.length || (nextBuffered.length > 0 && JSON.stringify(nextBuffered) !== JSON.stringify(buffered)))
            buffered = nextBuffered
        if (row?.key !== track?.key || row?.title !== track?.title || row?.artwork?.version !== track?.artwork?.version || JSON.stringify(row) !== JSON.stringify(track))
            track = row
        const now = state.phase === "PHASE_PLAYING" || opening
        if (now !== playing)
            playing = now
        if (state.volume !== volume)
            volume = state.volume || 0
        if (!!state.muted !== muted)
            muted = !!state.muted
        if (catalogPlaying && track && !catalogKeys.has(track.key))
            catalogPlaying = ""
        const queue = state.queue || {}
        if (JSON.stringify(queue.context || {}) !== JSON.stringify(queueContext))
            queueContext = queue.context || {}
        if (!!queue.shuffle !== shuffle)
            shuffle = !!queue.shuffle
        if ((queue.loop || "LOOP_MODE_NONE") !== loop)
            loop = queue.loop || "LOOP_MODE_NONE"
        if ((queue.length || 0) !== queueLength)
            queueLength = queue.length || 0
        const index = queue.index === undefined ? -1 : queue.index
        if (index !== queueIndex)
            queueIndex = index
        if ((queue.rev || 0) !== queueRevision)
            queueRevision = queue.rev || 0
        speed = state.speed > 0 ? state.speed : 1
        const sleep = state.sleep || {}
        sleepEndOfTrack = !!sleep.endOfTrack
        sleepAt = sleep.deadline ? sleep.deadline.atMs - clockOffset : 0
        sleepMinutes = sleep.deadline ? sleep.deadline.durationMs / 60000 : 0
        latencyMs = state.outputLatencyMs || 0
        externalDevice = state.external?.device || ""
        const route = state.output || null
        if (JSON.stringify(route) !== JSON.stringify(output))
            output = route
    }

    function bump(tables) {
        const next = Object.assign({}, generations)
        for (const table of tables)
            next[table] = (next[table] || 0) + 1
        generations = next
    }

    signal pagesRefreshed()
    signal jobsSynced()
    property int sourcesSerial: 0
    function refreshPages() {
        CatalogCache.clear()
        reload()
        pagesRefreshed()
        raise(Api.t("refreshing_everything"))
    }
    function reload(targetSource = "") {
        if (!Daemon.base)
            return
        Api.retryRead("GetPlayerState", {}, show)
        loadSources()
        loadPlaylists(targetSource)
        loadFavorites(targetSource)
        loadPins()
        loadConfig()
        Api.retryRead("GetJobs", {}, reply => {
            const next = {}
            for (const job of reply.jobs || [])
                if (job.state === "JOB_STATE_RUNNING" || !job.state)
                    next[job.id] = job
            jobs = next
            if (DownloadBatch.job) {
                DownloadBatch.begin(DownloadBatch.job.id)
                refreshDownloads()
            }
            stopping = new Set([...stopping].filter(id => !!next[id]))
            jobsSynced()
        })
        checkBrowser()
        Api.retryRead("GetNetworkStatus", {}, reply => network = reply)
        Api.call("GetUpdateStatus", {}, reply => update = reply, Api.diagnostic("GetUpdateStatus"))
        bump(["TABLE_TRACKS", "TABLE_ALBUMS", "TABLE_ARTISTS", "TABLE_PLAYLISTS", "TABLE_FOLDERS", "TABLE_FAVORITES", "TABLE_RECENTS", "TABLE_STATIONS", "TABLE_SERVERS", "TABLE_HUB", "TABLE_PLUGINS"])
        queueEpoch += 1
    }

    function loadSources() {
        const mine = ++sourcesSerial
        Api.retryRead("GetSources", {}, reply => {
            if (mine !== sourcesSerial)
                return
            sources = reply.sources || []
            const active = sources.find(source => source.active) || null
            if (activeSource && activeSource.id !== active?.id) {
                showError(null)
                askedArtwork = {}
            }
            if (!pendingSource || active?.id === pendingSource)
                pendingSource = ""
            activeSource = active
            capabilities = active ? active.capabilities || {} : {}
        })
    }

    property var automaticSyncs: ({})
    function syncOnce(kind) {
        if (!activeSource || !activeSource.authenticated || !capabilities.sync || offline)
            return
        const key = activeSource.id + ":" + kind
        if (automaticSyncs[key] || Object.values(jobs).some(job => job.kind === kind))
            return
        automaticSyncs[key] = true
        startJob(kind)
    }

    readonly property bool offline: ["OFFLINE_MODE_AUTOMATIC", "OFFLINE_MODE_REQUESTED"].includes(network.offlineMode)
    readonly property var scanRoots: folderPaths(activeSource)
    function folderPaths(source) {
        const field = source && (source.settings || []).find(item => item.key === "directories")
        try {
            const paths = JSON.parse(field && field.value || "[]")
            return Array.isArray(paths) ? paths : []
        } catch (error) {
            return []
        }
    }

    function editRegistry(entry, remove, done = null) {
        if (remove && entry.isDefault) return
        const op = remove ? {remove:{url:entry.url}} : {put:entry}
        function failed(reason) {
            store.raise(reason, "NOTICE_LEVEL_ERROR")
            if (done) done(false)
        }
        Api.call("EditConfig", {edits:[{radioRegistries:op}]}, report => {
            if (report.view) store.configView = report.view
            const result = report.outcomes?.[0]
            if (result?.locked !== undefined || result?.invalid) {
                failed(result.invalid?.reason || Api.t("error_setting_locked"))
                return
            }
            if (remove) {
                store.raiseUndo(Api.t("radio_registry_removed",{url:entry.url}), () => {
                    if (!(store.config.radioRegistries || []).some(row => row.url === entry.url))
                        store.editRegistry(entry,false)
                })
            }
            if (done) done(true)
        }, error => failed(error.message))
    }

    function changeFolder(id, folder, adding, complete = null) {
        function failed(error) {
            store.raise(error.message, "NOTICE_LEVEL_ERROR")
            if (complete) complete(false)
        }
        // Undo can outlive the pane. Merge into the source's latest folders.
        Api.call("GetSources", {}, reply => {
            const source = (reply.sources || []).find(item => item.id === id)
            if (!source?.capabilities?.browseFolders) {
                failed({message:Api.t("library_read_failed")})
                return
            }
            const paths = store.folderPaths(source)
            if (paths.includes(folder) === adding) {
                if (complete) complete(true)
                return
            }
            const next = adding ? paths.concat(folder) : paths.filter(path => path !== folder)
            Api.call("SetSourceSettings", {id, values:[{key:"directories", value:JSON.stringify(next)}]}, () => {
                store.loadSources()
                if (!adding)
                    store.raiseUndo(Api.t("folder_removed", {folder}), () => store.changeFolder(id, folder, true))
                if (complete) complete(true)
            }, failed)
        }, failed)
    }

    property string playlistsError: ""
    property int playlistRead: 0
    property bool playlistsLoaded: false
    property string playlistSource: ""
    property string playlistRequestSource: ""
    function loadPlaylists(targetSource = "") {
        const mine = ++playlistRead
        const source = targetSource || pendingSource || sourceId
        playlistRequestSource = source
        playlistsError = ""
        Api.call("GetPlaylists", {}, reply => {
            if (mine !== playlistRead)
                return
            playlists = reply.playlists || []
            playlistFolders = reply.folders || []
            playlistsLoaded = true
            playlistSource = source
        }, error => {
            if (mine !== playlistRead)
                return
            playlistsError = error.message || Api.t("library_read_failed")
            if (playlistsLoaded && playlistSource !== source) {
                playlists = []
                playlistFolders = []
                playlistsLoaded = false
                playlistSource = ""
            }
        })
    }

    property int favoritesRead: 0
    property string favoritesSource: ""
    property string favoritesRequestSource: ""
    function loadFavorites(targetSource = "") {
        const mine = ++favoritesRead
        const source = targetSource || pendingSource || sourceId
        favoritesRequestSource = source
        Api.retryRead("GetFavorites", {}, reply => {
            if (mine !== favoritesRead)
                return
            const next = {}
            for (const key of reply.refs || [])
                next[key] = true
            for (const key of songActions.keys())
                if (!!next[key] !== !!favorites[key])
                    syncHeart(key, !!next[key])
            favorites = next
            favoritesSource = source
        })
    }

    property int configRead: 0
    function loadConfig() {
        if (pendingConfigEdits > 0)
            return
        const mine = ++configRead
        Api.retryRead("GetConfig", {}, reply => {
            if (mine !== configRead || pendingConfigEdits > 0)
                return
            configView = reply
        })
    }

    property int pendingConfigEdits: 0
    function setConfig(name, value) {
        writeConfig({ [name]: value })
    }
    function writeConfig(changes) {
        ++pendingConfigEdits
        ++configRead
        const names = Object.keys(changes)
        const edits = names.map(name => ({ [name]: name === "logCollectionEnabled" ? { value: changes[name] } : changes[name] }))
        const values = Object.assign({}, changes)
        if ("outputDevice" in values) values.outputDevice = values.outputDevice.value || ""
        configView = Object.assign({}, configView, {config:Object.assign({}, configView.config || {}, values)})
        Api.call("EditConfig", { edits }, report => {
            pendingConfigEdits = Math.max(0, pendingConfigEdits - 1)
            if (report.view && !pendingConfigEdits) configView = report.view
            for (const [index, outcome] of (report.outcomes || []).entries()) {
                if (outcome.applied !== undefined) configSaved(names[index])
                else if (outcome.locked !== undefined)
                    raise(Api.t("error_setting_locked"), "NOTICE_LEVEL_WARNING")
                else if (outcome.invalid)
                    raise(outcome.invalid.reason, "NOTICE_LEVEL_ERROR")
            }
        }, error => {
            pendingConfigEdits = Math.max(0, pendingConfigEdits - 1)
            raise(error.message, "NOTICE_LEVEL_ERROR")
            if (!pendingConfigEdits)
                loadConfig()
        })
    }

    function lockFor(name) {
        const key = "SETTING_KEY_" + name.replace(/([A-Z])/g, "_$1").toUpperCase()
        const lock = (configView.locks || []).find(item => item.key === key)
        if (!lock)
            return ""
        if (lock.managedFile)
            return Api.t("setting_locked_by_file", {path:lock.managedFile})
        if (lock.dropIn)
            return Api.t("setting_locked_by_dropin", {path:lock.dropIn})
        if (lock.envVar)
            return Api.t("setting_locked_by_env", {var:lock.envVar})
        return Api.t("mac_locked")
    }

    function startJob(kind) {
        Api.call("StartJob", { kind: kind })
    }

    readonly property string trackVersion: !capabilities.musicVideos || !track || !track.counterpart ? ""
        : track.counterpart.version === "TRACK_VERSION_VIDEO" ? "TRACK_VERSION_SONG" : "TRACK_VERSION_VIDEO"
    function setVersion(version) { Api.call("SetVersion", { version: version }) }

    function toggle() {
        const serial = ++toggleSerial
        const was = playing
        const previous = track?.key
        playing = !was
        Api.call("Toggle", {}, null, error => {
            if (store.toggleSerial === serial && store.track?.key === previous) {
                store.playing = was
                Api.call("GetPlayerState", {}, state => {
                    if (store.toggleSerial === serial && store.track?.key === previous)
                        store.show(state)
                }, Api.diagnostic("GetPlayerState"))
            }
            store.raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }
    function next() { Api.call("Next", {}) }
    function previous() { Api.call("Previous", {}) }

    function seek(ms) {
        setAnchor(Math.max(0, durationMs > 0 ? Math.min(durationMs, ms) : ms), Date.now() + clockOffset, anchorPlaying)
        Api.call("Seek", { positionMs: Math.round(anchorMs) })
    }

    property real audible: 0.5
    function setVolume(value, dragging = false) {
        if (!dragging && volume > 0)
            audible = volume
        muted = false
        // Steps leave a remainder too small to hear, which is still zero.
        volume = value < 0.005 ? 0 : Math.min(1, value)
        Api.call("SetVolume", { volume: volume })
    }

    function toggleMute() {
        if (!volume) {
            setVolume(Math.max(0.1, audible))
            return
        }
        muted = !muted
        Api.call("SetMuted", { muted: muted })
    }

    function toggleShuffle() {
        shuffle = !shuffle
        Api.call("SetMode", { shuffle: shuffle })
    }

    function cycleLoop() {
        loop = loop === "LOOP_MODE_QUEUE" ? "LOOP_MODE_TRACK" : loop === "LOOP_MODE_TRACK" ? "LOOP_MODE_NONE" : "LOOP_MODE_QUEUE"
        Api.call("SetMode", { loop: loop })
    }

    function setFavorite(key, favorite) {
        setFavorites([key], favorite)
    }
    function setFavorites(keys, favorite) {
        const changed = Array.from(new Set(keys)).filter(key => isFavorite(key) !== favorite)
        if (!changed.length)
            return
        const next = Object.assign({}, favorites)
        for (const key of changed) {
            if (favorite)
                next[key] = true
            else
                delete next[key]
        }
        favorites = next
        const removed = []
        let pending = changed.length
        let rejected = false
        function complete(key, ok) {
            if (ok) {
                syncHeart(key, favorite)
                if (!favorite) removed.push(key)
            } else {
                rejected = true
            }
            if (--pending) return
            if (rejected) loadFavorites()
            if (removed.length)
                raiseUndo(Api.t("unfavorited_count", { count: removed.length }), () => store.setFavorites(removed, true))
        }
        for (const key of changed)
            Api.call("SetFavorite", { key, favorite }, () => complete(key, true), () => complete(key, false))
    }

    property string catalogPending: ""
    property string catalogPlaying: ""
    property int catalogSerial: 0
    property var catalogKeys: new Set()

    function playCatalog(item) {
        const mine = ++catalogSerial
        catalogPending = item.id
        const seen = new Set()
        const cursors = new Set()
        function fail(error) {
            if (mine !== catalogSerial)
                return
            catalogPending = ""
            raise(error.message, "NOTICE_LEVEL_ERROR")
        }
        function load(cursor) {
            const request = { kind: item.kind, id: item.id }
            if (cursor) {
                cursors.add(cursor)
                request.continuation = cursor
            }
            const ready = reply => {
                if (mine !== catalogSerial)
                    return
                const first = !seen.size
                const keys = []
                for (const track of reply.tracks || []) {
                    if (!seen.has(track.key)) {
                        seen.add(track.key)
                        keys.push(track.key)
                    }
                }
                const next = () => {
                    if (mine !== catalogSerial)
                        return
                    if (keys.length && first) {
                        catalogPending = ""
                        catalogKeys = seen
                        catalogPlaying = item.id
                    }
                    if (reply.continuation && !cursors.has(reply.continuation))
                        load(reply.continuation)
                    else if (!seen.size) {
                        catalogPending = ""
                        raise(Api.t("no_tracks_found"))
                    }
                }
                if (!keys.length)
                    next()
                else if (first)
                    replaceQueue({ mode: "QUEUE_MODE_REPLACE", context: { tracks: { keys } } }, next, fail)
                else
                    Api.call("SetQueue", { mode: "QUEUE_MODE_APPEND", context: { tracks: { keys } } }, next, fail)
            }
            if (cursor)
                Api.call("GetCatalogDetail", request, ready, fail)
            else
                CatalogCache.get(item.kind, item.id, ready, fail)
        }
        load("")
    }

    function dropCatalog() {
        ++catalogSerial
        catalogPending = ""
        catalogPlaying = ""
    }

    function play(context, index, shuffled) {
        dropCatalog()
        const request = { mode: "QUEUE_MODE_REPLACE", context: context }
        if (index !== undefined && index !== null)
            request.startIndex = index
        if (shuffled !== undefined && shuffled !== null)
            request.shuffle = shuffled
        replaceQueue(request)
    }

    function replaceQueue(request, done, fail) {
        const offered = queueLength > 0
        Api.call("SetQueue", request, () => {
            if (offered)
                raiseUndo(Api.t("queue_replaced"), () => {
                    store.dropCatalog()
                    Api.call("EditQueue", { undoReplace: {} })
                })
            if (done) done()
        }, fail)
    }

    // The queue keeps its own copy of a list, so an index is only good while both still agree.
    function jumpOr(index, key, start) {
        Api.call("GetQueueSnapshot", {}, reply => {
            if (reply.items?.[index]?.key === key)
                Api.call("EditQueue", { jumpPhysical: { index } })
            else
                start()
        }, start)
    }

    function playTracks(tracks, index, shuffled) {
        play({ tracks: { keys: tracks.map(track => track.key) } }, shuffled ? index : index || 0, shuffled)
    }

    function enqueue(tracks, next) {
        Api.call("SetQueue", {
            mode: next ? "QUEUE_MODE_PLAY_NEXT" : "QUEUE_MODE_APPEND",
            context: { tracks: { keys: tracks.map(track => track.key) } }
        })
    }

    function clearUpcoming() {
        if (QueueState.viewers && !QueueState.loading) {
            QueueState.clear()
            return
        }
        Api.queue(items => {
            QueueState.tracks = items.map(item => item.track)
            QueueState.current = queueIndex
            QueueState.clear()
        })
    }

    function shuffleUpcoming() {
        Api.call("EditQueue", { shuffleUpcoming: {} })
    }

    property string switchingTo: ""
    property string pendingSource: ""
    property string browserSource: ""
    property var browserAvailable: null
    signal passwordRequested(var source)
    function toggleOffline() {
        Api.call("SetOffline", {offline: !offline}, reply => network = reply)
    }
    function checkBrowser() {
        Api.call("CanOpenBrowser", {}, reply => browserAvailable = !!reply.available, () => browserAvailable = null)
    }
    function loginKind(source) {
        return source?.state === "SOURCE_STATE_AUTH_EXPIRED" && source.reauth && source.reauth !== "SIGN_IN_KIND_UNSPECIFIED"
            ? source.reauth : source?.signIn
    }
    function canSignIn(source) {
        return ["SIGN_IN_KIND_PASSWORD","SIGN_IN_KIND_BROWSER"].includes(loginKind(source))
    }
    signal profileRequested(var source, var profiles)
    property int signInRequest: 0
    function signIn(source) {
        const mine = ++signInRequest
        const kind = loginKind(source)
        if (kind === "SIGN_IN_KIND_PASSWORD") {
            passwordRequested(source)
            return
        }
        if (kind !== "SIGN_IN_KIND_BROWSER") return
        if (!source.service?.id) {
            browserSignIn(source.id)
            return
        }
        Api.call("GetBrowserSessions", {service:source.service.id}, reply => {
            if (mine !== store.signInRequest) return
            if (reply.sessions?.length)
                store.profileRequested(source, reply.sessions)
            else
                store.browserSignIn(source.id)
        }, () => {
            if (mine === store.signInRequest) store.browserSignIn(source.id)
        })
    }
    function browserSignIn(id) {
        if (browserSource) return
        if (browserAvailable === false) {
            raise(Api.t("browser_sign_in_needs_host"), "NOTICE_LEVEL_ERROR")
            return
        }
        browserSource = id
        Api.call("AuthenticateSource", { id }, () => {
            browserSource = ""
            loadSources()
            raise(Api.t("signed_in"))
        }, error => {
            browserSource = ""
            raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }
    signal sourceSwitchFailed()
    function selectSource(id) {
        if (switchingTo) return
        switchingTo = id
        Api.call("SelectSource", { id }, source => {
            switchingTo = ""
            pendingSource = source?.id || id
            reload(pendingSource)
            signIn(source)
        }, error => {
            switchingTo = ""
            sourceSwitchFailed()
            raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    readonly property bool canEditPlaylists: !!capabilities.playlists && capabilities.playlists !== "PLAYLIST_CAPABILITY_NONE"
    property var playlistFolders: []

    function setSpeed(value) {
        if (anchorPlaying)
            setAnchor(positionMs(), Date.now() + clockOffset, true)
        speed = value
        Api.call("SetSpeed", { speed: value })
    }

    property var sonicFrom: null

    property real sleepAt: 0
    property int sleepMinutes: 0
    property bool sleepEndOfTrack: false
    readonly property bool sleepArmed: sleepAt > 0 || sleepEndOfTrack

    function setSleep(minutes) {
        const request = minutes < 0 ? { endOfTrack: {} } : minutes > 0 ? { afterMs: minutes * 60000 } : {}
        Api.call("SetSleepTimer", request, () => {
            if (minutes > 0)
                raise(Api.t("sleep_timer_left", { minutes }))
            else if (minutes < 0)
                raise(Api.t("qt_sleep"))
        })
    }

    property var pins: []
    readonly property var visiblePins: pins.filter(pin => pinMatchesSource(pin, sourceId))

    function pinMatchesSource(pin, active = store.sourceId) {
        return !pin?.sourceId || (!!active && pin.sourceId === active)
    }

    function isPinned(kind, id) {
        return pins.some(pin => pin.kind === kind && pin.id === id && pinMatchesSource(pin, sourceId))
    }

    function togglePin(pin) {
        const current = sourceId
        if (isPinned(pin.kind, pin.id)) {
            setPins(pins.filter(item => !(item.kind === pin.kind && item.id === pin.id && pinMatchesSource(item, current))))
        } else {
            const entry = current ? Object.assign({}, pin, { sourceId: current }) : pin
            setPins(pins.concat([entry]))
        }
    }

    function resetPanelOrder() {
        const previous = UiPrefs.values.panelOrder
        UiPrefs.set("panelOrder", [])
        raiseUndo(Api.t("panel_order_reset"), () => UiPrefs.set("panelOrder", previous))
    }

    function setPins(next) {
        pins = next
        UiPrefs.write([{ key: "pins", value: JSON.stringify(pins) }])
    }

    function movePin(from, to) {
        const visible = []
        for (let i = 0; i < pins.length; i++)
            if (pinMatchesSource(pins[i], sourceId))
                visible.push(i)
        if (from === to || from < 0 || to < 0 || from >= visible.length || to >= visible.length)
            return
        const fromIndex = visible[from]
        const toIndex = visible[to]
        const next = pins.slice()
        const [moved] = next.splice(fromIndex, 1)
        next.splice(toIndex, 0, moved)
        setPins(next)
    }

    readonly property real nowPlayingScale: UiPrefs.values.playerZoom
    function setNowPlayingScale(value) {
        UiPrefs.set("playerZoom", Math.round(Math.max(0.7, Math.min(1.8, value)) * 20) / 20)
    }

    readonly property bool materialTopBar: UiPrefs.values.controlsUpTop
    function setMaterialTopBar(on) {
        UiPrefs.set("controlsUpTop", on)
    }

    property int prefsSerial: 0
    property bool prefsInFlight: false
    property var prefsWaiters: []
    function applyQtPrefs(prefs) {
        UiPrefs.load(prefs)
        Nav.restoreLibrary(UiPrefs.values.libraryView)
        const saved = prefs.find(pref => pref.key === "pins")
        try {
            pins = saved ? JSON.parse(saved.value) : []
        } catch (ignored) {
            pins = []
        }
    }
    function loadPins(onDone = null, onFail = null) {
        if (onDone || onFail)
            prefsWaiters.push({ onDone, onFail })
        if (prefsInFlight)
            return
        const mine = ++prefsSerial
        prefsInFlight = true
        Api.call("GetFrontendPrefs", { frontend: "qt" }, reply => {
            if (mine !== prefsSerial)
                return
            prefsInFlight = false
            const prefs = reply.prefs || []
            applyQtPrefs(prefs)
            const waiters = prefsWaiters
            prefsWaiters = []
            for (const waiter of waiters)
                if (waiter.onDone) waiter.onDone(prefs)
        }, error => {
            if (mine !== prefsSerial)
                return
            prefsInFlight = false
            const waiters = prefsWaiters
            prefsWaiters = []
            if (waiters.some(waiter => !!waiter.onFail)) {
                for (const waiter of waiters)
                    if (waiter.onFail) waiter.onFail(error)
            } else {
                retryError(error, () => store.loadPins())
            }
        })
    }

    readonly property var panelEntries: {
        const rows = []
        const filed = new Set()
        for (const folder of playlistFolders) {
            rows.push({ kind: "folder", id: "folder:" + folder.id, folder })
            for (const id of folder.playlistIds || [])
                filed.add(id)
        }
        for (const playlist of playlists)
            if (!filed.has(playlist.id))
                rows.push({ kind: "playlist", id: "playlist:" + playlist.id, playlist })
        return UiPrefs.ordered(rows, UiPrefs.values.panelOrder)
    }

    function pinType(kind) {
        return Api.t(kind === "folder" || kind === "playlist" ? "pinned_" + kind : kind)
    }

    function openPin(pin) {
        if (pin.kind === "album")
            Nav.openAlbum(pin.id, pin.title)
        else if (pin.kind === "artist")
            Nav.openArtist(pin.id, pin.title)
        else if (pin.kind === "folder")
            Nav.open("PlaylistFolderPage", { folderId: pin.id })
        else if (pin.kind === "playlist")
            Nav.open("PlaylistPage", { playlistId: pin.id, title: pin.title })
    }

    function pinMenu(pin) {
        const visible = visiblePins
        const index = visible.findIndex(item => item.kind === pin.kind && item.id === pin.id)
        const entries = pin.kind === "album" ? Nav.albumMenu({ id: pin.id, title: pin.title, artist: pin.subtitle })
            : pin.kind === "artist" ? Nav.artistMenu({ key: pin.id, name: pin.title })
            : pin.kind === "folder" ? Nav.folderMenu({ id: pin.id, name: pin.title })
            : (playlists.find(item => item.id === pin.id) ? Nav.playlistMenu(playlists.find(item => item.id === pin.id)) : [])
        const own = []
        if (index > 0)
            own.push({ label: Api.t("move_up"), icon: "arrow_up", action: () => store.movePin(index, index - 1) })
        if (index >= 0 && index < visible.length - 1)
            own.push({ label: Api.t("move_down"), icon: "arrow_down", action: () => store.movePin(index, index + 1) })
        if (!entries.length)
            own.push({ label: Api.t("unpin_from_sidebar"), icon: "star", action: () => store.togglePin(pin) })
        return own.length > 0 ? own.concat([{ divider: true }], entries) : entries
    }

    function rowIcon(row) {
        if (row.kind === "folder")
            return "folder"
        if (row.kind === "playlist")
            return "playlist"
        return row.pin.kind === "folder" ? "folder" : row.pin.kind === "album" ? "album" : row.pin.kind === "artist" ? "person" : "playlist"
    }

    function rowLabel(row) {
        return row.kind === "folder" ? row.folder.name : row.kind === "playlist" ? row.playlist.name : pinLabel(row.pin)
    }
    function pinLabel(pin) {
        const live = pin.kind === "playlist" ? playlists : pin.kind === "folder" ? playlistFolders : []
        return live.find(item => item.id === pin.id)?.name || pin.title
    }

    function rowOpen(row) {
        if (row.kind === "folder")
            Nav.open("PlaylistFolderPage", { folderId: row.folder.id })
        else if (row.kind === "playlist")
            Nav.open("PlaylistPage", { playlistId: row.playlist.id, title: row.playlist.name })
        else
            openPin(row.pin)
    }

    function rowMenu(row) {
        return row.kind === "folder" ? Nav.folderMenu(row.folder) : row.kind === "playlist" ? Nav.playlistMenu(row.playlist) : pinMenu(row.pin)
    }

    property var marks: ({})
    readonly property string sourceId: activeSource?.id || ""
    property var songActions: new Map()
    property var removedHistory: new Set()
    property string shownSource: ""
    onSourceIdChanged: {
        const switched = !!shownSource && sourceId !== shownSource
        if (sourceId && shownSource && sourceId !== shownSource)
            Nav.leaveSource()
        if (sourceId)
            shownSource = sourceId
        if (!sourceId || sourceId === pendingSource)
            pendingSource = ""
        ++downloadRead
        DownloadBatch.clear()
        downloads = new Set()
        downloading = new Set()
        downloadStatuses = []
        sonicFrom = null
        marks = {}
        songActions = new Map()
        removedHistory = new Set()
        if (switched) {
            if (!sourceId || playlistSource !== sourceId) {
                playlists = []
                playlistFolders = []
                playlistsLoaded = false
                playlistSource = ""
                playlistsError = ""
            }
            if (playlistRequestSource && playlistRequestSource !== sourceId)
                ++playlistRead
            if (!sourceId || favoritesSource !== sourceId) {
                favorites = {}
                favoritesSource = ""
            }
            if (favoritesRequestSource && favoritesRequestSource !== sourceId)
                ++favoritesRead
        } else if (sourceId) {
            if (playlistsLoaded && !playlistSource)
                playlistSource = sourceId
            if (!favoritesSource && Object.keys(favorites).length > 0)
                favoritesSource = sourceId
        }
        dropCatalog()
    }

    function noteSongs(shelves) {
        for (const shelf of shelves)
            for (const item of shelf.items || [])
                if (item.track?.key && item.actions?.rateRef)
                    songActions.set(item.track.key, item.actions)
    }

    function syncHeart(key, favorite) {
        const actions = songActions.get(key)
        if (!actions)
            return
        const liked = marked(actions).rating === "RATING_LIKE"
        if (favorite !== liked)
            mark("r:" + actions.rateRef, favorite ? "RATING_LIKE" : "RATING_NONE")
    }

    function marked(actions) {
        const result = Object.assign({}, actions)
        const rate = actions.rateRef && marks["r:" + actions.rateRef]
        if (rate !== undefined)
            result.rating = rate
        const save = actions.saveRef && marks["s:" + actions.saveRef]
        if (save !== undefined)
            result.saved = save
        const follow = actions.followRef && marks["f:" + actions.followRef]
        if (follow !== undefined)
            result.followed = follow
        return result
    }

    function mark(key, value) {
        const next = Object.assign({}, marks)
        next[key] = value
        marks = next
    }

    function rateItem(ref, rating) {
        const source = sourceId
        Api.call("Rate", { itemRef: ref, rating }, () => {
            if (source !== sourceId)
                return
            mark("r:" + ref, rating)
            loadFavorites()
        })
    }

    function saveItem(ref, saved) {
        const source = sourceId
        Api.call("Save", { itemRef: ref, saved }, () => {
            if (source !== sourceId)
                return
            mark("s:" + ref, saved)
            raise(Api.t(saved ? "setting_saved" : "catalog_unsave"))
        })
    }

    function followArtist(ref, follow) {
        const source = sourceId
        Api.call("Follow", { artistRef: ref, follow }, () => {
            if (source === sourceId)
                mark("f:" + ref, follow)
        })
    }

    function removeHistory(token) {
        const source = sourceId
        Api.call("RemoveFromHistory", { token }, () => {
            if (source !== sourceId)
                return
            removedHistory = new Set([...removedHistory, token])
            bump(["TABLE_RECENTS"])
        })
    }

    function mixQueue() {
        Api.queue(entries => {
            const keys = entries.map(entry => entry.track ? entry.track.key : "").filter(key => !!key)
            if (keys.length > 0)
                play({ mixRadio: { keys: keys } }, 0)
        })
    }
}
