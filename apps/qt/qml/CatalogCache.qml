pragma Singleton
import QtQuick
import Kopuz

QtObject {
    id: cache
    readonly property string source: {
        const active = Store.activeSource
        if (!active) return ""
        return JSON.stringify([
            active.id || "",
            !!active.authenticated,
            active.state === "SOURCE_STATE_AUTH_EXPIRED",
            active.detail || ""
        ])
    }
    property var pages: new Map()
    property var pending: new Map()
    onSourceChanged: clear()

    function clear() {
        pages = new Map()
        pending = new Map()
    }

    function key(kind, id) { return kind + ":" + id }

    function put(kind, id, detail, fetched = Date.now()) {
        const name = key(kind, id)
        pages.delete(name)
        pages.set(name, { detail, fetched })
        if (pages.size > 64)
            pages.delete(pages.keys().next().value)
    }

    function update(kind, id, detail) {
        const held = pages.get(key(kind, id))
        if (held)
            held.detail = detail
    }

    // Share a first-page request between hover, opening and playback.
    function get(kind, id, done, failed, refresh = false, drawStale = false) {
        const name = key(kind, id)
        const held = pages.get(name)
        if (!refresh && held) {
            const stale = Date.now() - held.fetched >= 600000
            if (done && (drawStale || !stale))
                done(held.detail, stale)
            if (!stale)
                return
        }
        const listeners = pending.get(name)
        if (listeners) {
            listeners.push({ done, failed })
            return
        }
        const batch = [{ done, failed }]
        pending.set(name, batch)
        Api.call("GetCatalogDetail", { kind, id }, detail => {
            if (cache.pending.get(name) !== batch)
                return
            cache.pending.delete(name)
            cache.put(kind, id, detail)
            for (const listener of batch)
                Api.settle(listener.done, detail)
        }, error => {
            if (cache.pending.get(name) !== batch)
                return
            cache.pending.delete(name)
            for (const listener of batch)
                Api.settle(listener.failed, error)
        })
    }
}
