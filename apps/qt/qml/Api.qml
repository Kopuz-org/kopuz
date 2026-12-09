pragma Singleton
import QtQuick
import Kopuz

/// Calls to kopuzd as protobuf JSON, through the app's local endpoint. Every method of the
/// contract is reachable by name: `Api.call("GetTracks", { page: { limit: 50 } }, done)`.
QtObject {
    id: api

    /// Raised for a failed call nobody handled, so it surfaces as a toast instead of vanishing.
    signal failed(string message)

    /// Run a reply's callback. A page closed while its call was out finds its own ids gone, which
    /// is not an error worth a toast.
    function settle(callback, value) {
        if (!callback)
            return
        try {
            callback(value)
        } catch (error) {
            if (error instanceof TypeError)
                console.debug("a reply outlived its page:", error.message)
            else
                throw error
        }
    }

    function call(name, request, done, fail) {
        if (!Daemon.base) {
            if (fail)
                fail({ code: 14, message: qsTr("Kopuz is still starting") })
            return
        }
        const xhr = new XMLHttpRequest()
        xhr.onreadystatechange = function () {
            if (xhr.readyState !== XMLHttpRequest.DONE)
                return
            if (xhr.status === 200) {
                let reply = {}
                try {
                    reply = JSON.parse(xhr.responseText)
                } catch (error) {
                    reply = {}
                }
                api.settle(done, reply)
                return
            }
            let error = { code: 14, message: qsTr("Kopuz isn't answering") }
            try {
                error = JSON.parse(xhr.responseText)
            } catch (ignored) {
            }
            if (fail)
                api.settle(fail, error)
            else
                api.failed(error.message)
        }
        xhr.open("POST", Daemon.base + "/call/" + name)
        xhr.setRequestHeader("Content-Type", "application/json")
        xhr.send(JSON.stringify(request || {}))
    }

    /// Read every page of a paged call. `page(reply)` returns `{ items, total }`.
    function all(name, request, page, done, fail, size) {
        const limit = size || 500
        let items = []
        function next(offset) {
            const body = Object.assign({}, request, { page: { offset: offset, limit: limit } })
            api.call(name, body, function (reply) {
                const got = page(reply)
                items = items.concat(got.items)
                if (got.items.length === 0 || items.length >= got.total)
                    done(items)
                else
                    next(items.length)
            }, fail)
        }
        next(0)
    }

    /// The URL a cover loads from, or "" when there is none. A changed version is a new URL.
    function art(ref, hq) {
        if (!ref || !ref.target || !Daemon.base)
            return ""
        const query = Object.assign({}, ref.target)
        if (hq)
            query.hq = true
        return Daemon.base + "/art?q=" + encodeURIComponent(JSON.stringify(query)) + "&v=" + (ref.version || 0)
    }

    /// The Material scheme of a cover: `{ source, dark, light }`.
    function palette(ref, done) {
        if (!ref || !ref.target || !Daemon.base)
            return
        const xhr = new XMLHttpRequest()
        xhr.onreadystatechange = function () {
            if (xhr.readyState === XMLHttpRequest.DONE && xhr.status === 200) {
                try {
                    done(JSON.parse(xhr.responseText))
                } catch (ignored) {
                }
            }
        }
        xhr.open("GET", Daemon.base + "/palette?q=" + encodeURIComponent(JSON.stringify(ref.target)) + "&v=" + (ref.version || 0))
        xhr.send()
    }

    /// A label from the shared Fluent catalogs.
    function t(key, args) {
        return Daemon.t(key, args ? JSON.stringify(args) : "")
    }

    /// Words the daemon sent that may be a catalog key, such as a built-in station's description.
    function label(value) {
        if (!value)
            return ""
        return /^[a-z0-9_]+$/.test(value) ? t(value) : value
    }

    /// A `Text` the daemon sends: a catalog key or literal words.
    function text(value) {
        if (!value)
            return ""
        return value.kind === "TEXT_KIND_KEY" ? t(value.value) : value.value
    }

    function clock(ms) {
        const total = Math.max(0, Math.floor((ms || 0) / 1000))
        const hours = Math.floor(total / 3600)
        const minutes = Math.floor((total % 3600) / 60)
        const seconds = total % 60
        const pad = n => (n < 10 ? "0" : "") + n
        return hours > 0 ? hours + ":" + pad(minutes) + ":" + pad(seconds) : minutes + ":" + pad(seconds)
    }
}
