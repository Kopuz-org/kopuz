pragma Singleton
import QtQuick
import Kopuz

Item {
    id: store
    visible: false

    readonly property bool connected: Daemon.connected
    property var track: null
    property bool playing: false
    property bool external: false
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
    property var playlists: []
    property var favorites: ({})
    property var generations: ({})
    property var network: ({})
    property var jobs: ({})
    signal jobFinished(var job)
    readonly property bool offlineReads: offline && !!activeSource && !activeSource.worksOffline
    property var downloads: new Set()
    property var downloading: new Set()
    property int downloadRead: 0

    function refreshDownloads() {
        const mine = ++downloadRead
        if (!capabilities.downloads) {
            downloads = new Set()
            downloading = new Set()
            return
        }
        Api.call("GetDownloads", {}, reply => {
            if (mine === downloadRead)
                downloads = new Set(reply.keys || [])
        }, () => {})
        Api.call("GetDownloadStatuses", {}, reply => {
            if (mine === downloadRead)
                downloading = new Set((reply.items || []).filter(item => item.state !== "DOWNLOAD_ITEM_FAILED").map(item => item.key))
        }, () => {})
    }
    onCapabilitiesChanged: refreshDownloads()
    Timer {
        id: downloadRefresh
        interval: 500
        onTriggered: store.refreshDownloads()
    }
    property var configView: ({})
    readonly property var config: configView.config || ({})
    property var update: ({})

    property real anchorMs: 0
    property real anchorAt: 0
    property bool anchorPlaying: false
    property real clockOffset: 0

    property string notice: ""
    property string noticeLevel: "NOTICE_LEVEL_INFO"
    property int noticeSerial: 0

    readonly property real durationMs: track && track.durationMs ? track.durationMs : 0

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

    function isFavorite(key) {
        return favorites[key] === true
    }

    property var notices: []
    property int unreadNotices: 0
    property var noticeAction: null
    function raise(text, level, action) {
        notice = text
        noticeLevel = level || "NOTICE_LEVEL_INFO"
        noticeAction = action || null
        notices = [{ text: text, level: noticeLevel, at: Date.now() }].concat(notices).slice(0, 50)
        unreadNotices = Math.min(99, unreadNotices + 1)
        noticeSerial += 1
    }

    Connections {
        target: Daemon
        function onReceived(json) {
            let event
            try {
                event = JSON.parse(json)
            } catch (error) {
                return
            }
            store.handle(event)
        }
        function onConnectedChanged() {
            if (Daemon.connected)
                store.reload()
        }
        function onBaseChanged() {
            if (Daemon.connected)
                store.reload()
        }
    }

    Connections {
        target: Api
        function onFailed(message) {
            store.raise(message, "NOTICE_LEVEL_ERROR")
        }
    }

    function handle(event) {
        if (event.playerState) {
            show(event.playerState)
        } else if (event.position) {
            anchorMs = event.position.positionMs || 0
            anchorAt = event.position.atMs || 0
            anchorPlaying = !!event.position.playing
        } else if (event.queueChanged) {
            if (event.queueChanged.rev !== queueRevision)
                queueRevision = event.queueChanged.rev
        } else if (event.libraryInvalidated) {
            bump([event.libraryInvalidated.table])
            if (capabilities.downloads && event.libraryInvalidated.table === "TABLE_TRACKS" && !downloadRefresh.running)
                downloadRefresh.start()
            if (event.libraryInvalidated.table === "TABLE_FAVORITES")
                loadFavorites()
            else if (event.libraryInvalidated.table === "TABLE_PLAYLISTS")
                loadPlaylists()
        } else if (event.sourceStatus) {
            loadSources()
        } else if (event.configChanged) {
            loadSources()
            loadConfig()
        } else if (event.jobProgress) {
            const next = Object.assign({}, jobs)
            next[event.jobProgress.id] = event.jobProgress
            jobs = next
        } else if (event.jobFinished) {
            const next = Object.assign({}, jobs)
            delete next[event.jobFinished.id]
            jobs = next
            const job = event.jobFinished
            jobFinished(job)
            if (job.kind === "JOB_KIND_DOWNLOAD")
                refreshDownloads()
            const kind = UiPrefs.jobKinds.find(item => item.id === job.kind)
            if (kind && !job.automatic && !UiPrefs.values.mutedJobs.includes(job.kind))
                raise((job.ok ? qsTr("%1 finished") : qsTr("%1 failed")).arg(kind.label), job.ok ? "NOTICE_LEVEL_INFO" : "NOTICE_LEVEL_ERROR")
        } else if (event.notice) {
            const label = Api.t(event.notice.code)
            raise(event.notice.message ? label + ": " + event.notice.message : label, event.notice.level)
        } else if (event.update) {
            update = event.update
        } else if (event.networkStatus) {
            network = event.networkStatus
        } else if (event.resync !== undefined) {
            reload()
        }
    }

    function show(state) {
        const offset = (state.nowMs || 0) - Date.now()
        if (!clockSet || offset > clockOffset || clockOffset - offset > 1000) {
            clockOffset = offset
            clockSet = true
        }
        const anchor = state.position || {}
        anchorMs = anchor.ms || 0
        anchorAt = anchor.atMs || 0
        anchorPlaying = !!anchor.playing
        if ((state.external !== undefined) !== external)
            external = state.external !== undefined
        const row = state.row || null
        if (JSON.stringify(row) !== JSON.stringify(track))
            track = row
        const now = state.phase === "PHASE_PLAYING" || (state.intent && state.intent.loading !== undefined)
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

    function reload() {
        if (!Daemon.base)
            return
        Api.call("GetPlayerState", {}, show, () => {})
        loadSources()
        loadPlaylists()
        loadFavorites()
        loadPins()
        loadConfig()
        Api.call("GetJobs", {}, reply => {
            const next = {}
            for (const job of reply.jobs || [])
                if (job.state === "JOB_STATE_RUNNING" || !job.state)
                    next[job.id] = job
            jobs = next
        }, () => {})
        Api.call("GetNetworkStatus", {}, reply => network = reply, () => {})
        Api.call("GetUpdateStatus", {}, reply => update = reply, () => {})
        bump(["TABLE_TRACKS", "TABLE_ALBUMS", "TABLE_ARTISTS", "TABLE_PLAYLISTS", "TABLE_FAVORITES", "TABLE_RECENTS", "TABLE_STATIONS"])
        queueEpoch += 1
    }

    function loadSources() {
        Api.call("GetSources", {}, reply => {
            sources = reply.sources || []
            const active = sources.find(source => source.active) || null
            activeSource = active
            capabilities = active ? active.capabilities || {} : {}
        }, () => {})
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
    readonly property var scanRoots: {
        const field = activeSource && (activeSource.settings || []).find(item => item.key === "directories")
        try {
            const paths = JSON.parse(field && field.value || "[]")
            return Array.isArray(paths) ? paths : []
        } catch (error) {
            return []
        }
    }

    property string playlistsError: ""
    property int playlistRead: 0
    property bool playlistsLoaded: false
    function loadPlaylists() {
        const mine = ++playlistRead
        playlistsError = ""
        Api.call("GetPlaylists", {}, reply => {
            if (mine !== playlistRead)
                return
            playlists = reply.playlists || []
            playlistFolders = reply.folders || []
            playlistsLoaded = true
        }, error => {
            if (mine === playlistRead)
                playlistsError = error.message || Api.t("library_read_failed")
        })
    }

    function loadFavorites() {
        Api.call("GetFavorites", {}, reply => {
            const next = {}
            for (const key of reply.refs || [])
                next[key] = true
            favorites = next
        }, () => {})
    }

    function loadConfig() {
        Api.call("GetConfig", {}, reply => configView = reply, () => {})
    }

    function setConfig(name, value) {
        const view = Object.assign({}, configView)
        view.config = Object.assign({}, config)
        view.config[name] = value
        configView = view
        const edit = {}
        edit[name] = value
        Api.call("EditConfig", { edits: [edit] }, report => {
            if (report.view)
                configView = report.view
            for (const outcome of report.outcomes || []) {
                if (outcome.locked !== undefined)
                    raise(qsTr("That setting is locked by a settings file."), "NOTICE_LEVEL_WARNING")
                else if (outcome.invalid)
                    raise(outcome.invalid.reason, "NOTICE_LEVEL_ERROR")
            }
        }, error => {
            raise(error.message, "NOTICE_LEVEL_ERROR")
            loadConfig()
        })
    }

    function lockFor(name) {
        const key = "SETTING_KEY_" + name.replace(/([A-Z])/g, "_$1").toUpperCase()
        const lock = (configView.locks || []).find(item => item.key === key)
        if (!lock)
            return ""
        if (lock.managedFile)
            return qsTr("Set in %1, which Kopuz can't write").arg(lock.managedFile)
        if (lock.dropIn)
            return qsTr("Set by the drop-in %1").arg(lock.dropIn)
        if (lock.envVar)
            return qsTr("Set by the %1 environment variable").arg(lock.envVar)
        return qsTr("Locked")
    }

    function startJob(kind) {
        Api.call("StartJob", { kind: kind })
    }

    readonly property string trackVersion: !capabilities.musicVideos || !track || !track.counterpart ? ""
        : track.counterpart.version === "TRACK_VERSION_VIDEO" ? "TRACK_VERSION_SONG" : "TRACK_VERSION_VIDEO"
    function setVersion(version) { Api.call("SetVersion", { version: version }) }

    function toggle() { Api.call("Toggle", {}) }
    function next() { Api.call("Next", {}) }
    function previous() { Api.call("Previous", {}) }

    function seek(ms) {
        anchorMs = Math.max(0, ms)
        anchorAt = Date.now() + clockOffset
        Api.call("Seek", { positionMs: Math.round(Math.max(0, ms)) })
    }

    function setVolume(value) {
        volume = Math.max(0, Math.min(1, value))
        Api.call("SetVolume", { volume: volume })
    }

    function toggleMute() {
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
        const next = Object.assign({}, favorites)
        if (favorite)
            next[key] = true
        else
            delete next[key]
        favorites = next
        Api.call("SetFavorite", { key: key, favorite: favorite }, null, () => loadFavorites())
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
            Api.call("GetCatalogDetail", request, reply => {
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
                else
                    Api.call("SetQueue", { mode: first ? "QUEUE_MODE_REPLACE" : "QUEUE_MODE_APPEND", context: { tracks: { keys } } }, next, fail)
            }, fail)
        }
        load("")
    }

    function play(context, index, shuffled) {
        ++catalogSerial
        catalogPending = ""
        catalogPlaying = ""
        const request = { mode: "QUEUE_MODE_REPLACE", context: context }
        if (index !== undefined && index !== null)
            request.startIndex = index
        if (shuffled !== undefined && shuffled !== null)
            request.shuffle = shuffled
        Api.call("SetQueue", request)
    }

    function playTracks(tracks, index, shuffled) {
        play({ tracks: { keys: tracks.map(track => track.key) } }, index || 0, shuffled)
    }

    function enqueue(tracks, next) {
        Api.call("SetQueue", {
            mode: next ? "QUEUE_MODE_PLAY_NEXT" : "QUEUE_MODE_APPEND",
            context: { tracks: { keys: tracks.map(track => track.key) } }
        })
    }

    function jump(index) {
        Api.call("EditQueue", { jump: { index: index } })
    }

    function moveInQueue(from, to) {
        if (from !== to && from >= 0 && to >= 0)
            Api.call("EditQueue", { move: { from: from, to: to } })
    }

    function clearUpcoming() {
        Api.call("EditQueue", { clearUpcoming: {} })
    }

    function shuffleUpcoming() {
        Api.call("EditQueue", { shuffleUpcoming: {} })
    }

    function removeFromQueue(indexes) {
        const ordered = Array.from(new Set(indexes)).sort((a, b) => b - a)
        function step(at) {
            if (at >= ordered.length)
                return
            Api.call("EditQueue", { remove: { index: ordered[at] } }, () => step(at + 1), () => step(at + 1))
        }
        step(0)
    }

    function selectSource(id) {
        Api.call("SelectSource", { id: id }, () => reload())
    }

    readonly property bool canEditPlaylists: !!capabilities.playlists && capabilities.playlists !== "PLAYLIST_CAPABILITY_NONE"
    property var playlistFolders: []
    property var askedArtwork: ({})

    function setSpeed(value) {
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
                raise(qsTr("Pausing in %1 min").arg(minutes))
            else if (minutes < 0)
                raise(qsTr("Pausing after this song"))
        })
    }

    property var pins: []

    function isPinned(kind, id) {
        return pins.some(pin => pin.kind === kind && pin.id === id)
    }

    function togglePin(pin) {
        setPins(isPinned(pin.kind, pin.id) ? pins.filter(item => !(item.kind === pin.kind && item.id === pin.id)) : pins.concat([pin]))
    }

    function resetPins() {
        const previous = pins
        setPins([])
        raise(Api.t("panel_order_reset"), "NOTICE_LEVEL_INFO", { label: Api.t("undo"), run: () => store.setPins(previous) })
    }

    function setPins(next) {
        pins = next
        Api.call("SetFrontendPrefs", { frontend: "qt", entries: [{ key: "pins", value: JSON.stringify(pins) }] }, () => {}, () => {})
    }

    function movePin(from, to) {
        if (from === to || from < 0 || to < 0 || from >= pins.length || to >= pins.length)
            return
        const next = pins.slice()
        next.splice(to, 0, next.splice(from, 1)[0])
        setPins(next)
    }

    property real nowPlayingScale: 1
    function setNowPlayingScale(value) {
        nowPlayingScale = Math.round(Math.max(0.7, Math.min(1.8, value)) * 20) / 20
        Api.call("SetFrontendPrefs", { frontend: "qt", entries: [{ key: "nowPlayingScale", value: String(nowPlayingScale) }] }, () => {}, () => {})
    }

    property bool materialTopBar: false
    function setMaterialTopBar(on) {
        materialTopBar = on
        Api.call("SetFrontendPrefs", { frontend: "qt", entries: [{ key: "materialTopBar", value: on ? "true" : "false" }] }, () => {}, () => {})
    }

    function loadPins() {
        Api.call("GetFrontendPrefs", { frontend: "qt" }, reply => {
            UiPrefs.load(reply.prefs || [])
            Nav.restoreLibrary(UiPrefs.values.libraryView)
            materialTopBar = ((reply.prefs || []).find(pref => pref.key === "materialTopBar") || {}).value === "true"
            const scale = Number(((reply.prefs || []).find(pref => pref.key === "nowPlayingScale") || {}).value)
            if (scale > 0)
                nowPlayingScale = scale
            const saved = (reply.prefs || []).find(pref => pref.key === "pins")
            try {
                pins = saved ? JSON.parse(saved.value) : []
            } catch (ignored) {
                pins = []
            }
        }, () => {})
    }

    property var openFolders: ({})

    function toggleFolder(id) {
        const next = Object.assign({}, openFolders)
        next[id] = !next[id]
        openFolders = next
    }

    readonly property var sidebarRows: {
        const rows = []
        for (const pin of pins)
            rows.push({ kind: "pin", key: "pin:" + pin.kind + ":" + pin.id, pin: pin })
        const byId = {}
        for (const playlist of playlists)
            byId[playlist.id] = playlist
        const filed = {}
        for (const folder of playlistFolders) {
            const open = openFolders[folder.id] === true
            rows.push({ kind: "folder", key: "folder:" + folder.id, folder: folder, open: open })
            for (const id of folder.playlistIds || []) {
                filed[id] = true
                if (open && byId[id])
                    rows.push({ kind: "playlist", key: "playlist:" + id, playlist: byId[id], nested: true })
            }
        }
        for (const playlist of playlists)
            if (!filed[playlist.id])
                rows.push({ kind: "playlist", key: "playlist:" + playlist.id, playlist: playlist, nested: false })
        return rows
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
        const index = pins.findIndex(item => item.kind === pin.kind && item.id === pin.id)
        const entries = pin.kind === "album" ? Nav.albumMenu({ id: pin.id, title: pin.title, artist: pin.subtitle })
            : pin.kind === "artist" ? Nav.artistMenu({ key: pin.id, name: pin.title })
            : pin.kind === "folder" ? Nav.folderMenu({ id: pin.id, name: pin.title })
            : (playlists.find(item => item.id === pin.id) ? Nav.playlistMenu(playlists.find(item => item.id === pin.id)) : [])
        const own = []
        if (index > 0)
            own.push({ label: qsTr("Move Up"), icon: "arrow_up", action: () => store.movePin(index, index - 1) })
        if (index < pins.length - 1)
            own.push({ label: qsTr("Move Down"), icon: "arrow_down", action: () => store.movePin(index, index + 1) })
        if (!entries.length)
            own.push({ label: qsTr("Unpin from Sidebar"), icon: "star", action: () => store.togglePin(pin) })
        return own.length > 0 ? own.concat([{ divider: true }], entries) : entries
    }

    function rowIcon(row) {
        if (row.kind === "folder")
            return "folder"
        if (row.kind === "playlist")
            return "playlist"
        return row.pin.kind === "album" ? "album" : row.pin.kind === "artist" ? "person" : "playlist"
    }

    function rowLabel(row) {
        return row.kind === "folder" ? row.folder.name : row.kind === "playlist" ? row.playlist.name : row.pin.title
    }

    function rowOpen(row) {
        if (row.kind === "folder")
            toggleFolder(row.folder.id)
        else if (row.kind === "playlist")
            Nav.open("PlaylistPage", { playlistId: row.playlist.id, title: row.playlist.name })
        else
            openPin(row.pin)
    }

    function rowMenu(row) {
        return row.kind === "folder" ? Nav.folderMenu(row.folder) : row.kind === "playlist" ? Nav.playlistMenu(row.playlist) : pinMenu(row.pin)
    }

    property var marks: ({})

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
        mark("r:" + ref, rating)
        Api.call("Rate", { itemRef: ref, rating: rating }, null, error => {
            mark("r:" + ref, undefined)
            raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    function saveItem(ref, saved) {
        mark("s:" + ref, saved)
        Api.call("Save", { itemRef: ref, saved: saved }, () => raise(saved ? qsTr("Saved to your library") : qsTr("Removed from your library")), error => {
            mark("s:" + ref, undefined)
            raise(error.message, "NOTICE_LEVEL_ERROR")
        })
    }

    function followArtist(ref, follow) {
        mark("f:" + ref, follow)
        Api.call("Follow", { artistRef: ref, follow: follow }, null, error => {
            mark("f:" + ref, undefined)
            raise(error.message, "NOTICE_LEVEL_ERROR")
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
