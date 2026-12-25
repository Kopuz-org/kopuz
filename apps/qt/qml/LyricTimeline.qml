pragma Singleton
import QtQuick
import Kopuz

// The tray, overlay and both panels can all be looking at the same song.
QtObject {
    id: timeline
    property int viewers: 0
    property int generation: 0
    property string requested: ""
    property bool loading: false
    property bool stranded: false
    property string failure: ""
    property var lines: []
    property var plain: []
    readonly property bool paired: lines.some(line => line.oppositeTurn)
    readonly property string key: Store.track?.kind === "TRACK_KIND_RADIO" ? "" : Store.track?.key || ""
    readonly property bool connected: Store.connected
    readonly property string query: JSON.stringify([key, Store.config.preferWordSyncedLyrics,
        Store.config.preferLocalLyrics, Store.config.romanizeLyrics])
    readonly property bool ready: viewers > 0 && !Store.pendingConfigEdits

    onKeyChanged: {
        generation++
        requested = ""
        lines = []
        plain = []
        failure = ""
        stranded = false
        loading = false
    }
    onConnectedChanged: {
        if (!connected && loading) {
            generation++
            stranded = true
            loading = false
        }
        if (connected && stranded) Qt.callLater(load)
    }
    onReadyChanged: if (ready) Qt.callLater(load)
    onQueryChanged: Qt.callLater(load)

    function load(retry = false) {
        if (!ready || !key || (!retry && query === requested && !stranded)) return
        if (!connected) {
            stranded = true
            return
        }
        requested = query
        const serial = ++generation
        loading = true
        stranded = false
        failure = ""
        Api.call("GetLyrics", { key }, reply => {
            if (serial !== timeline.generation) return
            timeline.lines = timeline.prepare(reply.synced || [])
            timeline.plain = !timeline.lines.length && reply.plain
                ? reply.plain.split(/\r?\n/).map((text, index) => ({ text, romanized: reply.plainRomanized?.[index] || "" })) : []
            timeline.loading = false
        }, error => {
            if (serial !== timeline.generation) return
            // NOT_FOUND is the normal answer for a song without lyrics.
            timeline.failure = error.code === 5 ? "" : error.message || Api.t("lyrics_load_failed")
            timeline.loading = false
            timeline.stranded = !timeline.connected || error.code === 14
            timeline.lines = []
            timeline.plain = []
        })
    }

    function prepare(source) {
        const kept = []
        let previous = null
        for (const raw of source) {
            const startMs = Number(raw.startMs || 0)
            const chunks = raw.chunks || []
            const text = chunks.length ? chunks.map(chunk => chunk.text).join("") : raw.text || ""
            if (!text.trim()) {
                if (previous && startMs >= previous.startMs && startMs < (previous.endMs ?? Infinity))
                    previous.endMs = startMs
                continue
            }
            const line = Object.assign({}, raw, { text, startMs, chunks })
            if (raw.endMs != null) line.endMs = Number(raw.endMs)
            if (!line.background) previous = line
            kept.push(line)
        }
        const allBacking = !previous
        const result = []
        let end = 0
        for (const line of kept) {
            if (allBacking) line.background = false
            if (!line.background) {
                if (line.startMs - end >= 5000)
                    result.push({ startMs: end, endMs: line.startMs, text: "", interlude: true, chunks: [] })
                end = line.startMs
            }
            const last = line.chunks[line.chunks.length - 1]
            end = Math.max(end, line.endMs ?? (last ? Number(last.startMs) + 350 : line.startMs + 7000))
            result.push(line)
        }
        let next = Infinity
        for (let i = result.length - 1; i >= 0; --i) {
            const line = result[i]
            line.until = line.endMs == null || (!line.background && next - line.endMs <= 3000)
                ? Math.max(next, line.endMs || 0) : line.endMs
            if (!line.background) next = line.startMs
        }
        return result
    }

    function current(rows, now) {
        for (let i = rows.length - 1; i >= 0; --i) {
            const line = rows[i]
            if (!line.background && line.startMs <= now && now < line.until) return i
        }
        return -1
    }

    // Position in the displayed string, including partial syllables.
    function cursor(line, now) {
        const chunks = line.chunks
        let offset = line.text.length
        for (let i = chunks.length - 1; i >= 0; --i) {
            const start = Number(chunks[i].startMs || 0)
            const length = chunks[i].text.length
            offset -= length
            if (start > now) continue
            const end = Number(chunks[i + 1]?.startMs ?? line.endMs)
            const span = end > start ? Math.min(1200, end - start) : 350
            return offset + length * Math.min(1, (now - start) / span)
        }
        return 0
    }
}
