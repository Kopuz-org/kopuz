pragma Singleton
import QtQuick
import Kopuz

QtObject {
    id: queue
    property int viewers: 0
    property int serial: 0
    property string loadedStamp: ""
    property var tracks: []
    property int current: -1
    property bool loading: false
    property bool awaitingReload: false
    property string failure: ""
    property var pending: []
    readonly property bool indexEditingBlocked: awaitingReload || pending.some(item => !!item.op.shuffleUpcoming)
    readonly property int upcoming: Math.max(0, tracks.length - current - 1)
    readonly property real duration: tracks.reduce((sum, row) => sum + Number(row.durationMs || 0), 0)
    readonly property string stamp: Store.queueRevision + "/" + Store.queueEpoch
    readonly property int position: Store.queueIndex
    readonly property var context: Store.queueContext
    readonly property bool radio: !!context.radio
    readonly property var origin: {
        const first = tracks[0] || Store.track || {}
        if (context.album)
            return { label: first.album || Api.t("album"), open: () => Nav.openAlbum(context.album.id, first.album) }
        if (context.artistKey)
            return { label: first.artist || Api.t("artist"), open: () => Nav.openArtist(context.artistKey, first.artist) }
        if (context.genre)
            return { label: context.genre.name, open: () => Nav.open("GenrePage", { genre: context.genre.name }) }
        if (context.playlist) {
            const item = Store.playlists.find(row => row.id === context.playlist.id)
            return { label: item?.name || Api.t("pinned_playlist"), open: () => Nav.open("PlaylistPage", { playlistId: context.playlist.id }) }
        }
        return null
    }
    onPositionChanged: if (!pending.length) current = position
    onStampChanged: if (viewers) debounce.restart()
    onViewersChanged: {
        if (viewers === 1 && (stamp !== loadedStamp || !tracks.length))
            load()
        if (!viewers && !pending.length) {
            ++serial
            debounce.stop()
        }
    }
    property Connections lifecycle: Connections {
        target: Store
        function onConnectedChanged() {
            if (!Store.connected) {
                queue.loadedStamp = ""
                queue.tracks = []
            }
        }
        function onSourceIdChanged() {
            queue.loadedStamp = ""
            if (!queue.viewers) queue.tracks = []
        }
    }
    property Timer debounce: Timer {
        interval: 60
        onTriggered: if (queue.viewers) queue.load()
    }

    function load() {
        if (pending.length)
            return
        const mine = ++serial
        const targetStamp = stamp
        loading = true
        failure = ""
        Api.queue(items => {
            if (mine !== serial)
                return
            tracks = items.map(item => item.track)
            loadedStamp = targetStamp
            current = position
            loading = false
            awaitingReload = false
            if (targetStamp !== stamp && viewers)
                debounce.restart()
        }, error => {
            if (mine === serial) {
                loading = false
                failure = error.message || Api.t("library_read_failed")
            }
        })
    }

    // Each index refers to the result of the previous edit. Send in that order.
    function edit(op, after) {
        if (op.shuffleUpcoming)
            awaitingReload = true
        ++serial
        loading = false
        pending = pending.concat([{ op, after }])
        if (pending.length === 1)
            send()
    }
    function send() {
        const change = pending[0]
        Api.call("EditQueue", change.op, () => {
            pending = pending.slice(1)
            if (change.after)
                change.after()
            if (change.op.shuffleUpcoming) {
                pending = []
                if (viewers)
                    load()
                else {
                    tracks = []
                    loadedStamp = ""
                    awaitingReload = false
                }
                return
            }
            if (pending.length)
                send()
            else if (viewers)
                debounce.restart()
            else
                tracks = []
        }, error => {
            pending = []
            awaitingReload = false
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
            load()
        })
    }
    function jump(index) {
        if (indexEditingBlocked)
            return
        if (index >= 0 && index < tracks.length) {
            current = index
            edit({ jump: { index } })
        }
    }
    function move(from, to) {
        if (indexEditingBlocked)
            return
        if (from === to || Math.min(from, to) < 0 || Math.max(from, to) >= tracks.length)
            return
        const next = tracks.slice()
        next.splice(to, 0, next.splice(from, 1)[0])
        if (current === from)
            current = to
        else if (from < current && current <= to)
            --current
        else if (to <= current && current < from)
            ++current
        tracks = next
        edit({ move: { from, to } })
    }
    function remove(index) {
        // The daemon never removes the playing song.
        if (indexEditingBlocked || !tracks[index] || index === current)
            return
        const next = tracks.slice()
        const removed = next.splice(index, 1)[0]
        if (index < current)
            --current
        tracks = next
        edit({ remove: { index } }, () => Store.raiseUndo(Api.t("removed_from_queue", { title: removed.title }),
            () => queue.insert(index, [removed])))
    }
    function insert(at, rows) {
        if (indexEditingBlocked || !rows.length)
            return
        const index = Math.min(at, viewers ? tracks.length : Store.queueLength)
        if (viewers) {
            if (current >= index)
                current += rows.length
            tracks = tracks.slice(0, index).concat(rows, tracks.slice(index))
        }
        edit({ insert: { index, keys: rows.map(row => row.key) } })
    }
    function clear() {
        if (indexEditingBlocked || !upcoming)
            return
        const removed = tracks.slice(current + 1)
        tracks = tracks.slice(0, current + 1)
        edit({ clearUpcoming: {} }, () => Store.raiseUndo(Api.t("cleared_upcoming", { count: removed.length }), () => {
            if (queue.viewers)
                queue.tracks = queue.tracks.slice(0, queue.current + 1).concat(removed)
            queue.edit({ replaceUpcoming: { keys: removed.map(row => row.key) } })
        }))
    }
}
