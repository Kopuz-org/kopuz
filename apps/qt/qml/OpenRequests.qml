import QtQuick
import Kopuz

QtObject {
    id: requests
    property bool ready: false
    property bool connected: Store.connected && !!Daemon.base
    property var pending: []
    property bool busy: false
    signal raiseWindow()
    signal addSource(var offer)
    onReadyChanged: drain()
    onConnectedChanged: drain()

    function accept(message) {
        const batch = []
        if (message.offline)
            batch.push({ kind: "offline" })
        if (message.route)
            batch.push({ kind: "open", value: message.route })
        for (const link of message.links || [])
            batch.push(parse(link) || { kind: "invalid" })
        if (message.files?.length)
            batch.push({ kind: "files", value: message.files })
        pending = pending.concat(batch)
        drain()
    }

    function parse(text) {
        if (/^https:\/\/kopuz\.moe\//i.test(text))
            return { kind: "listen", value: text }
        const match = /^kopuz:\/\/([a-z-]+)(\/[^?#]*)?(?:\?([^#]*))?(?:#.*)?$/i.exec(text.trim())
        if (!match)
            return null
        const kind = match[1].toLowerCase()
        if (kind === "j")
            return { kind: "listen", value: "kopuz://j" + (match[2] || "") + (match[3] ? "?" + match[3] : "") }
        try {
            const path = (match[2] || "").split("/").filter(Boolean).map(part => decodeURIComponent(part))
            const query = new Map()
            for (const pair of (match[3] || "").split("&").filter(Boolean)) {
                const [key, ...rest] = pair.replace(/\+/g, " ").split("=")
                query.set(decodeURIComponent(key), decodeURIComponent(rest.join("=")))
            }
            if (kind === "open" && path.length)
                return { kind, value: path.join("/") }
            if (kind === "search" && !path.length && query.get("q")?.trim())
                return { kind, value: query.get("q").trim() }
            if (path.length === 2 && ((kind === "play" && ["track", "artist", "album", "playlist"].includes(path[0]))
                    || (kind === "queue" && path[0] === "track")))
                return { kind, type: path[0], value: path[1] }
            if (path.length !== 1)
                return null
            if (["album", "artist", "playlist"].includes(kind))
                return { kind, value: path[0] }
            if (kind === "jam" && /^[a-z0-9]{4,16}$/i.test(path[0]))
                return { kind, value: path[0].toUpperCase() }
            if (kind === "add-source") {
                query.delete("password")
                return { kind, service: path[0], fields: query }
            }
        } catch (ignored) {}
        return null
    }

    function route(value) {
        if (["albums", "artists", "playlists", "favorites"].includes(value)) {
            Nav.openLibrary(value)
            return true
        }
        if (value.startsWith("settings/")) {
            const category = value.slice(9)
            Nav.settings = SettingsIndex.categoryFor(category)
            Nav.go("settings")
            return true
        }
        const section = ({ activity: "stats", downloader: "downloads" })[value] || value
        if (!["home", "search", "discover", "library", "stats", "radio", "downloads", "settings"].includes(section))
            return false
        if (section === "settings") Nav.settings = "general"
        Nav.go(section)
        return true
    }

    function drain() {
        if (!ready || !connected || busy)
            return
        while (pending.length && !busy) {
            const item = pending[0]
            pending = pending.slice(1)
            if (item.kind !== "offline" && item.kind !== "listen")
                raiseWindow()
            dispatch(item)
        }
    }

    function call(name, body, done) {
        busy = true
        Api.call(name, body, reply => {
            if (done)
                done(reply)
            requests.busy = false
            requests.drain()
        }, error => {
            Store.raise(error.message, "NOTICE_LEVEL_ERROR")
            requests.busy = false
            requests.drain()
        })
    }

    function dispatch(item) {
        const value = item.value
        switch (item.kind) {
        case "offline": return call("SetOffline", { offline: true }, reply => Store.network = reply)
        case "listen": return call("OpenListenLink", { link: value })
        case "jam": return call("JamJoin", { inviteCode: value }, reply => Hub.joinedJam(reply))
        case "open":
            if (route(value))
                return
            break
        case "album": return Nav.openAlbum(value, "")
        case "artist": return Nav.openArtist(value, "")
        case "playlist": return Nav.open("PlaylistPage", { playlistId: value })
        case "search":
            Nav.query = value
            Nav.go("search")
            return
        case "add-source": return addSource(item)
        case "files":
        case "play":
        case "queue": {
            const context = item.kind === "files" ? { tracks: { keys: value } }
                : item.type === "track" ? { tracks: { keys: [value] } }
                : item.type === "artist" ? { artistKey: value } : { [item.type]: { id: value } }
            const body = { mode: item.kind === "queue" ? "QUEUE_MODE_APPEND" : "QUEUE_MODE_REPLACE", context }
            if (item.kind === "files")
                body.startIndex = 0
            return call("SetQueue", body)
        }
        }
        Store.raise(Api.t("link_unknown"), "NOTICE_LEVEL_ERROR")
    }
}
