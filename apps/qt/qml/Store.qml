pragma Singleton
import QtQuick
import Kopuz

/// What the window knows about the daemon, kept current from its event stream. Each field is
/// assigned only when its value changes, so a volume step does not redraw every song row.
Item {
    id: store
    visible: false

    readonly property bool connected: Daemon.connected
    property var track: null
    property bool playing: false
    property real volume: 1
    property bool muted: false
    property bool shuffle: false
    property string loop: "LOOP_MODE_NONE"
    property int queueIndex: -1
    property int queueLength: 0
    property real queueRevision: 0
    property real queueEpoch: 0
    property real speed: 1
    property real latencyMs: 0

    property var sources: []
    property var activeSource: null
    property var capabilities: ({})
    property var playlists: []
    property var favorites: ({})
    property var generations: ({})
    property var network: ({})
    property var jobs: ({})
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

    /// The playhead now, in milliseconds, interpolated on the daemon's clock.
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

    function raise(text, level) {
        notice = text
        noticeLevel = level || "NOTICE_LEVEL_INFO"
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
        clockOffset = (state.nowMs || 0) - Date.now()
        const anchor = state.position || {}
        anchorMs = anchor.ms || 0
        anchorAt = anchor.atMs || 0
        anchorPlaying = !!anchor.playing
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
        const queue = state.queue || {}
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
        latencyMs = state.outputLatencyMs || 0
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
        loadConfig()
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

    function loadPlaylists() {
        Api.call("GetPlaylists", {}, reply => playlists = reply.playlists || [], () => {})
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

    /// Change one setting by its name in `Config`, such as `crossfadeSeconds`. The window shows the
    /// new value at once, then whatever the daemon reports it stored.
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

    /// Why the setting `name` can't be changed here, or "" when it can.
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

    /// Replace the queue with `context` and start at `index` of it.
    function play(context, index, shuffled) {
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

    /// Move the entry at `from` so it lands at `to`, both play-order indexes.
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

    /// Remove queue entries one after another, highest index first, so each index still names
    /// the entry it did when it was chosen.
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

    /// The cover's palette becomes the window's, a moment after the song changes, when the
    /// style follows the cover.
    Timer {
        id: paletteDelay
        interval: 150
        onTriggered: {
            const ref = store.track && store.track.artwork
            if (ref && Theme.followsCover)
                Api.palette(ref, palette => {
                    if (Theme.followsCover)
                        Theme.apply(palette.dark)
                })
        }
    }

    function recolor() {
        paletteDelay.restart()
    }
    onTrackChanged: paletteDelay.restart()
}
