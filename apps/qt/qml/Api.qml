pragma Singleton
import QtQuick
import Kopuz

QtObject {
    id: api

    signal failed(string message, int code)

    property var waiting: []
    property Connections endpoint: Connections {
        target: Daemon
        function onBaseChanged() {
            if (!Daemon.base)
                return
            const calls = api.waiting
            api.waiting = []
            for (const queued of calls)
                api.post(queued.name, queued.request, queued.done, queued.fail, queued.local)
        }
    }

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

    function diagnostic(name) {
        return error => Daemon.reportFailure(name, error.code || 0)
    }

    function retryRead(name, request, done) {
        call(name, request, done, error => Store.retryError(error, () => api.retryRead(name, request, done)))
    }

    function call(name, request, done, fail) {
        post(name, request, done, fail, false)
    }

    // Only the first reads started during a source handover hold back the incoming page.
    property int readGeneration: 0
    property int initialReads: 0
    property bool counting: false
    function beginPageReads() {
        ++readGeneration
        initialReads = 0
        counting = true
    }
    function endPageReads() {
        counting = false
        ++readGeneration
        initialReads = 0
    }

    function post(name, request, done, fail, local) {
        if (!Daemon.base) {
            waiting.push({ name, request, done, fail, local })
            return
        }
        const batch = counting && /^(Get|Search)/.test(name) ? readGeneration : -1
        if (batch !== -1) ++initialReads
        const xhr = new XMLHttpRequest()
        xhr.onreadystatechange = function () {
            if (xhr.readyState !== XMLHttpRequest.DONE)
                return
            if (batch === api.readGeneration) --api.initialReads
            api.complete(name, xhr.status, xhr.responseText, done, fail, () => {
                api.post(name, request, done, fail, local)
            })
        }
        xhr.open("POST", Daemon.base + (local ? "/" : "/call/") + name)
        xhr.setRequestHeader("Content-Type", "application/json")
        xhr.send(JSON.stringify(request || {}))
    }

    function decode(text) {
        try {
            const reply = JSON.parse(text)
            return reply && typeof reply === "object" && !Array.isArray(reply) ? reply : null
        } catch (error) {
            return null
        }
    }

    function complete(name, status, text, done, fail, retry) {
        const reply = decode(text)
        if (status === 200 && reply) {
            settle(done, reply)
            return
        }
        let error = reply?.message ? reply : { code: 14, message: t("daemon_unreachable") }
        if (status === 200) {
            Daemon.reportFailure(name, 15)
            error = { code: 15, message: t("settings_read_failed") }
        }
        if (fail)
            settle(fail, error)
        else if (error.code === 15)
            // A write might already have succeeded even though its response was lost.
            Store.retryError(error, /^(Get|Search)/.test(name) ? retry : Store.refreshPages)
        else
            failed(error.message, error.code || 0)
    }

    function upload(body, done, fail, inspect = false) {
        post(inspect ? "inspect-upload" : "upload", body, done, fail, true)
    }

    function all(name, request, rows, done, fail) {
        let items = []
        function next(offset) {
            const range = { offset, limit: 500 }
            const body = request === null ? range : Object.assign({}, request, { page: range })
            api.call(name, body, function (reply) {
                const got = rows(reply)
                items = items.concat(got)
                if (got.length === 0 || items.length >= (reply.total || 0))
                    done(items)
                else
                    next(items.length)
            }, fail)
        }
        next(0)
    }

    function queue(done, fail) {
        // GetQueue takes Page itself as the request.
        api.all("GetQueue", null, reply => reply.items || [], done, fail)
    }

    // hq suits a page header. full is the largest the source has and is fetched again each time.
    function art(ref, hq, full = false) {
        if (!ref || !ref.target || !Daemon.base)
            return ""
        const query = Object.assign({}, ref.target)
        if (hq || full)
            query.hq = true
        if (full)
            query.full = true
        return Daemon.base + "/art?q=" + encodeURIComponent(JSON.stringify(query)) + "&v=" + (ref.version || 0)
    }

    // The theme editor uses positive IDs on the same imageSeedRead signal.
    property int heroSeedRequest: 0
    function palette(ref, done) {
        if (!ref || !ref.target || !Daemon.base) {
            done(null)
            return
        }
        const xhr = new XMLHttpRequest()
        xhr.onreadystatechange = function () {
            if (xhr.readyState !== XMLHttpRequest.DONE)
                return
            done(xhr.status === 200 ? api.decode(xhr.responseText) : null)
        }
        xhr.open("GET", Daemon.base + "/palette?q=" + encodeURIComponent(JSON.stringify(ref.target)) + "&v=" + (ref.version || 0))
        xhr.send()
    }

    readonly property string language: Store.config.language || "auto"
    readonly property var translate: {
        if (language)
            Daemon.setLanguage(language)
        return (key, args) => Daemon.t(key, args)
    }

    function t(key, args) {
        return translate(key, args ? JSON.stringify(args) : "")
    }

    function label(value) {
        if (!value)
            return ""
        return /^[a-z0-9_]+$/.test(value) ? t(value) : value
    }

    function text(value) {
        if (!value)
            return ""
        return value.kind === "TEXT_KIND_KEY" ? t(value.value) : value.value
    }

    function formAnswers(fields) {
        const answers = {}
        for (const field of fields || []) {
            if (field.value !== undefined && field.kind?.tag !== "FIELD_KIND_TAG_SECRET")
                answers[field.key] = field.value
        }
        return answers
    }

    function formVisible(field, answers) {
        return !field.showWhen || (answers[field.showWhen.key] || "") === field.showWhen.value
    }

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

    readonly property var glyphs: ({
        "fa-apple": "note", "fa-discord": "group", "fa-soundcloud": "cloud", "fa-spotify": "graphic_eq",
        "fa-youtube": "play", "fa-chart-simple": "stats", "fa-clock-rotate-left": "history", "fa-cloud": "cloud",
        "fa-compact-disc": "album", "fa-compass": "explore", "fa-computer": "speaker", "fa-folder-tree": "folder",
        "fa-house": "home", "fa-masks-theater": "category", "fa-microphone": "person", "fa-mobile-screen": "speaker",
        "fa-music": "note", "fa-podcast": "station", "fa-puzzle-piece": "extension", "fa-radio": "radio",
        "fa-record-vinyl": "album", "fa-server": "library", "fa-tower-broadcast": "station", "fa-tv": "speaker",
        "fa-upload": "open_new", "fa-user-check": "person", "fa-volume-high": "volume"
    })
    function glyph(icon, fallback) {
        if (!icon || icon.kind !== "ICON_KIND_CLASS")
            return fallback
        const name = (icon.value || "").split(" ").find(part => glyphs[part] !== undefined)
        return name ? glyphs[name] : fallback
    }

    readonly property var locale: language === "auto" ? Qt.locale() : Qt.locale(language === "gr" ? "el" : language)
    readonly property bool rtl: locale.textDirection === Qt.RightToLeft
    function timestamp(unix) {
        return unix > 0 ? new Date(unix * 1000).toLocaleString(locale, Locale.ShortFormat) : ""
    }

    function localPath(url) {
        let text = url.toString()
        if (!text.startsWith("file:"))
            return text
        text = text.replace(/^file:(\/\/(localhost)?)?/, "")
        if (/^\/[A-Za-z]:/.test(text))
            text = text.slice(1)
        return decodeURIComponent(text)
    }

    function fileUrl(path) {
        if (!path)
            return ""
        const parts = path.replace(/\\/g, "/").split("/")
        const drive = /^[A-Za-z]:$/.test(parts[0])
        const encoded = parts.map((part, index) => drive && index === 0 ? part : encodeURIComponent(part)).join("/")
        return (drive ? "file:///" : "file://") + encoded
    }

    function bytes(count) {
        const units = ["B", "KB", "MB", "GB", "TB"]
        let value = Number(count || 0)
        let unit = 0
        while (value >= 1000 && unit < units.length - 1) {
            value /= 1000
            unit += 1
        }
        return value.toLocaleString(locale, "f", unit === 0 || value >= 10 ? 0 : 1) + " " + units[unit]
    }

    function duration(seconds) {
        const days = Math.floor(seconds / 86400)
        const hours = Math.floor((seconds % 86400) / 3600)
        const minutes = Math.floor((seconds % 3600) / 60)
        if (days > 0)
            return t("qt_days_hours", { days, hours })
        if (hours > 0)
            return t("duration_hours_minutes", { hours, minutes })
        return t("duration_minutes", { minutes })
    }

    // Isolates each part, or one Arabic genre reorders the numbers around it.
    function joined(parts) {
        const shown = parts.filter(Boolean).map(part => "\u2068" + part + "\u2069").join("  ·  ")
        return shown && (rtl ? "\u200f" : "\u200e") + shown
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
