pragma Singleton
import QtQuick

QtObject {
    id: prefs
    readonly property var defaults: ({
        themeSource: "style", appearance: "style", automaticFrame: true,
        motion: "full", accent: "auto", ambient: "off", scale: 100, pageWidth: "full", font: "",
        start: "home", railExpanded: false, panel: true, panelWidth: 260, panelOrder: [], panelSide: "left",
        pins: true, playlists: true, playlistCovers: false,
        playerSize: "normal", playerCover: "medium", shuffle: true, repeat: true, volume: true,
        queue: true, lyrics: true, favorite: true, quality: false, miniFrameless: false, miniHidesMain: true,
        trayLyrics: false, sheetTab: "lyrics", dockTab: "queue", dockPlugin: "", sheetSide: "right", queueSide: "right", queueStyle: "classic",
        lyricsSize: 100, backdrop: "artwork", heroSize: "auto",
        libraryView: {}, facets: {}, density: "system", view: "grid", tileSize: "medium", similarArtists: true,
        shortcuts: {}, queueWidth: 360, lyricsWidth: 416, history: true, recentActions: [], recents: 5, currentTrackFirst: false, errors: true, trackToast: "off",
        hyprRounding: false, hyprAccent: false, hyprLyrics: false, hyprLyricsEdge: "bottom", hyprShortcuts: true, hyprExport: false,
        navOrder: [], hiddenNav: ["playlists", "favorites"], homeOrder: [], hiddenHome: ["listen", "releases", "genre", "artists", "lists", "catalog"], mutedJobs: []
    })
    property var values: defaults
    readonly property bool catalog: !!Store.capabilities.discover || (Store.capabilities.pages || []).length > 0
    readonly property var home: ordered([
        { id: "hero", label: Api.t("home_section_hero") },
        { id: "dial", label: qsTr("Quick dial") },
        { id: "jump", label: Api.t("jump_back_in") },
        { id: "mix", label: Api.t("for_you") },
        { id: "listen", label: Api.t("listen_now") },
        { id: "releases", label: Api.t("new_releases") },
        { id: "genre", label: Api.t("made_for_you") },
        { id: "artists", label: Api.t("top_artists") },
        { id: "lists", label: Api.t("home_section_playlists") },
        { id: "recent", label: Api.t("recently_played") },
        { id: "added", label: Api.t("recently_added") }
    ].concat(catalog ? [{ id: "catalog", label: Api.t("home_section_catalog") }] : []), values.homeOrder)
    readonly property var jobKinds: [
        { id: "JOB_KIND_SCAN", label: qsTr("Library scan") },
        { id: "JOB_KIND_LIBRARY_SYNC", label: qsTr("Library sync") },
        { id: "JOB_KIND_FAVORITES_SYNC", label: qsTr("Favorites sync") },
        { id: "JOB_KIND_PLAYLIST_SYNC", label: qsTr("Playlist sync") },
        { id: "JOB_KIND_DOWNLOAD", label: Api.t("downloads") },
        { id: "JOB_KIND_URL_DOWNLOAD", label: qsTr("Link downloads") },
        { id: "JOB_KIND_AUDIO_RIP", label: qsTr("Audio extraction") }
    ]
    readonly property bool compact: values.density === "compact" || (values.density === "system" && Desktop.compact)
    readonly property bool table: values.view === "table"
    readonly property int tileWidth: values.tileSize === "small" ? 156 : values.tileSize === "large" ? 256 : 196
    readonly property int barHeight: values.playerSize === "small" ? 76 : values.playerSize === "large" ? 112 : 92
    readonly property int coverSize: Math.min(barHeight - 8, values.playerCover === "small" ? 44 : values.playerCover === "large" ? 80 : 64)
    readonly property int pageLimit: values.pageWidth === "standard" ? 1100 : values.pageWidth === "wide" ? 1440 : 100000
    readonly property string quality: {
        const track = Store.track
        return track ? [track.format, track.bitDepth ? track.bitDepth + "-bit" : "",
            track.khz ? (track.khz / 1000).toFixed(1).replace(/\.0$/, "") + " kHz" : "",
            track.bitrate ? track.bitrate + " kbps" : ""].filter(part => !!part).join(" · ") : ""
    }

    function load(entries) {
        const next = Object.assign({}, defaults)
        const pane = entries.find(entry => entry.key === "pane_width")
        if (pane && Number(pane.value) >= 280)
            next.queueWidth = next.lyricsWidth = Number(pane.value)
        for (const entry of entries) {
            if (entry.key === "shortcuts" || entry.key === "home_hidden") {
                try {
                    const old = JSON.parse(entry.value)
                    if (entry.key === "home_hidden" && Array.isArray(old) && next.hiddenHome === defaults.hiddenHome) {
                        const ids = { continue: "hero", listen: "jump", recents: "recent" }
                        next.hiddenHome = defaults.hiddenHome.concat(old.map(id => ids[id] || id))
                    } else if (entry.key === "shortcuts" && next.shortcuts === defaults.shortcuts) {
                        next.shortcuts = {}
                        for (const id of Object.keys(old))
                            next.shortcuts[id] = old[id] ? [old[id]] : []
                    }
                } catch (ignored) {}
                continue
            }
            if (!entry.key.startsWith("ui."))
                continue
            const key = entry.key.slice(3)
            try {
                const value = JSON.parse(entry.value)
                if (value !== null && typeof value === typeof defaults[key] && Array.isArray(value) === Array.isArray(defaults[key]))
                    next[key] = value
            } catch (ignored) {}
        }
        next.scale = Math.max(80, Math.min(140, next.scale))
        next.panelWidth = panelSize(next.panelWidth, next.panelWidth)
        next.queueWidth = Math.max(300, Math.min(600, next.queueWidth))
        next.lyricsWidth = Math.max(300, Math.min(800, next.lyricsWidth))
        values = next
    }

    readonly property int railWidth: 72
    function panelSize(current, dragged) {
        if (dragged < 150 || (current <= railWidth && dragged <= 180))
            return railWidth
        return Math.min(420, Math.round(dragged))
    }

    function setFacet(facet, patch) {
        const updated = Object.assign({}, values.facets)
        updated[facet] = Object.assign({}, updated[facet] || {}, patch)
        set("facets", updated)
    }

    function set(key, value) {
        if (values[key] === value)
            return
        const changes = {}
        changes[key] = value
        if (key === "history" && !value)
            changes.recentActions = []
        if (key === "recents")
            changes.recentActions = values.recentActions.slice(0, value)
        save(changes)
    }

    function save(changes) {
        values = Object.assign({}, values, changes)
        const entries = Object.keys(changes).map(key => ({ key: "ui." + key, value: JSON.stringify(changes[key]) }))
        Api.call("SetFrontendPrefs", { frontend: "qt", entries: entries },
            null, error => {
                Store.raise(error.message, "NOTICE_LEVEL_ERROR")
                Store.loadPins()
            })
    }

    function ordered(items, order) {
        const ids = order.filter((id, i) => order.indexOf(id) === i && items.some(item => item.id === id))
        return ids.map(id => items.find(item => item.id === id)).concat(items.filter(item => !ids.includes(item.id)))
    }

    function move(key, items, from, to) {
        const ids = items.map(item => item.id)
        ids.splice(to, 0, ids.splice(from, 1)[0])
        set(key, ids)
    }

    function show(key, id, shown) {
        const hidden = values[key].filter(item => item !== id)
        set(key, shown ? hidden : hidden.concat([id]))
    }
}
