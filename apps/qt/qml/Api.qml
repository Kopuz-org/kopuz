pragma Singleton
import QtQuick
import Kopuz

/// Calls to kopuzd as protobuf JSON, through the app's local endpoint. Every method of the
/// contract is reachable by name: `Api.call("GetTracks", { page: { limit: 50 } }, done)`.
QtObject {
    id: api

    /// Raised for a failed call nobody handled, so it surfaces as a toast instead of vanishing.
    signal failed(string message)

    /// Calls made before the endpoint is up, sent as soon as it is.
    property var waiting: []
    property Connections endpoint: Connections {
        target: Daemon
        function onBaseChanged() {
            if (!Daemon.base)
                return
            const calls = api.waiting
            api.waiting = []
            for (const queued of calls)
                api.call(queued.name, queued.request, queued.done, queued.fail)
        }
    }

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
            waiting.push({ name: name, request: request, done: done, fail: fail })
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

    /// The starting answers of a form the daemon describes: each field's filled-in value by key.
    function formAnswers(fields) {
        const answers = {}
        for (const field of fields || []) {
            if (field.value !== undefined)
                answers[field.key] = field.value
        }
        return answers
    }

    function formVisible(field, answers) {
        return !field.showWhen || (answers[field.showWhen.key] || "") === field.showWhen.value
    }

    /// The answers as the daemon takes them, leaving out fields a condition hides; `secrets`
    /// picks the secret fields or the rest.
    function formValues(fields, answers, secrets) {
        return (fields || [])
            .filter(field => formVisible(field, answers)
                && (field.kind.tag === "FIELD_KIND_TAG_SECRET") === secrets
                && field.kind.tag !== "FIELD_KIND_TAG_NOTE"
                && answers[field.key] !== undefined)
            .map(field => ({ key: field.key, value: answers[field.key] }))
    }

    function sameAnswers(a, b) {
        return JSON.stringify(a) === JSON.stringify(b)
    }

    /// A service's SVG icon as an image source, or "" when it ships none.
    function svg(icon) {
        if (!icon || icon.kind !== "ICON_KIND_SVG" || !icon.value)
            return ""
        return "data:image/svg+xml;utf8," + encodeURIComponent(icon.value)
    }

    readonly property var glyphs: ({
        "fa-apple": "note", "fa-discord": "group", "fa-soundcloud": "cloud", "fa-spotify": "graphic_eq",
        "fa-youtube": "play", "fa-chart-simple": "stats", "fa-clock-rotate-left": "history", "fa-cloud": "cloud",
        "fa-compact-disc": "album", "fa-compass": "explore", "fa-computer": "speaker", "fa-folder-tree": "folder",
        "fa-house": "home", "fa-masks-theater": "category", "fa-microphone": "person", "fa-mobile-screen": "speaker",
        "fa-music": "note", "fa-podcast": "station", "fa-puzzle-piece": "extension", "fa-radio": "radio",
        "fa-record-vinyl": "album", "fa-server": "library", "fa-tower-broadcast": "station", "fa-tv": "speaker",
        "fa-upload": "open_new", "fa-user-check": "person", "fa-volume-high": "volume"
    })
    /// The Material glyph nearest to an `Icon` that names a Font Awesome class.
    function glyph(icon, fallback) {
        if (!icon || icon.kind !== "ICON_KIND_CLASS")
            return fallback
        const name = (icon.value || "").split(" ").find(part => glyphs[part] !== undefined)
        return name ? glyphs[name] : fallback
    }

    /// How long ago a Unix time in seconds was, in words.
    function ago(unix) {
        const seconds = Math.max(0, Date.now() / 1000 - unix)
        if (seconds < 60)
            return qsTr("just now")
        if (seconds < 3600)
            return api.plural(qsTr("%1 minute ago"), qsTr("%1 minutes ago"), Math.floor(seconds / 60))
        if (seconds < 86400)
            return api.plural(qsTr("%1 hour ago"), qsTr("%1 hours ago"), Math.floor(seconds / 3600))
        return api.plural(qsTr("%1 day ago"), qsTr("%1 days ago"), Math.floor(seconds / 86400))
    }

    /// `one` or `many` with the count in place of %1, by whether it is one.
    function plural(one, many, count) {
        return (count === 1 ? one : many).arg(count)
    }

    function bytes(count) {
        const units = ["B", "KB", "MB", "GB", "TB"]
        let value = count || 0
        let unit = 0
        while (value >= 1000 && unit < units.length - 1) {
            value /= 1000
            unit += 1
        }
        return (unit === 0 || value >= 10 ? Math.round(value) : value.toFixed(1)) + " " + units[unit]
    }

    function duration(seconds) {
        const days = Math.floor(seconds / 86400)
        const hours = Math.floor((seconds % 86400) / 3600)
        const minutes = Math.floor((seconds % 3600) / 60)
        if (days > 0)
            return qsTr("%1 d %2 h").arg(days).arg(hours)
        if (hours > 0)
            return qsTr("%1 h %2 min").arg(hours).arg(minutes)
        return qsTr("%1 min").arg(minutes)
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
